//! Runs a script on a device.

use crate::find::{Found, Look, Target as Picture, changed_fraction};
use crate::frame::{Frame, Gray, Layout, Rect};
use crate::matcher::Matcher;
use crate::place::Slots;
use crate::scale::WorkSize;
use crate::script::{Dir, Input, InputKind, NameRef, Op, Pack, Patience, Rule, Script, Step, Target, Val};
use rhai::{AST, Array, Dynamic, Engine, EvalAltResult, INT, ImmutableString, Scope};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A screenshot that owns its pixels.
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub layout: Layout,
    pub data: Vec<u8>,
}

impl Shot {
    pub fn frame(&self) -> Option<Frame<'_>> {
        Frame::new(&self.data, self.width, self.height, self.stride, self.layout)
    }
}

/// What a script plays on. Positions are real screen pixels, times are seconds.
pub trait Device {
    /// The newest picture of the game.
    fn grab(&mut self) -> Result<Shot, String>;
    fn tap(&mut self, x: f64, y: f64, seconds: f64) -> Result<(), String>;
    fn swipe(&mut self, from: (f64, f64), to: (f64, f64), seconds: f64) -> Result<(), String>;
    fn key(&mut self, key: &str, seconds: f64) -> Result<(), String>;
    fn sleep(&mut self, seconds: f64);
    /// A clock that only goes forward.
    fn now(&self) -> f64;
    /// A sensible pause between two looks at the screen.
    fn pause(&self) -> f64;
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    /// A step starts.
    Step { file: String, line: usize, text: String },
    /// The script ended by itself.
    Finished { text: String },
    /// Someone stopped it.
    Stopped,
    Failed { file: String, line: usize, text: String },
}

pub struct End {
    pub event: Event,
    /// What was on screen when it failed.
    pub picture: Option<Shot>,
}

/// Lets another thread stop a run.
#[derive(Clone, Default)]
pub struct StopSwitch(Arc<AtomicBool>);

impl StopSwitch {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Why a run ended early.
#[derive(Clone, Debug, PartialEq)]
enum Halt {
    /// A `stop` step.
    Done(String),
    /// Someone pressed stop.
    Stopped,
    Failed(String),
}
impl From<String> for Halt {
    fn from(m: String) -> Halt {
        Halt::Failed(m)
    }
}

/// What a step leads to when it does not end the run.
#[derive(Clone, Copy, PartialEq)]
enum Flow {
    Next,
    Break,
}

type Vars = BTreeMap<Rc<str>, Dynamic>;

/// Seconds after which a picture says nothing about the screen any more.
const OLD: f64 = 1.5;
/// Most scripts running inside each other.
const MAX_DEPTH: usize = 24;

// ------------------------------------------------------------------------ eyes and hands

/// Everything that touches the device. Formulas share it with the runner.
struct Core {
    pack: Rc<Pack>,
    device: Box<dyn Device>,
    stop: StopSwitch,
    tell: Box<dyn FnMut(Event)>,
    matcher: Matcher,
    pictures: HashMap<Rc<str>, Picture>,
    shot: Option<(Shot, Gray, WorkSize)>,
    taken: f64,
    /// Answers about the current picture, so that asking twice costs nothing.
    seen: HashMap<(Rc<str>, Option<Rect2>), Vec<Found>>,
    started: f64,
    /// When the run must end at the latest.
    deadline: f64,
    halted: Option<Halt>,
    rng: u64,
}

type Rect2 = (u32, u32, u32, u32);

impl Core {
    /// The current picture, taken when there is none.
    fn look(&mut self) -> Result<WorkSize, Halt> {
        if self.shot.is_none() || self.device.now() - self.taken > OLD {
            self.check()?;
            let shot = self.device.grab()?;
            self.taken = self.device.now();
            let (gray, size) = shot.frame().ok_or("The screenshot is incomplete.".to_string())?.to_work();
            self.shot = Some((shot, gray, size));
            self.seen.clear();
        }
        Ok(self.shot.as_ref().expect("just taken").2)
    }

    /// Forgets the current picture because the screen may have changed.
    fn blink(&mut self) {
        self.shot = None;
    }

    fn check(&self) -> Result<(), Halt> {
        if self.stop.is_stopped() {
            Err(Halt::Stopped)
        } else if self.device.now() > self.deadline {
            Err(Halt::Failed("The script reached its time limit.".into()))
        } else {
            Ok(())
        }
    }

    /// Sleeps in short pieces, so that stopping never takes long.
    fn sleep(&mut self, seconds: f64) -> Result<(), Halt> {
        let end = self.device.now() + seconds;
        loop {
            self.check()?;
            let left = end - self.device.now();
            if left <= 0.0 {
                break;
            }
            self.device.sleep(left.min(0.1));
        }
        self.blink();
        Ok(())
    }

    /// The part of the picture that a name with positions stands for. None for an image or point.
    fn area(&self, name: &str, index: &[i64], size: &WorkSize) -> Result<Rect, String> {
        let slots = self.pack.areas.get(name).ok_or_else(|| format!("There is no area called '{name}'."))?;
        let area = slots.get(index).ok_or_else(|| wrong_index(name, slots, index))?;
        Ok(area.rect(size))
    }

    /// Where an image shows on the current picture, best place first. Only good matches.
    fn find(&mut self, image: &str, within: Option<Rect>) -> Result<&[Found], Halt> {
        let size = self.look()?;
        let pack = self.pack.clone();
        let Some((name, info)) = pack.images.get_key_value(image) else {
            return Err(Halt::Failed(format!("There is no image called '{image}'.")));
        };
        let area = within.or(info.area.map(|a| a.rect(&size)));
        let key = (name.clone(), area.map(|r| (r.x, r.y, r.w, r.h)));
        if !self.seen.contains_key(&key) {
            if !self.pictures.contains_key(name) {
                let picture = Picture::load(&info.file).map_err(|e| format!("The image '{image}' can't be used: {e}"))?;
                self.pictures.insert(name.clone(), picture);
            }
            let (shot, gray, size) = self.shot.as_ref().expect("look() took it");
            let look = Look::new(shot.frame().expect("checked when taken"), gray, *size);
            let mut found = look.find(&self.pictures[name], &mut self.matcher, area, info.min_score, 16);
            found.retain(|f| f.passes(info.min_score, info.min_colour));
            self.seen.insert(key.clone(), found);
        }
        Ok(&self.seen[&key])
    }

    fn sees(&mut self, image: &str, within: Option<Rect>) -> Result<bool, Halt> {
        Ok(!self.find(image, within)?.is_empty())
    }

    fn cut(&mut self, area: &str) -> Result<Gray, Halt> {
        let size = self.look()?;
        let r = self.area(area, &[], &size)?;
        let gray = &self.shot.as_ref().expect("look() took it").1;
        gray.crop(r).ok_or_else(|| Halt::Failed(format!("The area '{area}' is outside the screen.")))
    }

    fn tap_at(&mut self, x: f64, y: f64, seconds: f64) -> Result<(), Halt> {
        self.check()?;
        self.device.tap(x, y, seconds)?;
        self.sleep(self.pack.pace)
    }

    /// A point or the middle of an area, in screen pixels.
    fn spot(&mut self, name: &str, index: &[i64]) -> Result<(f64, f64), Halt> {
        let size = self.look()?;
        let pack = self.pack.clone();
        let (x, y) = if let Some(points) = pack.points.get(name) {
            points.get(index).ok_or_else(|| wrong_index(name, points, index))?.at(&size)
        } else if pack.areas.contains_key(name) {
            let r = self.area(name, index, &size)?;
            (r.x as f64 + r.w as f64 / 2.0, r.y as f64 + r.h as f64 / 2.0)
        } else {
            return Err(Halt::Failed(format!("No image, point or area is called '{name}'.")));
        };
        Ok(size.to_screen(x, y))
    }

    fn random(&mut self, lo: f64, hi: f64) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        lo + (self.rng >> 11) as f64 / (1u64 << 53) as f64 * (hi - lo)
    }
}

fn wrong_index<T>(name: &str, slots: &Slots<T>, index: &[i64]) -> String {
    let at: String = index.iter().map(|i| format!("[{i}]")).collect();
    let shape: String = slots.shape().iter().map(|n| format!("[1 to {n}]")).collect();
    format!("There is no {name}{at}. Possible: {name}{shape}.")
}

// ------------------------------------------------------------------------ the runner

pub struct Runner {
    pack: Rc<Pack>,
    core: Rc<RefCell<Core>>,
    rhai: Engine,
    compiled: RefCell<HashMap<Rc<str>, AST>>,
    names: Scope<'static>,
    /// Where the run is, for messages: the innermost step last.
    trail: Vec<(Rc<str>, usize)>,
    in_always: bool,
    streak: Option<Streak>,
    depth: usize,
}

/// An 'always' rule that fires again and again.
#[derive(Clone, Copy)]
struct Streak {
    rule: usize,
    start: f64,
    last: f64,
}
/// Seconds between two firings that still belong together.
const STREAK_GAP: f64 = 6.0;
/// Seconds of the same popup after which nobody is going to close it any more.
const STREAK_MAX: f64 = 180.0;

impl Runner {
    pub fn new(pack: Pack, device: Box<dyn Device>, stop: StopSwitch, tell: Box<dyn FnMut(Event)>) -> Runner {
        let pack = Rc::new(pack);
        let started = device.now();
        let core = Rc::new(RefCell::new(Core {
            pack: pack.clone(),
            device,
            stop: stop.clone(),
            tell,
            matcher: Matcher::new(),
            pictures: HashMap::new(),
            shot: None,
            taken: 0.0,
            seen: HashMap::new(),
            started,
            deadline: f64::INFINITY,
            halted: None,
            rng: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1,
        }));
        let mut names = Scope::new();
        for n in pack.images.keys().chain(pack.points.keys()).chain(pack.areas.keys()) {
            names.push_constant(n.to_string(), n.to_string());
        }
        Runner { rhai: formulas(&core, stop), pack, core, compiled: RefCell::default(), names, trail: vec![], in_always: false, streak: None, depth: 0 }
    }

    /// Runs a script to its end. How it ended is also the last event.
    pub fn run(mut self, script: &Script, answers: &BTreeMap<String, serde_json::Value>) -> End {
        {
            let mut c = self.core.borrow_mut();
            c.started = c.device.now();
            c.deadline = c.started + script.limit * 60.0;
        }
        let end = match self.script(script, &|i| answers.get(&*i.name).map(answer)) {
            Ok(()) => Event::Finished { text: "Finished.".into() },
            Err(Halt::Done(text)) => Event::Finished { text: if text.is_empty() { "Finished.".into() } else { text } },
            Err(Halt::Stopped) => Event::Stopped,
            Err(Halt::Failed(text)) => {
                let (file, line) = self.trail.last().cloned().unwrap_or((script.file.clone(), 1));
                let via: Vec<String> = self.trail.iter().rev().skip(1).filter(|t| t.0 != file).take(1).map(|t| format!(" (used by {} line {})", t.0, t.1)).collect();
                Event::Failed { file: file.to_string(), line, text: format!("{text}{}", via.concat()) }
            }
        };
        self.tell(end.clone());
        let mut c = self.core.borrow_mut();
        let picture = match end {
            Event::Failed { .. } => c.shot.take().map(|s| s.0).or_else(|| c.device.grab().ok()),
            _ => None,
        };
        End { event: end, picture }
    }

    fn tell(&self, e: Event) {
        (self.core.borrow_mut().tell)(e);
    }

    fn script(&mut self, s: &Script, given: &dyn Fn(&Input) -> Option<Dynamic>) -> Result<(), Halt> {
        let mut vars = self.inputs(&s.ask, given)?;
        self.steps(&s.steps, &mut vars).map(|_| ())
    }

    fn inputs(&mut self, inputs: &[Input], given: &dyn Fn(&Input) -> Option<Dynamic>) -> Result<Vars, Halt> {
        let mut vars = Vars::new();
        for i in inputs {
            let v = match (given(i), &i.default) {
                (Some(v), _) => v,
                (None, Some(d)) => self.value(d, &vars)?,
                (None, None) => Dynamic::UNIT,
            };
            if v.is_unit() && !i.optional && i.kind == InputKind::Number {
                return Err(Halt::Failed(format!("'{}' has no value.", i.name)));
            }
            if let (Some(x), InputKind::Number) = (number(&v), i.kind)
                && (i.min.is_some_and(|m| x < m) || i.max.is_some_and(|m| x > m))
            {
                return Err(Halt::Failed(format!("'{}' can't be {x}.", i.name)));
            }
            vars.insert(i.name.clone(), v);
        }
        Ok(vars)
    }

    // ---- formulas
    fn eval(&self, text: &Rc<str>, vars: &Vars) -> Result<Dynamic, Halt> {
        if !self.compiled.borrow().contains_key(text) {
            let ast = self.rhai.compile_expression(text).map_err(|e| format!("This formula can't be read `{text}`: {e}"))?;
            self.compiled.borrow_mut().insert(text.clone(), ast);
        }
        let ast = self.compiled.borrow()[text].clone();
        let mut scope = self.scope(vars);
        let r = self.rhai.eval_ast_with_scope::<Dynamic>(&mut scope, &ast);
        r.map_err(|e| self.halt(*e, &format!("`{text}`")))
    }
    fn scope(&self, vars: &Vars) -> Scope<'static> {
        let mut s = self.names.clone();
        for (k, v) in vars {
            s.push_dynamic(k.to_string(), v.clone());
        }
        s
    }
    /// Stopping and failing inside a formula arrive as errors of the formula.
    fn halt(&self, e: EvalAltResult, what: &str) -> Halt {
        if let Some(h) = self.core.borrow_mut().halted.take() {
            return h;
        }
        if matches!(e, EvalAltResult::ErrorTerminated(..)) {
            return Halt::Stopped;
        }
        let msg = e.to_string();
        let msg = msg.split(" (line ").next().unwrap_or(&msg);
        Halt::Failed(format!("{what} went wrong: {msg}."))
    }
    fn is_true(&self, text: &Rc<str>, vars: &Vars) -> Result<bool, Halt> {
        Ok(truthy(&self.eval(text, vars)?))
    }
    fn value(&self, v: &Val, vars: &Vars) -> Result<Dynamic, Halt> {
        Ok(match v {
            Val::Fixed(d) => d.clone(),
            Val::Formula(f) => self.eval(f, vars)?,
            Val::List(l) => l.iter().map(|x| self.value(x, vars)).collect::<Result<Array, _>>()?.into(),
        })
    }
    fn num(&self, v: &Val, vars: &Vars) -> Result<f64, Halt> {
        let d = self.value(v, vars)?;
        number(&d).filter(|n| n.is_finite()).ok_or_else(|| Halt::Failed(format!("A number was expected, but this is {}.", show(&d))))
    }
    fn text(&self, t: &str, vars: &Vars) -> Result<String, Halt> {
        let mut out = String::new();
        let mut rest = t;
        while let Some(i) = rest.find("${") {
            let Some(end) = rest[i..].find('}') else { break };
            out += &rest[..i];
            out += &show(&self.eval(&rest[i + 2..i + end].into(), vars)?);
            rest = &rest[i + end + 1..];
        }
        Ok(out + rest)
    }
    fn image_names(&self, refs: &[NameRef], vars: &Vars) -> Result<Vec<String>, Halt> {
        let mut out = vec![];
        for r in refs {
            match r {
                NameRef::Name(n) => out.push(n.to_string()),
                NameRef::Formula(f) => {
                    let d = self.eval(f, vars)?;
                    match d.clone().into_array() {
                        Ok(a) => out.extend(a.iter().map(show)),
                        Err(_) => out.push(show(&d)),
                    }
                }
            }
        }
        Ok(out)
    }

    // ---- looking
    fn any(&self, images: &[String]) -> Result<bool, Halt> {
        let mut c = self.core.borrow_mut();
        for i in images {
            if c.sees(i, None)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Runs the game's own rules for popups and the like. They never run inside themselves.
    fn always(&mut self) -> Result<(), Halt> {
        if self.in_always || self.pack.always.is_empty() {
            return Ok(());
        }
        self.in_always = true;
        let r = self.always_rules();
        self.in_always = false;
        r
    }
    fn always_rules(&mut self) -> Result<(), Halt> {
        let pack = self.pack.clone();
        loop {
            let Some(i) = self.first_match(&pack.always, &Vars::new())? else { return Ok(()) };
            let now = self.core.borrow().device.now();
            // The same rule again shortly after counts as one streak, even when the screen
            // flickered in between.
            let start = match self.streak {
                Some(s) if s.rule == i && now - s.last < STREAK_GAP => s.start,
                _ => now,
            };
            if now - start > STREAK_MAX {
                let line = pack.always[i].line;
                return Err(Halt::Failed(format!("The rule under 'always' on line {line} of game.yaml keeps matching, but the screen does not move on.")));
            }
            self.steps(&pack.always[i].body, &mut Vars::new())?;
            let pause = self.core.borrow().device.pause();
            self.core.borrow_mut().sleep(pause)?;
            let last = self.core.borrow().device.now();
            self.streak = Some(Streak { rule: i, start, last });
        }
    }
    fn first_match(&self, rules: &[Rule], vars: &Vars) -> Result<Option<usize>, Halt> {
        for (i, r) in rules.iter().enumerate() {
            let see = r.see.is_empty() || self.any(&self.image_names(&r.see, vars)?)?;
            if see && r.when.as_ref().map_or(Ok(true), |w| self.is_true(w, vars))? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    /// Looks again and again until `done` says yes. False when the time is up.
    fn until(&mut self, timeout: f64, mut done: impl FnMut(&mut Self) -> Result<bool, Halt>) -> Result<bool, Halt> {
        let start = self.core.borrow().device.now();
        loop {
            self.always()?;
            if done(self)? {
                return Ok(true);
            }
            let (now, pause) = {
                let c = self.core.borrow();
                (c.device.now(), c.device.pause())
            };
            if now - start >= timeout {
                return Ok(false);
            }
            self.core.borrow_mut().sleep(pause)?;
        }
    }
    fn patient(&mut self, p: &Patience, vars: &Vars, what: impl Fn(f64) -> String, done: impl FnMut(&mut Self) -> Result<bool, Halt>) -> Result<bool, Halt> {
        let timeout = self.num(&p.timeout, vars)?;
        let ok = self.until(timeout, done)?;
        if ok || p.optional { Ok(ok) } else { Err(Halt::Failed(what(timeout))) }
    }

    /// Where to tap, in screen pixels. Waits for an image. None when an optional image never shows.
    fn aim(&mut self, t: &Target, p: &Patience, vars: &Vars) -> Result<Option<(f64, f64)>, Halt> {
        let (name, index) = match t {
            Target::At(point) => {
                let size = self.core.borrow_mut().look()?;
                let (x, y) = point.at(&size);
                return Ok(Some(size.to_screen(x, y)));
            }
            Target::Formula(f) => (show(&self.eval(f, vars)?), vec![]),
            Target::Named(n, index) => {
                let mut at = vec![];
                for f in index {
                    let d = self.eval(f, vars)?;
                    at.push(number(&d).map(|v| v as i64).ok_or_else(|| Halt::Failed(format!("A position must be a number, but `{f}` is {}.", show(&d))))?);
                }
                (n.to_string(), at)
            }
        };
        if !self.pack.images.contains_key(name.as_str()) {
            return self.core.borrow_mut().spot(&name, &index).map(Some);
        }
        let mut at = None;
        let shown = name.clone();
        self.patient(p, vars, |t| format!("'{shown}' did not show within {t} seconds."), |r| {
            at = r.core.borrow_mut().find(&name, None)?.first().map(|f| (f.x, f.y));
            Ok(at.is_some())
        })?;
        Ok(at)
    }

    // ---- steps
    fn steps(&mut self, steps: &[Step], vars: &mut Vars) -> Result<Flow, Halt> {
        for s in steps {
            self.core.borrow().check()?;
            self.trail.push((s.file.clone(), s.line));
            self.tell(Event::Step { file: s.file.to_string(), line: s.line, text: describe(&s.op) });
            // On failure the trail stays as it is, to tell where it happened.
            let flow = self.step(s, vars)?;
            self.trail.pop();
            if flow == Flow::Break {
                return Ok(flow);
            }
        }
        Ok(Flow::Next)
    }

    fn step(&mut self, s: &Step, vars: &mut Vars) -> Result<Flow, Halt> {
        match &s.op {
            Op::Tap(t, p) => {
                if let Some((x, y)) = self.aim(t, p, vars)? {
                    self.core.borrow_mut().tap_at(x, y, 0.07)?;
                }
            }
            Op::Hold(t, seconds, p) => {
                let seconds = self.num(seconds, vars)?;
                if let Some((x, y)) = self.aim(t, p, vars)? {
                    self.core.borrow_mut().tap_at(x, y, seconds)?;
                }
            }
            Op::Swipe { from, to, dir, seconds } => {
                let seconds = self.num(seconds, vars)?.max(0.05);
                let p = Patience { timeout: Val::Fixed(10.0.into()), optional: false };
                let (a, b) = match (to, from) {
                    (Some(to), _) => (self.aim(from, &p, vars)?, self.aim(to, &p, vars)?),
                    (None, Target::Named(name, index)) => {
                        let mut at = vec![];
                        for f in index {
                            at.push(number(&self.eval(f, vars)?).unwrap_or(0.0) as i64);
                        }
                        let mut c = self.core.borrow_mut();
                        let size = c.look()?;
                        let r = c.area(name, &at, &size)?;
                        let (x, y, w, h) = (r.x as f64, r.y as f64, r.w as f64, r.h as f64);
                        let (mx, my) = (x + w / 2.0, y + h / 2.0);
                        let (a, b) = match dir {
                            Dir::Up => ((mx, y + h * 0.85), (mx, y + h * 0.15)),
                            Dir::Down => ((mx, y + h * 0.15), (mx, y + h * 0.85)),
                            Dir::Left => ((x + w * 0.85, my), (x + w * 0.15, my)),
                            Dir::Right => ((x + w * 0.15, my), (x + w * 0.85, my)),
                        };
                        (Some(size.to_screen(a.0, a.1)), Some(size.to_screen(b.0, b.1)))
                    }
                    (None, _) => return Err(Halt::Failed("Swipe across an area, or add 'to' for the end point.".into())),
                };
                if let (Some(a), Some(b)) = (a, b) {
                    let mut c = self.core.borrow_mut();
                    c.check()?;
                    c.device.swipe(a, b, seconds)?;
                    let pace = c.pack.pace;
                    c.sleep(pace)?;
                }
            }
            Op::Key(k, seconds) => {
                let seconds = self.num(seconds, vars)?;
                let mut c = self.core.borrow_mut();
                c.check()?;
                c.device.key(k, seconds)?;
                let pace = c.pack.pace;
                c.sleep(pace)?;
            }
            Op::Wait(v) => {
                let n = self.num(v, vars)?;
                self.core.borrow_mut().sleep(n)?;
            }
            Op::WaitFor(images, p) => {
                let names = self.image_names(images, vars)?;
                self.patient(p, vars, |t| format!("{} did not show within {t} seconds.", quoted(&names)), |r| r.any(&names))?;
            }
            Op::WaitGone(images, p) => {
                let names = self.image_names(images, vars)?;
                self.patient(p, vars, |t| format!("{} did not go away within {t} seconds.", quoted(&names)), |r| Ok(!r.any(&names)?))?;
            }
            Op::WaitStill(area, seconds, p) => self.wait_still(area.as_ref(), seconds, p, vars)?,
            Op::Repeat { times, until, body } => {
                let n = self.num(times, vars)?.max(0.0) as u64;
                for _ in 0..n {
                    if let Some(u) = until
                        && self.fresh_truth(u, vars)?
                    {
                        break;
                    }
                    if self.steps(body, vars)? == Flow::Break {
                        break;
                    }
                }
            }
            Op::Break => return Ok(Flow::Break),
            Op::Pick { count, from, best, skip } => self.pick(count, from, best, skip, vars)?,
            Op::Run(file, with) => self.sub_script(file, with, vars)?,
            Op::Stop(t) => {
                let text = self.text(t, vars)?;
                return Err(Halt::Done(text));
            }
        }
        Ok(Flow::Next)
    }

    /// A condition about the screen as it is now.
    fn fresh_truth(&mut self, text: &Rc<str>, vars: &Vars) -> Result<bool, Halt> {
        self.core.borrow_mut().blink();
        self.always()?;
        self.is_true(text, vars)
    }

    fn wait_still(&mut self, area: Option<&Rc<str>>, seconds: &Val, p: &Patience, vars: &Vars) -> Result<(), Halt> {
        let need = self.num(seconds, vars)?;
        let mut last: Option<(Gray, f64)> = None;
        self.patient(p, vars, |t| format!("The screen kept moving for {t} seconds."), |r| {
            let mut c = r.core.borrow_mut();
            let now = c.device.now();
            let pic = match area {
                Some(a) => c.cut(a)?,
                None => {
                    c.look()?;
                    c.shot.as_ref().expect("look() took it").1.clone()
                }
            };
            let since = match &last {
                Some((before, since)) if changed_fraction(before, &pic) < 0.004 => *since,
                _ => now,
            };
            last = Some((pic, since));
            Ok(now - since >= need)
        })?;
        Ok(())
    }

    fn pick(&mut self, count: &Val, from: &Rc<str>, best: &Val, skip: &[NameRef], vars: &Vars) -> Result<(), Halt> {
        let count = self.num(count, vars)?.max(0.0) as usize;
        let best = self.value(best, vars)?.into_array().map_err(|_| Halt::Failed("'best' must be a list of images.".into()))?;
        let skip = self.image_names(skip, vars)?;
        let Some(Slots::Many(slots)) = self.pack.areas.get(from) else {
            return Err(Halt::Failed(format!("'{from}' must be a list of areas.")));
        };
        self.core.borrow_mut().blink();
        let mut ranked: Vec<(usize, i64)> = vec![];
        for i in 1..=slots.len() as i64 {
            let mut c = self.core.borrow_mut();
            let size = c.look()?;
            let area = c.area(from, &[i], &size)?;
            let mut rank = None;
            for s in &skip {
                if c.sees(s, Some(area))? {
                    rank = Some(usize::MAX); // only taken when nothing else is left
                    break;
                }
            }
            if rank.is_none() {
                for (k, b) in best.iter().enumerate() {
                    let all: Vec<String> = b.clone().into_array().map_or_else(|_| vec![show(b)], |a| a.iter().map(show).collect());
                    let mut fits = !all.is_empty();
                    for name in &all {
                        fits = fits && c.sees(name, Some(area))?;
                    }
                    if fits {
                        rank = Some(k);
                        break;
                    }
                }
            }
            ranked.push((rank.unwrap_or(usize::MAX - 1), i));
        }
        ranked.sort();
        // Read all places first: tapping may change the screen.
        for (_, i) in ranked.into_iter().take(count) {
            let mut c = self.core.borrow_mut();
            let (x, y) = c.spot(from, &[i])?;
            c.tap_at(x, y, 0.07)?;
        }
        Ok(())
    }

    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, Halt>) -> Result<T, Halt> {
        if self.depth >= MAX_DEPTH {
            return Err(Halt::Failed("Scripts run each other without end.".into()));
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    fn sub_script(&mut self, file: &Rc<str>, with: &[(Rc<str>, Val)], vars: &Vars) -> Result<(), Halt> {
        let mut given = Vars::new();
        for (k, v) in with {
            given.insert(k.clone(), self.value(v, vars)?);
        }
        let (_, script) = Script::load(&self.pack.dir, file).map_err(|p| {
            let first = p.iter().find(|p| !p.warning).map_or(String::new(), |p| format!(" {} line {}: {}", p.file, p.line, p.message));
            format!("The script '{file}' has mistakes.{first}")
        })?;
        let here = self.trail.len();
        self.deeper(|r| match r.script(&script, &|i| given.get(&i.name).cloned()) {
            // A `stop` inside another script only ends that script.
            Err(Halt::Done(_)) => {
                r.trail.truncate(here);
                Ok(())
            }
            other => other,
        })
    }

}

/// The functions of formulas.
fn formulas(core: &Rc<RefCell<Core>>, stop: StopSwitch) -> Engine {
    type Res<T> = Result<T, Box<EvalAltResult>>;
    let mut e = Engine::new();
    e.set_max_operations(20_000_000);
    e.set_max_call_levels(64);
    e.disable_symbol("eval");
    e.set_module_resolver(rhai::module_resolvers::DummyModuleResolver::new());
    e.on_print(|_| {});
    e.on_debug(|_, _, _| {});
    e.on_progress(move |_| stop.is_stopped().then_some(Dynamic::UNIT));

    /// Passes a halt through the formula engine.
    fn pass<T>(core: &Rc<RefCell<Core>>, f: impl FnOnce(&mut Core) -> Result<T, Halt>) -> Result<T, Box<EvalAltResult>> {
        let mut c = core.borrow_mut();
        f(&mut c).map_err(|h| {
            c.halted = Some(h);
            "stopped".into()
        })
    }
    let area = |c: &mut Core, name: &str, at: &[i64]| -> Result<Rect, Halt> {
        let size = c.look()?;
        Ok(c.area(name, at, &size)?)
    };

    let c = core.clone();
    e.register_fn("see", move |i: &str| -> Res<bool> { pass(&c, |c| c.sees(i, None)) });
    let c = core.clone();
    e.register_fn("see", move |i: &str, a: &str| -> Res<bool> {
        pass(&c, |c| {
            let r = area(c, a, &[])?;
            c.sees(i, Some(r))
        })
    });
    let c = core.clone();
    e.register_fn("see", move |i: &str, a: &str, n: INT| -> Res<bool> {
        pass(&c, |c| {
            let r = area(c, a, &[n])?;
            c.sees(i, Some(r))
        })
    });
    let c = core.clone();
    e.register_fn("count", move |i: &str| -> Res<INT> { pass(&c, |c| Ok(c.find(i, None)?.len() as INT)) });
    let c = core.clone();
    e.register_fn("count", move |i: &str, a: &str| -> Res<INT> {
        pass(&c, |c| {
            let r = area(c, a, &[])?;
            Ok(c.find(i, Some(r))?.len() as INT)
        })
    });
    let c = core.clone();
    e.register_fn("count", move |i: &str, a: &str, n: INT| -> Res<INT> {
        pass(&c, |c| {
            let r = area(c, a, &[n])?;
            Ok(c.find(i, Some(r))?.len() as INT)
        })
    });
    let c = core.clone();
    e.register_fn("elapsed", move || -> f64 {
        let c = c.borrow();
        c.device.now() - c.started
    });
    let c = core.clone();
    e.register_fn("random", move |lo: INT, hi: INT| -> INT { c.borrow_mut().random(lo as f64, hi as f64 + 1.0).floor().min(hi as f64) as INT });
    let c = core.clone();
    e.register_fn("random", move |lo: f64, hi: f64| -> f64 { c.borrow_mut().random(lo, hi) });

    e
}

// ------------------------------------------------------------------------ small helpers

fn answer(v: &serde_json::Value) -> Dynamic {
    use serde_json::Value;
    match v {
        Value::Null => Dynamic::UNIT,
        Value::Bool(b) => (*b).into(),
        Value::Number(n) => n.as_i64().map(Dynamic::from).or(n.as_f64().map(Dynamic::from)).unwrap_or(Dynamic::UNIT),
        Value::String(s) => s.clone().into(),
        Value::Array(a) => a.iter().map(answer).collect::<Array>().into(),
        Value::Object(_) => Dynamic::UNIT,
    }
}

fn number(d: &Dynamic) -> Option<f64> {
    d.as_float().ok().or(d.as_int().ok().map(|i| i as f64))
}

fn truthy(d: &Dynamic) -> bool {
    if let Ok(b) = d.as_bool() {
        b
    } else if let Some(n) = number(d) {
        n != 0.0
    } else if let Some(s) = d.read_lock::<ImmutableString>() {
        !s.is_empty()
    } else {
        !d.is_unit()
    }
}

fn show(d: &Dynamic) -> String {
    if d.is_unit() {
        return "empty".into();
    }
    match d.as_float() {
        // 3.0 reads better as 3.
        Ok(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{f:.0}"),
        _ => d.to_string(),
    }
}

fn quoted(names: &[String]) -> String {
    let all: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    all.join(" or ")
}

/// A few words for the progress display.
fn describe(op: &Op) -> String {
    let target = |t: &Target| match t {
        Target::Named(n, i) => i.iter().fold(n.to_string(), |s, f| format!("{s}[{f}]")),
        Target::Formula(f) => f.to_string(),
        Target::At(_) => "a point".into(),
    };
    let images = |v: &[NameRef]| {
        let all: Vec<&str> = v.iter().map(|n| match n { NameRef::Name(s) | NameRef::Formula(s) => &**s }).collect();
        all.join(", ")
    };
    match op {
        Op::Tap(t, _) => format!("tap {}", target(t)),
        Op::Hold(t, ..) => format!("hold {}", target(t)),
        Op::Swipe { from, .. } => format!("swipe {}", target(from)),
        Op::Key(k, _) => format!("key {k}"),
        Op::Wait(_) => "wait".into(),
        Op::WaitFor(i, _) => format!("wait for {}", images(i)),
        Op::WaitGone(i, _) => format!("wait until {} is gone", images(i)),
        Op::WaitStill(..) => "wait until nothing moves".into(),
        Op::Repeat { .. } => "repeat".into(),
        Op::Break => "leave the loop".into(),
        Op::Pick { from, .. } => format!("pick from {from}"),
        Op::Run(f, _) => format!("run {f}"),
        Op::Stop(_) => "stop".into(),
    }
}
