//! Loads a game's files and a script, and checks them. A script that loads has no known mistakes.

use crate::find::{MIN_COLOUR, MIN_SCORE};
use crate::place::{Area, LineError, Point, Slots};
use crate::rename::{self, Spot, Use};
use crate::spec;
use crate::yaml::{self, Entry, Kind, Node};
use rhai::{Dynamic, Engine, INT, Scope};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub file: String,
    pub line: usize,
    pub message: String,
    /// Worth knowing, but the script can run.
    pub warning: bool,
}

// ------------------------------------------------------------------------------------ the model

/// A value that is fixed or calculated when the step runs.
#[derive(Clone, Debug)]
pub enum Val {
    Fixed(Dynamic),
    Formula(Rc<str>),
    List(Vec<Val>),
}

/// The name of an image, or a formula that gives one or more names.
#[derive(Clone, Debug)]
pub enum NameRef {
    Name(Rc<str>),
    Formula(Rc<str>),
}

#[derive(Clone, Debug)]
pub enum Target {
    /// A name with position formulas: `skill[who][2]`.
    Named(Rc<str>, Vec<Rc<str>>),
    Formula(Rc<str>),
    At(Point),
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub see: Vec<NameRef>,
    pub when: Option<Rc<str>>,
    pub body: Vec<Step>,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub file: Rc<str>,
    pub line: usize,
    pub op: Op,
}

#[derive(Clone, Debug)]
pub struct Patience {
    pub timeout: Val,
    pub optional: bool,
}

#[derive(Clone, Debug)]
pub enum Op {
    Tap(Target, Patience),
    Hold(Target, Val, Patience),
    Swipe { from: Target, to: Target, seconds: Val },
    Key(Rc<str>, Val),
    Wait(Val),
    WaitFor(Vec<NameRef>, Patience),
    WaitGone(Vec<NameRef>, Patience),
    WaitStill(Option<Rc<str>>, Val, Patience),
    Repeat { times: Val, until: Option<Rc<str>>, body: Vec<Step> },
    Run(Rc<str>, Vec<(Rc<str>, Val)>),
    Stop(Rc<str>),
}

/// A question before a script runs.
#[derive(Clone, Debug)]
pub struct Input {
    pub name: Rc<str>,
    pub title: String,
    pub kind: InputKind,
    pub default: Option<Val>,
    pub optional: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub options: Vec<String>,
    pub line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    Number,
    Text,
    YesNo,
    Choice,
    Image,
    List,
}

const KINDS: &[(&str, InputKind)] = &[
    ("number", InputKind::Number),
    ("text", InputKind::Text),
    ("yesno", InputKind::YesNo),
    ("choice", InputKind::Choice),
    ("image", InputKind::Image),
    ("list", InputKind::List),
];

#[derive(Clone, Debug)]
pub struct ImageInfo {
    pub file: PathBuf,
    /// Where to look for it. None: everywhere.
    pub area: Option<Area>,
    pub min_score: f32,
    pub min_colour: f32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PcTarget {
    pub exe: String,
    pub title: Option<String>,
    /// "normal" or "background".
    pub click: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PhoneTarget {
    pub app: String,
}

/// A game's folder, loaded.
pub struct Pack {
    pub dir: PathBuf,
    pub name: String,
    pub pc: Option<PcTarget>,
    pub phone: Option<PhoneTarget>,
    pub images: BTreeMap<Rc<str>, ImageInfo>,
    pub points: BTreeMap<Rc<str>, Slots<Point>>,
    pub areas: BTreeMap<Rc<str>, Slots<Area>>,
    /// Rules for popups and the like, checked whenever a script looks at the screen.
    pub always: Vec<Rule>,
    /// Seconds to wait after every tap.
    pub pace: f64,
    pub problems: Vec<Problem>,
}

pub struct Script {
    pub file: Rc<str>,
    pub name: String,
    pub ask: Vec<Input>,
    /// Longest run in minutes.
    pub limit: f64,
    pub steps: Vec<Step>,
}

pub const GAME_FILE: &str = "game.yaml";
pub const IMAGES_DIR: &str = "images";
pub const SCRIPTS_DIR: &str = "scripts";

/// Names that formulas can use without quotes, so they must look like variables.
pub fn is_name(s: &str) -> bool {
    let mut b = s.bytes();
    b.next().is_some_and(|c| c.is_ascii_lowercase() || c == b'_') && b.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_') && s.len() <= 40 && !RESERVED.contains(&s)
}

const RESERVED: &[&str] = &[
    "true", "false", "let", "const", "if", "else", "unless", "switch", "do", "while", "until", "loop", "for", "in", "continue", "break", "return", "throw", "try",
    "catch", "import", "export", "as", "global", "private", "fn", "this", "is_shared", "print", "debug", "type_of", "eval", "call", "curry", "static", "shared",
    "with", "goto", "exit", "match", "case", "default", "void", "null", "nil", "spawn", "thread", "go", "sync", "async", "await", "yield", "public", "new", "use",
    "module", "package", "var", "super", "see", "count", "elapsed", "random", "truthy",
];

/// Functions that formulas can call.
pub const FUNCTIONS: &[&str] = &["see", "count", "elapsed", "random"];

// ------------------------------------------------------------------------------------ the checker

/// How many single-letter edits turn one word into another (swapping neighbours counts once).
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let mut v = (rows[i - 1][j] + 1).min(rows[i][j - 1] + 1).min(rows[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    v = v.min(rows[i - 2][j - 2] + 1);
                }
                v
            };
        }
    }
    rows[a.len()][b.len()]
}

fn hint<'a>(word: &str, all: impl Iterator<Item = &'a str>) -> String {
    match all.map(|x| (distance(word, x), x)).min() {
        Some((d, x)) if d <= 2 && d < word.chars().count().max(2) => format!(" Did you mean '{x}'?"),
        _ => String::new(),
    }
}

/// Collects problems while turning YAML into steps.
struct Checker {
    problems: Vec<Problem>,
    file: Rc<str>,
    images: BTreeSet<Rc<str>>,
    /// How many positions each point or area name needs.
    points: BTreeMap<Rc<str>, Vec<usize>>,
    areas: BTreeMap<Rc<str>, Vec<usize>>,
    scripts: BTreeSet<String>,
    /// The script's questions, which formulas may use.
    vars: Vec<Rc<str>>,
    rhai: Engine,
    /// Set while finding the values that use a name that is about to change.
    renaming: Option<Renaming>,
}

struct Renaming {
    from: String,
    to: String,
    /// The questions of type image in each script: answers to them in `run … with` are names.
    image_asks: BTreeMap<String, BTreeSet<String>>,
    /// By file.
    found: Vec<(Rc<str>, Spot)>,
}

impl Checker {
    fn new(scripts: BTreeSet<String>) -> Checker {
        let mut rhai = Engine::new();
        rhai.set_strict_variables(true);
        Checker {
            problems: vec![],
            file: GAME_FILE.into(),
            images: BTreeSet::new(),
            points: BTreeMap::new(),
            areas: BTreeMap::new(),
            scripts,
            vars: vec![],
            rhai,
            renaming: None,
        }
    }

    /// While renaming: remembers a value that uses the old name.
    fn uses(&mut self, n: &Node, how: Use) {
        let file = self.file.clone();
        if let (Some(r), Kind::Str(v)) = (&mut self.renaming, &n.kind)
            && how.apply(v, &r.from, &r.to) != *v
        {
            r.found.push((file, Spot { at: n.at, how, value: v.clone() }));
        }
    }
    /// While renaming: remembers where the old name is given to an image, point or area.
    fn names_here(&mut self, e: &Entry) {
        let file = self.file.clone();
        if let Some(r) = &mut self.renaming
            && e.key == r.from
        {
            r.found.push((file, Spot { at: e.key_at, how: Use::Name, value: e.key.clone() }));
        }
    }

    fn add(&mut self, line: usize, message: String, warning: bool) {
        let p = Problem { file: self.file.to_string(), line, message, warning };
        if !self.problems.contains(&p) {
            self.problems.push(p);
        }
    }
    fn bad(&mut self, line: usize, message: impl Into<String>) {
        self.add(line, message.into(), false);
    }
    fn warn(&mut self, line: usize, message: impl Into<String>) {
        self.add(line, message.into(), true);
    }
    fn keep<T>(&mut self, r: Result<T, LineError>) -> Option<T> {
        r.map_err(|(line, m)| self.bad(line, m)).ok()
    }

    fn names(&self) -> impl Iterator<Item = &str> {
        self.images.iter().chain(self.points.keys()).chain(self.areas.keys()).map(|s| &**s)
    }
    fn is_place(&self, name: &str) -> bool {
        self.images.contains(name) || self.points.contains_key(name) || self.areas.contains_key(name)
    }

    fn only(&mut self, n: &Node, allowed: &[&str], what: &str) {
        for e in n.entries() {
            if matches!(e.key.as_str(), "see" | "when") && !allowed.contains(&e.key.as_str()) {
                self.bad(e.line, format!("'{}' starts a rule, and rules belong under 'always' in game.yaml.", e.key));
            } else if !allowed.contains(&e.key.as_str()) {
                let h = hint(&e.key, allowed.iter().copied());
                self.bad(e.line, format!("'{}' does not belong to {what}.{h}", e.key));
            }
        }
    }

    // ---- formulas
    fn scope(&self) -> Scope<'static> {
        let mut s = Scope::new();
        for n in self.names() {
            s.push_constant(n.to_string(), n.to_string());
        }
        for v in &self.vars {
            s.push(v.to_string(), Dynamic::UNIT);
        }
        s
    }
    fn formula_error(&mut self, e: rhai::ParseError, text: &str, line: usize) {
        let msg = e.to_string();
        if let Some(rest) = msg.strip_prefix("Undefined variable: ") {
            let word = rest.split(' ').next().unwrap_or(rest).to_string();
            let vars: Vec<Rc<str>> = self.vars.clone();
            let mut h = hint(&word, vars.iter().map(|v| &**v));
            if h.is_empty() {
                h = hint(&word, self.names());
            }
            self.bad(line, format!("'{word}' is not known here.{h}"));
        } else {
            let msg = msg.split(" (line ").next().unwrap_or(&msg).to_string();
            let shown = if text.contains('\n') { String::new() } else { format!(" `{text}`") };
            self.bad(line, format!("This formula can't be read{shown}: {msg}."));
        }
    }
    /// Calls to functions that don't exist would only show up when the step runs.
    fn check_calls(&mut self, text: &str, line: usize) {
        let known = ["len", "abs", "min", "max", "floor", "ceiling", "round", "sqrt", "to_string", "to_int", "to_float", "contains", "push", "pop", "print", "range", "parse_int", "truthy"];
        let b = text.as_bytes();
        for (i, _) in text.match_indices('(') {
            let mut s = i;
            while s > 0 && (b[s - 1].is_ascii_alphanumeric() || b[s - 1] == b'_') {
                s -= 1;
            }
            let word = &text[s..i];
            let method = s > 0 && b[s - 1] == b'.';
            if !word.is_empty() && !b[s].is_ascii_digit() && !method && !FUNCTIONS.contains(&word) && !known.contains(&word) && !RESERVED.contains(&word) && !text.contains(&format!("fn {word}")) {
                let h = hint(word, FUNCTIONS.iter().copied());
                self.warn(line, format!("There is no function called '{word}'.{h}"));
            }
        }
    }
    fn formula(&mut self, text: &str, line: usize) -> Rc<str> {
        if text.trim().is_empty() {
            self.bad(line, "A formula is missing here.");
        } else if let Err(e) = self.rhai.compile_expression_with_scope(&self.scope(), text) {
            self.formula_error(e, text, line);
        } else {
            self.check_calls(text, line);
        }
        text.into()
    }
    /// Settings that are always formulas. A leading = is allowed but not needed.
    fn always_formula(&mut self, n: &Node) -> Rc<str> {
        self.uses(n, Use::Formula);
        match n.as_text() {
            Some(t) => self.formula(t.strip_prefix('=').unwrap_or(&t), n.line),
            None => {
                self.bad(n.line, "A formula is missing here.");
                "false".into()
            }
        }
    }

    // ---- values
    fn val(&mut self, n: &Node) -> Val {
        match &n.kind {
            Kind::Null => Val::Fixed(Dynamic::UNIT),
            Kind::Bool(b) => Val::Fixed((*b).into()),
            Kind::Int(i) => Val::Fixed((*i as INT).into()),
            Kind::Float(f) => Val::Fixed((*f).into()),
            Kind::Str(s) => match s.strip_prefix('=') {
                Some(f) => {
                    self.uses(n, Use::Formula);
                    Val::Formula(self.formula(f, n.line))
                }
                None => Val::Fixed(s.clone().into()),
            },
            Kind::Seq(v) => Val::List(v.iter().map(|x| self.val(x)).collect()),
            Kind::Map(_) => {
                self.bad(n.line, "A plain value belongs here, not more settings.");
                Val::Fixed(Dynamic::UNIT)
            }
        }
    }
    /// A number or a formula. Formulas may leave out the =.
    fn number(&mut self, n: &Node, what: &str, min: f64) -> Val {
        match &n.kind {
            Kind::Int(_) | Kind::Float(_) => {
                let v = n.as_num().unwrap_or(f64::NAN);
                if v.is_nan() || v < min {
                    self.bad(n.line, format!("{what} must be at least {min}."));
                }
                self.val(n)
            }
            Kind::Str(_) => Val::Formula(self.always_formula(n)),
            _ => {
                self.bad(n.line, format!("{what} must be a number."));
                Val::Fixed(min.into())
            }
        }
    }
    fn number_or(&mut self, n: Option<&Node>, what: &str, min: f64, default: f64) -> Val {
        match n {
            Some(n) => self.number(n, what, min),
            None => Val::Fixed(default.into()),
        }
    }
    fn yes_no(&mut self, n: Option<&Node>) -> bool {
        match n.map(|n| (&n.kind, n.line)) {
            None => false,
            Some((Kind::Bool(b), _)) => *b,
            Some((Kind::Str(s), _)) if matches!(s.as_str(), "yes" | "on") => true,
            Some((Kind::Str(s), _)) if matches!(s.as_str(), "no" | "off") => false,
            Some((_, line)) => {
                self.bad(line, "Write true or false here.");
                false
            }
        }
    }
    fn patience(&mut self, n: &Node, default: f64) -> Patience {
        Patience { timeout: self.number_or(n.get("timeout"), "The waiting time", 0.0, default), optional: self.yes_no(n.get("optional")) }
    }

    // ---- names
    fn image(&mut self, name: &str, line: usize) {
        if self.images.contains(name) {
            return;
        }
        if self.points.contains_key(name) || self.areas.contains_key(name) {
            return self.bad(line, format!("'{name}' is a point or area, but an image is needed here."));
        }
        let h = hint(name, self.images.iter().map(|s| &**s));
        self.bad(line, format!("There is no image called '{name}'.{h}"));
    }
    fn name_ref(&mut self, n: &Node) -> Option<NameRef> {
        let Some(t) = n.as_text() else {
            self.bad(n.line, "An image name is missing here.");
            return None;
        };
        Some(match t.strip_prefix('=') {
            Some(f) => {
                self.uses(n, Use::Formula);
                NameRef::Formula(self.formula(f, n.line))
            }
            None => {
                self.uses(n, Use::Name);
                self.image(&t, n.line);
                NameRef::Name(t.into())
            }
        })
    }
    fn image_list(&mut self, n: &Node) -> Vec<NameRef> {
        match &n.kind {
            Kind::Seq(v) if v.is_empty() => {
                self.bad(n.line, "An image name is missing here.");
                vec![]
            }
            Kind::Seq(v) => v.iter().filter_map(|x| self.name_ref(x)).collect(),
            _ => self.name_ref(n).into_iter().collect(),
        }
    }
    /// The name of one area that is not a list.
    fn area(&mut self, n: &Node) -> Option<Rc<str>> {
        self.uses(n, Use::Name);
        let name = n.as_text().unwrap_or_default();
        match self.areas.get(name.as_str()) {
            Some(shape) if shape.is_empty() => return Some(name.into()),
            Some(_) => self.bad(n.line, format!("'{name}' is a list of areas, but one area is needed here.")),
            None => {
                let h = hint(&name, self.areas.keys().map(|s| &**s));
                self.bad(n.line, format!("There is no area called '{name}'.{h}"));
            }
        }
        None
    }
    fn target(&mut self, n: &Node) -> Option<Target> {
        if matches!(n.kind, Kind::Seq(_) | Kind::Map(_)) {
            return self.keep(Point::parse(n)).map(Target::At);
        }
        self.uses(n, Use::Target);
        let Some(t) = n.as_text() else {
            self.bad(n.line, "What to tap is missing here.");
            return None;
        };
        if let Some(f) = t.strip_prefix('=') {
            return Some(Target::Formula(self.formula(f, n.line)));
        }
        let base = t.split('[').next().unwrap_or("").trim().to_string();
        if !self.images.contains(base.as_str()) && !self.points.contains_key(base.as_str()) {
            if self.areas.contains_key(base.as_str()) {
                self.bad(n.line, format!("'{base}' is an area, but an image or point is needed here."));
            } else {
                let h = hint(&base, self.images.iter().chain(self.points.keys()).map(|s| &**s));
                self.bad(n.line, format!("No image or point is called '{base}'.{h}"));
            }
            return None;
        }
        let mut index = vec![];
        let mut rest = t[t.find('[').unwrap_or(t.len())..].trim();
        while let Some(r) = rest.strip_prefix('[') {
            // Formulas may hold brackets themselves.
            let mut depth = 1;
            let end = r.char_indices().find_map(|(i, c)| {
                depth += (c == '[') as i32 - (c == ']') as i32;
                (depth == 0).then_some(i)
            });
            let Some(end) = end else {
                self.bad(n.line, format!("A ] is missing in '{t}'."));
                return None;
            };
            index.push(self.formula(&r[..end], n.line));
            rest = r[end + 1..].trim();
        }
        if !rest.is_empty() {
            self.bad(n.line, format!("'{rest}' at the end of '{t}' can't be understood."));
        }
        let shape = self.points.get(base.as_str()).cloned().unwrap_or_default();
        if shape.len() != index.len() {
            let example: String = shape.iter().map(|_| "[1]").collect();
            let msg = match (shape.len(), index.len()) {
                (0, _) => format!("'{base}' is not a list, so it takes no [ ]."),
                (want, _) => format!("'{base}' is a list. Write {want} position{}, like {base}{example}.", if want == 1 { "" } else { "s" }),
            };
            self.bad(n.line, msg);
        }
        for (i, len) in index.iter().zip(&shape) {
            if let Ok(v) = i.trim().parse::<i64>()
                && (v < 1 || v as usize > *len)
            {
                self.bad(n.line, format!("'{base}' has positions 1 to {len}, not {v}."));
            }
        }
        Some(Target::Named(base.into(), index))
    }

    // ---- steps
    fn steps(&mut self, n: &Node) -> Vec<Step> {
        match &n.kind {
            Kind::Seq(v) => v.iter().filter_map(|x| self.step(x)).collect(),
            Kind::Null => vec![],
            _ => {
                self.bad(n.line, "A list of steps belongs here. Start each line with '- '.");
                vec![]
            }
        }
    }
    /// The steps inside a step: a `do:` list, or a single step written next to it.
    fn body(&mut self, n: &Node, own: &[&str]) -> Vec<Step> {
        let rest: Vec<Entry> = n.entries().iter().filter(|e| !own.contains(&e.key.as_str()) && e.key != "do").cloned().collect();
        match (n.get("do"), rest.first()) {
            (Some(d), None) => self.steps(d),
            (Some(_), Some(extra)) => {
                self.bad(extra.line, format!("'{}' can't stand next to 'do'. Put it inside the 'do' list.", extra.key));
                vec![]
            }
            (None, None) => {
                self.bad(n.line, "What to do is missing here.");
                vec![]
            }
            (None, Some(first)) => {
                let line = first.line;
                self.step(&Node { line, kind: Kind::Map(rest), at: Default::default() }).into_iter().collect()
            }
        }
    }
    fn rules(&mut self, n: &Node) -> Vec<Rule> {
        if !matches!(n.kind, Kind::Seq(_)) || n.items().is_empty() {
            self.bad(n.line, "A list of rules belongs here, each starting with '- see:' or '- when:'.");
        }
        let mut out = vec![];
        for r in n.items() {
            if !matches!(r.kind, Kind::Map(_)) || (r.get("see").is_none() && r.get("when").is_none()) {
                self.bad(r.line, "A rule needs 'see' or 'when'.");
                continue;
            }
            let see = r.get("see").map(|s| self.image_list(s)).unwrap_or_default();
            let when = r.get("when").map(|w| self.always_formula(w));
            let body = self.body(r, &["see", "when"]);
            out.push(Rule { see, when, body, line: r.line });
        }
        out
    }
    fn vars_map(&mut self, n: &Node) -> Vec<(Rc<str>, Val)> {
        if !matches!(n.kind, Kind::Map(_)) {
            self.bad(n.line, "Names with values belong here, like 'run: 1'.");
        }
        n.entries().iter().map(|e| (Rc::from(e.key.as_str()), self.val(&e.value))).collect()
    }

    fn unknown_step(&mut self, word: &str, line: usize) {
        if spec::REMOVED.contains(&word) {
            return self.bad(line, format!("The step '{word}' no longer exists. Delete it."));
        }
        let h = hint(word, spec::STEPS.iter().map(|s| s.name));
        self.bad(line, format!("There is no step called '{word}'.{h}"));
    }

    fn step(&mut self, n: &Node) -> Option<Step> {
        let line = n.line;
        let done = |c: &Checker, op| Some(Step { file: c.file.clone(), line, op });
        if let Kind::Str(s) = &n.kind {
            return match s.as_str() {
                "stop" => done(self, Op::Stop("".into())),
                _ if spec::step(s).is_some() => {
                    self.bad(line, format!("'{s}' needs a value, like '{s}: …'."));
                    None
                }
                _ => {
                    self.unknown_step(s, line);
                    None
                }
            };
        }
        let entries = n.entries();
        if entries.is_empty() {
            self.bad(line, "A step is missing here.");
            return None;
        }
        if let Some(e) = entries.iter().find(|e| spec::REMOVED.contains(&e.key.as_str())) {
            self.unknown_step(&e.key.clone(), e.line);
            return None;
        }
        // A step that holds a single other step next to it comes first.
        let holder = ["repeat"].into_iter().find(|k| entries.iter().any(|e| e.key == *k));
        let name = holder.map(str::to_string).or_else(|| entries.iter().find(|e| spec::step(&e.key).is_some()).map(|e| e.key.clone()));
        let Some(name) = name else {
            let word = entries.iter().find(|e| !spec::is_setting(&e.key)).unwrap_or(&entries[0]);
            if spec::is_setting(&word.key) {
                let msg = match word.key.as_str() {
                    k @ ("see" | "when") => format!("'{k}' starts a rule, and rules belong under 'always' in game.yaml."),
                    k => format!("'{k}' is a setting. The step it belongs to is missing."),
                };
                self.bad(word.line, msg);
            } else {
                self.unknown_step(&word.key.clone(), word.line);
            }
            return None;
        };
        let value = n.get(&name)?.clone();
        let spec = spec::step(&name)?;
        let mut own: Vec<&str> = vec![spec.name];
        own.extend(spec.extra.iter().map(|e| e.key));
        if holder.is_none() {
            self.only(n, &own, &format!("'{name}'"));
        }
        let op = self.op(&name, &value, n, &own)?;
        done(self, op)
    }

    fn op(&mut self, name: &str, v: &Node, n: &Node, own: &[&str]) -> Option<Op> {
        Some(match name {
            "tap" => {
                let p = self.patience(n, 10.0);
                Op::Tap(self.target(v)?, p)
            }
            "hold" => {
                let p = self.patience(n, 10.0);
                let s = self.number_or(n.get("seconds"), "The holding time", 0.0, 1.0);
                Op::Hold(self.target(v)?, s, p)
            }
            "swipe" => {
                let from = self.target(v);
                let to = match n.get("to") {
                    Some(t) => self.target(t),
                    None => {
                        self.bad(n.line, "Add 'to': where the swipe ends.");
                        None
                    }
                };
                let seconds = self.number_or(n.get("seconds"), "The swiping time", 0.05, 0.5);
                Op::Swipe { from: from?, to: to?, seconds }
            }
            "key" => {
                let k = v.as_text().unwrap_or_default();
                if !spec::is_key(&k) {
                    self.bad(v.line, format!("'{k}' is not a key. Examples: v, 1, F4, esc, enter, space."));
                }
                Op::Key(k.to_lowercase().into(), self.number_or(n.get("seconds"), "The holding time", 0.0, 0.07))
            }
            "wait" => Op::Wait(self.number(v, "The waiting time", 0.0)),
            "wait_for" | "wait_gone" => {
                let p = self.patience(n, 10.0);
                let images = self.image_list(v);
                if name == "wait_for" { Op::WaitFor(images, p) } else { Op::WaitGone(images, p) }
            }
            "wait_still" => {
                let p = self.patience(n, 10.0);
                let s = self.number_or(n.get("seconds"), "The time", 0.0, 1.0);
                Op::WaitStill(if v.is_null() { None } else { self.area(v) }, s, p)
            }
            "repeat" => {
                let times = self.number(v, "The number of times", 0.0);
                let until = n.get("until").map(|u| self.always_formula(u));
                Op::Repeat { times, until, body: self.body(n, own) }
            }
            "run" => {
                let mut f = v.as_text().unwrap_or_default();
                if !f.ends_with(".yaml") {
                    f += ".yaml";
                }
                if *f == *self.file {
                    self.bad(v.line, "A script can't run itself.");
                } else if !self.scripts.contains(&f) {
                    let h = hint(f.trim_end_matches(".yaml"), self.scripts.iter().map(|s| s.trim_end_matches(".yaml")));
                    self.bad(v.line, format!("There is no script called '{}'.{h}", f.trim_end_matches(".yaml")));
                }
                let with = n.get("with").map(|w| self.vars_map(w)).unwrap_or_default();
                // Answers to image questions are names.
                let images = self.renaming.as_ref().and_then(|r| r.image_asks.get(&f).cloned()).unwrap_or_default();
                for e in n.get("with").map(|w| w.entries()).unwrap_or_default() {
                    if images.contains(&e.key) {
                        self.uses(&e.value, Use::Name);
                    }
                }
                Op::Run(f.into(), with)
            }
            "stop" => {
                let t = v.as_text().unwrap_or_default();
                if !v.is_null() && v.as_text().is_none() {
                    self.bad(v.line, "A text belongs here.");
                }
                self.uses(v, Use::Text);
                self.text(&t, v.line);
                Op::Stop(t.into())
            }
            _ => return None,
        })
    }

    /// ${…} inside a text.
    fn text(&mut self, t: &str, line: usize) {
        let mut rest = t;
        while let Some(i) = rest.find("${") {
            match rest[i..].find('}') {
                Some(end) => {
                    self.formula(&rest[i + 2..i + end], line);
                    rest = &rest[i + end + 1..];
                }
                None => return self.bad(line, "A } is missing after ${."),
            }
        }
    }
    fn new_var(&mut self, name: &str, line: usize) {
        if !is_name(name) {
            self.bad(line, format!("'{name}' can't be used as a name. Use small letters, digits and _."));
        } else if self.is_place(name) {
            self.bad(line, format!("'{name}' is already the name of an image, point or area."));
        }
    }
    /// Whether a fixed value suits an input. Formulas are only known when they run.
    fn fits(&mut self, i: &Input, v: &Val, line: usize) {
        let Val::Fixed(d) = v else {
            if matches!(v, Val::List(_)) && i.kind != InputKind::List {
                self.bad(line, format!("'{}' takes one value, not a list.", i.name));
            }
            return;
        };
        if d.is_unit() && i.optional {
            return;
        }
        let num = d.as_float().ok().or(d.as_int().ok().map(|x| x as f64));
        match i.kind {
            InputKind::Number => match num {
                None => self.bad(line, format!("'{}' must be a number.", i.name)),
                Some(x) => {
                    let (lo, hi) = (i.min.unwrap_or(f64::MIN), i.max.unwrap_or(f64::MAX));
                    if x < lo || x > hi {
                        let range = match (i.min, i.max) {
                            (Some(a), Some(b)) => format!("from {a} to {b}"),
                            (Some(a), None) => format!("at least {a}"),
                            (_, b) => format!("at most {}", b.unwrap_or(hi)),
                        };
                        self.bad(line, format!("'{}' must be {range}, not {x}.", i.name));
                    }
                }
            },
            InputKind::YesNo if !d.is_bool() => self.bad(line, format!("'{}' must be true or false.", i.name)),
            InputKind::Choice if !i.options.contains(&d.to_string()) => self.bad(line, format!("'{}' must be one of: {}.", i.name, i.options.join(", "))),
            InputKind::Image => self.image(&d.to_string(), line),
            InputKind::List => self.bad(line, format!("'{}' must be a list, like [1, 2].", i.name)),
            _ => {}
        }
    }

    fn inputs(&mut self, n: Option<&Node>) -> Vec<Input> {
        let Some(n) = n.filter(|n| !n.is_null()) else { return vec![] };
        if !matches!(n.kind, Kind::Map(_)) {
            self.bad(n.line, "Names with settings belong here, like 'runs: { type: number, default: 10 }'.");
        }
        let mut out = vec![];
        for e in n.entries() {
            self.new_var(&e.key, e.line);
            let v = &e.value;
            self.only(v, &["type", "title", "default", "optional", "min", "max", "options"], &format!("'{}'", e.key));
            let word = v.get("type").and_then(|t| t.as_text()).unwrap_or_default();
            let kind = KINDS.iter().find(|k| k.0 == word).map(|k| k.1);
            if kind.is_none() {
                let all: Vec<&str> = KINDS.iter().map(|k| k.0).collect();
                self.bad(v.get("type").map_or(e.line, |t| t.line), format!("The type of '{}' must be one of: {}.", e.key, all.join(", ")));
            }
            let num = |c: &mut Checker, key: &str| v.get(key).and_then(|x| x.as_num().or_else(|| { c.bad(x.line, format!("'{key}' must be a number.")); None }));
            let options = v.get("options").map(|o| o.items().iter().filter_map(|x| x.as_text()).collect()).unwrap_or_default();
            let mut input = Input {
                name: e.key.as_str().into(),
                title: v.get("title").and_then(|t| t.as_text()).unwrap_or_else(|| e.key.replace('_', " ")),
                kind: kind.unwrap_or(InputKind::Text),
                default: None,
                optional: self.yes_no(v.get("optional")),
                min: num(self, "min"),
                max: num(self, "max"),
                options,
                line: e.line,
            };
            if input.kind == InputKind::Choice && input.options.is_empty() {
                self.bad(e.line, format!("'{}' needs options to choose from.", e.key));
            }
            if let Some(d) = v.get("default") {
                if input.kind == InputKind::Image {
                    self.uses(d, Use::Name);
                }
                let val = self.val(d);
                self.fits(&input, &val, d.line);
                input.default = Some(val);
            }
            out.push(input);
        }
        out
    }
}

impl Checker {
    /// Reads a script after the game's files. Its mistakes end up in `problems`.
    fn script(&mut self, file: &str, text: &str) -> Option<Script> {
        self.file = file.into();
        self.vars.clear();
        let n = match yaml::parse(text) {
            Ok(n) => n,
            Err(e) => {
                self.bad(e.line, e.message);
                return None;
            }
        };
        if !n.is_null() && !matches!(n.kind, Kind::Map(_)) {
            self.bad(n.line, "A script starts with 'name:' and 'steps:'.");
        }
        self.only(&n, &["name", "ask", "limit", "steps"], "a script");
        let name = n.get("name").and_then(|t| t.as_text()).unwrap_or_else(|| file.trim_end_matches(".yaml").into());
        let ask = self.inputs(n.get("ask"));
        self.vars.extend(ask.iter().map(|i| i.name.clone()));
        let limit = match n.get("limit") {
            None => 180.0,
            Some(l) => l.as_num().filter(|v| *v > 0.0).unwrap_or_else(|| {
                self.bad(l.line, "'limit' is the longest run in minutes.");
                180.0
            }),
        };
        let steps = match n.get("steps") {
            Some(s) => self.steps(s),
            None => vec![],
        };
        Some(Script { file: file.into(), name, ask, limit, steps })
    }
}

/// What renaming an image, point or area changes in the game's files.
pub struct RenamePlan {
    /// The new text of each file that uses the name: game.yaml or a script.
    pub texts: Vec<(String, String)>,
    /// Scripts that can't be read, which keep the old name.
    pub skipped: Vec<String>,
}

/// What renaming the image, point or area `from` to `to` changes in the game's files.
pub fn rename_plan(dir: &Path, from: &str, to: &str) -> Result<RenamePlan, String> {
    let game = std::fs::read_to_string(dir.join(GAME_FILE)).map_err(|e| format!("game.yaml can't be read: {e}"))?;
    if let Err(e) = yaml::parse(&game) {
        return Err(format!("game.yaml has a mistake on line {}, so names in it can't be changed. Fix it first.", e.line));
    }
    let files = script_files(dir);
    let mut scripts = vec![];
    let mut image_asks = BTreeMap::new();
    let mut skipped = vec![];
    for f in &files {
        let Ok(text) = std::fs::read_to_string(dir.join(SCRIPTS_DIR).join(f)) else {
            skipped.push(f.clone());
            continue;
        };
        let Ok(n) = yaml::parse(&text) else {
            skipped.push(f.clone());
            continue;
        };
        let asks = n.get("ask").map(|a| a.entries()).unwrap_or_default();
        if asks.iter().any(|e| e.key == to) {
            return Err(format!("The script '{}' has a question called '{to}'. Choose another name.", f.trim_end_matches(".yaml")));
        }
        let images = asks.iter().filter(|e| e.value.get("type").and_then(|t| t.as_text()).as_deref() == Some("image")).map(|e| e.key.clone()).collect();
        image_asks.insert(f.clone(), images);
        scripts.push((f.clone(), text));
    }
    let mut c = Checker::new(files.iter().cloned().collect());
    c.renaming = Some(Renaming { from: from.into(), to: to.into(), image_asks, found: vec![] });
    Pack::load_into(dir, Some((GAME_FILE, &game)), &mut c);
    for (f, text) in &scripts {
        c.script(f, text);
    }
    let found = c.renaming.take().map(|r| r.found).unwrap_or_default();
    let mut out = vec![];
    for (file, text) in std::iter::once((GAME_FILE.to_string(), game)).chain(scripts) {
        let mine: Vec<&Spot> = found.iter().filter(|(f, _)| **f == *file).map(|(_, s)| s).collect();
        let changed = rename::apply(&text, &mine, from, to);
        if changed != text {
            out.push((file, changed));
        }
    }
    Ok(RenamePlan { texts: out, skipped })
}

// ------------------------------------------------------------------------------------ loading

fn files(dir: &Path, ext: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|d| d.flatten().filter_map(|f| f.file_name().into_string().ok()).filter(|n| n.ends_with(ext) && !n.starts_with('.')).collect())
        .unwrap_or_default();
    out.sort();
    out
}

pub fn script_files(dir: &Path) -> Vec<String> {
    files(&dir.join(SCRIPTS_DIR), ".yaml")
}

impl Pack {
    /// Loads what it can. Mistakes end up in `problems`.
    pub fn load(dir: &Path) -> Pack {
        Pack::load_with(dir, None).0
    }

    /// Mistakes the game would have if one of its own files had this text.
    pub fn check(dir: &Path, file: &str, text: &str) -> Vec<Problem> {
        Pack::load_with(dir, Some((file, text))).0.problems
    }

    /// `instead` replaces the text of one file.
    fn load_with(dir: &Path, instead: Option<(&str, &str)>) -> (Pack, Checker) {
        let mut c = Checker::new(script_files(dir).into_iter().collect());
        let pack = Pack::load_into(dir, instead, &mut c);
        (pack, c)
    }

    fn load_into(dir: &Path, instead: Option<(&str, &str)>, c: &mut Checker) -> Pack {
        let mut pack = Pack {
            dir: dir.to_path_buf(),
            name: dir.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            pc: None,
            phone: None,
            images: BTreeMap::new(),
            points: BTreeMap::new(),
            areas: BTreeMap::new(),
            always: vec![],
            pace: 0.3,
            problems: vec![],
        };
        for file in files(&dir.join(IMAGES_DIR), ".png") {
            let name = file.trim_end_matches(".png");
            if is_name(name) {
                c.images.insert(name.into());
                let info = ImageInfo { file: dir.join(IMAGES_DIR).join(&file), area: None, min_score: MIN_SCORE, min_colour: MIN_COLOUR };
                pack.images.insert(name.into(), info);
            } else {
                c.warn(1, format!("The image '{file}' can't be used. Rename it with small letters, digits and _."));
            }
        }
        let game = read_yaml(c, dir, GAME_FILE, true, instead);
        if let Some(g) = &game {
            pack.read_game(g, c);
        }
        if let Some(r) = game.as_ref().and_then(|g| g.get("always")).filter(|r| !r.is_null()) {
            pack.always = c.rules(r);
        }
        pack.problems = std::mem::take(&mut c.problems);
        pack
    }

    fn read_game(&mut self, g: &Node, c: &mut Checker) {
        c.only(g, &["format", "name", "screen", "run_on", "pace", "points", "areas", "images", "always"], "a game");
        if let Some(n) = g.get("name").and_then(|n| n.as_text()) {
            self.name = n;
        }
        if let Some(f) = g.get("format")
            && f.as_num() != Some(1.0)
        {
            c.bad(f.line, "This file was made for a newer Agent Zero.");
        }
        if let Some(p) = g.get("pace") {
            match p.as_num() {
                Some(v) if (0.0..=10.0).contains(&v) => self.pace = v,
                _ => c.bad(p.line, "'pace' is the pause after a tap, from 0 to 10 seconds."),
            }
        }
        if let Some(r) = g.get("run_on") {
            c.only(r, &["pc", "phone"], "'run_on'");
            if let Some(pc) = r.get("pc") {
                c.only(pc, &["exe", "title", "click"], "'pc'");
                let text = |k| pc.get(k).and_then(|x| x.as_text());
                let click = text("click").unwrap_or("normal".into());
                if click != "normal" && click != "background" {
                    c.bad(pc.line, "'click' must be normal or background.");
                }
                match text("exe") {
                    Some(exe) => self.pc = Some(PcTarget { exe, title: text("title"), click }),
                    None => c.bad(pc.line, "'pc' needs 'exe', like StarRail.exe."),
                }
            }
            if let Some(phone) = r.get("phone") {
                c.only(phone, &["app"], "'phone'");
                match phone.get("app").and_then(|x| x.as_text()) {
                    Some(app) => self.phone = Some(PhoneTarget { app }),
                    None => c.bad(phone.line, "'phone' needs 'app', like com.example.game."),
                }
            }
        }
        for e in g.get("points").map(|p| p.entries()).unwrap_or_default() {
            c.names_here(e);
            c.new_var(&e.key, e.line);
            if let Some(p) = c.keep(Slots::parse(&e.value, Point::parse)) {
                c.points.insert(e.key.as_str().into(), p.shape());
                self.points.insert(e.key.as_str().into(), p);
            }
        }
        for e in g.get("areas").map(|p| p.entries()).unwrap_or_default() {
            c.names_here(e);
            c.new_var(&e.key, e.line);
            if let Some(a) = c.keep(Slots::parse(&e.value, Area::parse)) {
                c.areas.insert(e.key.as_str().into(), a.shape());
                self.areas.insert(e.key.as_str().into(), a);
            }
        }
        for e in g.get("images").map(|p| p.entries()).unwrap_or_default() {
            c.names_here(e);
            if let Some(i) = e.value.get("in") {
                c.uses(i, Use::Name);
            }
            c.only(&e.value, &["in", "score", "colour"], "an image");
            let Some(info) = self.images.get_mut(e.key.as_str()) else {
                let h = hint(&e.key, c.images.iter().map(|s| &**s));
                c.warn(e.line, format!("There is no picture called '{}.png' in the images folder.{h}", e.key));
                continue;
            };
            if let Some(i) = e.value.get("in") {
                info.area = match i.as_text() {
                    None => c.keep(Area::parse(i)),
                    Some(name) => match self.areas.get(name.as_str()) {
                        Some(Slots::One(a)) => Some(*a),
                        _ => {
                            c.bad(i.line, format!("There is no single area called '{name}'."));
                            None
                        }
                    },
                };
            }
            for (key, slot) in [("score", &mut info.min_score), ("colour", &mut info.min_colour)] {
                if let Some(s) = e.value.get(key) {
                    match s.as_num() {
                        Some(v) if (0.3..=1.0).contains(&v) => *slot = v as f32,
                        _ => c.bad(s.line, format!("'{key}' must be a number from 0.3 to 1.")),
                    }
                }
            }
        }
    }
}

fn read_yaml(c: &mut Checker, dir: &Path, file: &str, needed: bool, instead: Option<(&str, &str)>) -> Option<Node> {
    c.file = file.into();
    let text = match instead {
        Some((name, text)) if name == file => text.to_string(),
        _ => match std::fs::read_to_string(dir.join(file)) {
            Ok(t) => t,
            Err(_) if !needed => return None,
            Err(e) => {
                c.bad(1, format!("{file} can't be read: {e}"));
                return None;
            }
        },
    };
    match yaml::parse(&text) {
        Ok(n) => Some(n),
        Err(e) => {
            c.bad(e.line, e.message);
            None
        }
    }
}

impl Script {
    /// Reads a script's text. Returns it when it can run, and everything worth saying about it.
    pub fn parse(dir: &Path, file: &str, text: &str) -> (Pack, Option<Script>, Vec<Problem>) {
        let (pack, mut c) = Pack::load_with(dir, None);
        let script = c.script(file, text);
        let mut problems = std::mem::take(&mut c.problems);
        problems.extend(pack.problems.iter().cloned());
        let ok = problems.iter().all(|p| p.warning);
        (pack, script.filter(|_| ok), problems)
    }

    pub fn load(dir: &Path, file: &str) -> Result<(Pack, Script), Vec<Problem>> {
        let one = |message: String| vec![Problem { file: file.into(), line: 1, message, warning: false }];
        let text = std::fs::read_to_string(dir.join(SCRIPTS_DIR).join(file)).map_err(|e| one(format!("The script can't be read: {e}")))?;
        match Script::parse(dir, file, &text) {
            (pack, Some(script), _) => Ok((pack, script)),
            (_, None, problems) => Err(problems),
        }
    }
}
