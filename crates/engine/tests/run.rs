//! What scripts do, one feature at a time, on a small pretend screen.

mod common;
use common::world::{Fake, Ran, World, run};
use common::{H, TempGame, W, game};
use engine::run::{Event, StopSwitch};

type Hook = Box<dyn FnMut(&mut Board, &str)>;

/// Shows pictures at fixed spots and notes everything that is done to it.
#[derive(Default)]
struct Board {
    shown: Vec<(String, i32, i32)>,
    done: Vec<String>,
    /// What a press on a picture does.
    hook: Option<Hook>,
    /// Things that happen by themselves: when, what.
    later: Vec<(f64, Box<dyn FnOnce(&mut Board)>)>,
    stop_after: Option<(f64, StopSwitch)>,
}

impl Board {
    fn new(shown: &[(&str, i32, i32)]) -> Board {
        Board { shown: shown.iter().map(|(n, x, y)| (n.to_string(), *x, *y)).collect(), ..Default::default() }
    }
    fn show(&mut self, n: &str, x: i32, y: i32) {
        self.shown.push((n.into(), x, y));
    }
    fn hide(&mut self, n: &str) {
        self.shown.retain(|s| s.0 != n);
    }
    fn on_press(mut self, f: impl FnMut(&mut Board, &str) + 'static) -> Board {
        self.hook = Some(Box::new(f));
        self
    }
    fn at(mut self, seconds: f64, f: impl FnOnce(&mut Board) + 'static) -> Board {
        self.later.push((100.0 + seconds, Box::new(f)));
        self
    }
}

impl World for Board {
    fn shows(&self) -> Vec<(String, i32, i32)> {
        self.shown.clone()
    }
    fn press(&mut self, x: f64, y: f64, seconds: f64) {
        let hit = self.shown.iter().rev().find(|(_, l, t)| x >= *l as f64 && y >= *t as f64 && x < (*l + W as i32) as f64 && y < (*t + H as i32) as f64).map(|s| s.0.clone());
        let held = if seconds > 0.2 { format!(" for {seconds}") } else { String::new() };
        match hit {
            Some(n) => {
                self.done.push(format!("{n}{held}"));
                if let Some(mut f) = self.hook.take() {
                    f(self, &n);
                    self.hook = Some(f);
                }
            }
            None => self.done.push(format!("{:.0},{:.0}{held}", x, y)),
        }
    }
    fn swipe(&mut self, a: (f64, f64), b: (f64, f64)) {
        self.done.push(format!("swipe {:.0},{:.0} to {:.0},{:.0}", a.0, a.1, b.0, b.1));
    }
    fn key(&mut self, key: &str) {
        self.done.push(format!("key {key}"));
    }
    fn pass(&mut self, now: f64) {
        while let Some(i) = self.later.iter().position(|l| l.0 <= now) {
            let (_, f) = self.later.remove(i);
            f(self);
        }
        if let Some((t, s)) = &self.stop_after
            && now >= *t
        {
            s.stop();
        }
    }
}

struct Out {
    ran: Ran,
    done: Vec<String>,
    seconds: f64,
}

/// Lines before the first step of a test script.
const HEADER: usize = 4;

fn play_in(g: &TempGame, board: Board, steps: &str) -> Out {
    let body: String = steps.lines().map(|l| format!("  {l}\n")).collect();
    std::fs::write(g.0.join("scripts/t.yaml"), format!("ask:\n  runs: {{ type: number, default: 3 }}\n  n: {{ type: number, default: 0 }}\nsteps:\n{body}")).unwrap();
    let device = Fake::new(board);
    let (world, now) = (device.world.clone(), device.now.clone());
    let ran = run(g, "t.yaml", device, &[], StopSwitch::default());
    let out = Out { ran, done: world.borrow().done.clone(), seconds: *now.borrow() - 100.0 };
    out
}
fn play(board: Board, steps: &str) -> Out {
    play_in(&game("tower"), board, steps)
}
fn finished(o: &Out) -> &str {
    match &o.ran.end {
        Event::Finished { text } => text,
        e => panic!("{e:?}"),
    }
}
fn failed(o: &Out) -> (&str, usize, &str) {
    match &o.ran.end {
        Event::Failed { file, line, text } => (file, line - HEADER, text),
        e => panic!("{e:?}"),
    }
}

#[test]
fn tap_waits_for_the_image_and_hits_its_middle() {
    let o = play(Board::new(&[]).at(3.0, |b| b.show("start", 700, 300)), "- tap: start");
    assert_eq!((finished(&o), &o.done[..]), ("Finished.", &["start".to_string()][..]));
    assert!(o.seconds > 3.0 && o.seconds < 4.5, "{}", o.seconds);
}

#[test]
fn tap_gives_up_after_its_time() {
    let o = play(Board::new(&[]), "- wait: 1\n- tap: start\n  timeout: 4");
    assert_eq!(failed(&o), ("t.yaml", 2, "'start' did not show within 4 seconds."));
    assert!(o.ran.picture, "the last picture is kept");
    assert!(o.seconds > 4.9 && o.seconds < 6.5, "{}", o.seconds);
    let o = play(Board::new(&[]), "- tap: start\n  timeout: 1\n  optional: true\n- tap: [10, 20]");
    assert_eq!((finished(&o), &o.done[..]), ("Finished.", &["10,20".to_string()][..]));
}

#[test]
fn points_areas_slots_holds_and_swipes() {
    let o = play(
        Board::new(&[]),
        "- tap: basic[2]\n- tap: enemy[n + 1]\n- tap: next_room\n- tap: { right: 100, top: 50 }\n- hold: basic[1]\n  seconds: 2\n- swipe: enemy[1]\n- swipe: enemy[1]\n  dir: right\n- swipe: basic[1]\n  to: basic[2]\n  seconds: 1\n- key: F4",
    );
    assert_eq!(finished(&o), "Finished.");
    assert_eq!(o.done, ["400,640", "835,300", "640,360", "1180,50", "200,640 for 2", "swipe 835,370 to 835,230", "swipe 782,300 to 888,300", "swipe 200,640 to 400,640", "key f4"]);
}

#[test]
fn a_position_that_does_not_exist_is_explained() {
    let o = play(Board::new(&[]), "- tap: enemy[n + 4]");
    assert_eq!(failed(&o), ("t.yaml", 1, "There is no enemy[4]. Possible: enemy[1 to 3]."));
}

#[test]
fn waiting() {
    let o = play(Board::new(&[("start", 100, 100)]).at(2.0, |b| b.hide("start")).at(4.0, |b| b.show("dead", 500, 400)), "- wait_gone: start\n- wait_for: [crown, dead]\n- stop: ok");
    assert_eq!(finished(&o), "ok");
    assert!((4.0..5.0).contains(&o.seconds), "{}", o.seconds);
    let o = play(Board::new(&[("start", 100, 100)]), "- wait_gone: start\n  timeout: 2");
    assert_eq!(failed(&o).2, "'start' did not go away within 2 seconds.");
    let o = play(Board::new(&[]), "- wait_for: [crown, dead]\n  timeout: 1\n  optional: true");
    assert_eq!(finished(&o), "Finished.");
}

#[test]
fn wait_still_waits_for_movement_to_end() {
    let mut b = Board::new(&[("start", 100, 100)]);
    for i in 1..8 {
        b = b.at(i as f64 * 0.5, move |b| b.shown[0].1 = 100 + i * 60);
    }
    let o = play(b, "- wait_still:\n  seconds: 1.5\n- stop: ${elapsed()}");
    let t: f64 = finished(&o).parse().unwrap();
    assert!(t > 4.9 && t < 6.0, "{t}");
    let mut b = Board::new(&[("start", 100, 100)]);
    for i in 1..60 {
        b = b.at(i as f64 * 0.5, move |b| b.shown[0].1 = 100 + i % 5 * 90);
    }
    assert_eq!(failed(&play(b, "- wait_still:\n  timeout: 5")).2, "The screen kept moving for 5 seconds.");
}

#[test]
fn repeating() {
    // runs is 3. The second repeat ends early once the crown shows, after the fifth tap.
    let b = Board::new(&[("start", 0, 0)]).on_press(|b, _| {
        if b.done.len() == 5 {
            b.show("crown", 300, 300);
        }
    });
    let o = play(b, "- repeat: runs\n  tap: start\n- repeat: 10\n  until: see(crown)\n  tap: start");
    assert_eq!((finished(&o), o.done.len()), ("Finished.", 5));
    let o = play(Board::new(&[]), "- repeat: =runs - 1\n  tap: [3, 3]\n- repeat: 0\n  tap: [4, 4]");
    assert_eq!(o.done, ["3,3", "3,3"]);
    let o = play(Board::new(&[]), "- repeat: 2\n  do:\n    - repeat: 5\n      do:\n        - tap: [1, 1]\n        - break\n- tap: [2, 2]");
    assert_eq!(o.done, ["1,1", "1,1", "2,2"], "break leaves the innermost repeat");
}

#[test]
fn picking() {
    // rewards: 1 shield, 2 crown, 3 crown and potion
    let b = || Board::new(&[("shield", 320, 320), ("crown", 670, 320), ("crown", 1020, 320), ("potion", 1020, 400)]);
    let o = play(b(), "- pick: 2\n  from: reward\n  best: [sword, crown, shield]");
    assert_eq!(o.done, ["775,475", "1125,475"]);
    let o = play(b(), "- pick: 2\n  from: reward\n  best: [[crown, potion], shield]\n  skip: [sword]");
    assert_eq!(o.done, ["1125,475", "425,475"]);
    let o = play(b(), "- pick: 3\n  from: reward\n  best: [crown, shield]\n  skip: [potion]");
    assert_eq!(o.done, ["775,475", "425,475", "1125,475"], "a place to avoid is only taken last");
}

fn with_rules(rules: &str) -> TempGame {
    let g = game("tower");
    let y = std::fs::read_to_string(g.0.join("game.yaml")).unwrap() + "\nimages:\n  potion: { in: [580, 280, 110, 80] }\n  start: { in: [80, 80, 110, 80] }\nalways:\n" + rules;
    std::fs::write(g.0.join("game.yaml"), y).unwrap();
    g
}

#[test]
fn always_rules_handle_popups_while_waiting() {
    let g = with_rules("  - see: potion\n    tap: potion\n");
    let b = Board::new(&[])
        .at(1.0, |b| b.show("potion", 600, 300))
        .at(6.0, |b| b.show("start", 100, 100))
        .on_press(|b, n| b.hide(n));
    let o = play_in(&g, b, "- tap: start");
    assert_eq!((finished(&o), &o.done[..]), ("Finished.", &["potion".to_string(), "start".into()][..]));
    // A popup that can't be closed ends the run instead of looping forever.
    let o = play_in(&g, Board::new(&[("potion", 600, 300)]), "- tap: start\n  timeout: 500");
    assert!(failed_any(&o).contains("The rule under 'always'"), "{:?}", o.ran.end);
    assert!((180.0..190.0).contains(&o.seconds), "{}", o.seconds);
    // The same when the popup flickers.
    let mut b = Board::new(&[("potion", 600, 300)]);
    for i in 0..400 {
        b = b.at(i as f64 * 0.9, |b| b.hide("potion")).at(i as f64 * 0.9 + 0.3, |b| {
            b.hide("potion");
            b.show("potion", 600, 300);
        });
    }
    let o = play_in(&g, b, "- wait_for: start\n  timeout: 500");
    assert!(failed_any(&o).contains("The rule under 'always'"), "{:?}", o.ran.end);
    // A popup that comes back now and then is fine.
    let mut b = Board::new(&[]).on_press(|b, n| b.hide(n));
    for i in 0..20 {
        b = b.at(i as f64 * 20.0, |b| b.show("potion", 600, 300));
    }
    let o = play_in(&g, b, "- wait_for: start\n  timeout: 395\n  optional: true");
    assert_eq!((finished(&o), o.done.len()), ("Finished.", 20));
}

#[test]
fn an_always_rule_can_end_the_run() {
    let g = with_rules("  - see: potion\n    stop: Out of potions\n");
    let o = play_in(&g, Board::new(&[]).at(3.0, |b| b.show("potion", 600, 300)), "- tap: start\n  timeout: 60");
    assert_eq!(finished(&o), "Out of potions");
    assert!(o.seconds < 5.0, "{}", o.seconds);
}

fn failed_any(o: &Out) -> String {
    match &o.ran.end {
        Event::Failed { text, .. } => text.clone(),
        e => panic!("{e:?}"),
    }
}

#[test]
fn stopping_is_quick_everywhere() {
    for steps in ["- wait: 500", "- tap: start\n  timeout: 500", "- repeat: 100000\n  wait: 0.2"] {
        let g = game("tower");
        let body: String = steps.lines().map(|l| format!("  {l}\n")).collect();
        std::fs::write(g.0.join("scripts/t.yaml"), format!("steps:\n{body}")).unwrap();
        let stop = StopSwitch::default();
        let mut b = Board::new(&[]);
        b.stop_after = Some((105.0, stop.clone()));
        let device = Fake::new(b);
        let now = device.now.clone();
        let ran = run(&g, "t.yaml", device, &[], stop);
        assert_eq!(ran.end, Event::Stopped, "{steps}");
        assert!(!ran.picture);
        let t = *now.borrow() - 100.0;
        assert!((5.0..5.3).contains(&t), "{steps}: stopped after {t}");
    }
}

#[test]
fn a_run_has_a_time_limit() {
    let g = game("tower");
    std::fs::write(g.0.join("scripts/t.yaml"), "limit: 2\nsteps:\n  - wait: 5000\n").unwrap();
    let device = Fake::new(Board::new(&[]));
    let now = device.now.clone();
    let ran = run(&g, "t.yaml", device, &[], StopSwitch::default());
    assert!(matches!(&ran.end, Event::Failed { text, .. } if text.contains("time limit")), "{:?}", ran.end);
    assert!((120.0..121.0).contains(&(*now.borrow() - 100.0)));
}

#[test]
fn scripts_run_each_other() {
    let g = game("tower");
    std::fs::write(g.0.join("scripts/sub.yaml"), "ask:\n  a: { type: number, default: 1 }\nsteps:\n  - tap: enemy[a]\n").unwrap();
    std::fs::write(g.0.join("scripts/early.yaml"), "steps:\n  - stop: early\n  - tap: [1, 1]\n").unwrap();
    let o = play_in(&g, Board::new(&[]), "- run: sub\n- run: sub\n  with: { a: =runs - 1 }\n- run: sub.yaml\n  with: { a: 3 }\n- run: early\n- tap: next_room");
    assert_eq!(finished(&o), "Finished.");
    assert_eq!(o.done, ["835,300", "1005,300", "1175,300", "640,360"], "a stop in another script only ends that script");
    // Mistakes inside are reported where they are, with the way there.
    let o = play_in(&g, Board::new(&[]), "- wait: 1\n- run: sub\n  with: { a: =runs + 5 }");
    assert_eq!(o.ran.end, Event::Failed { file: "sub.yaml".into(), line: 4, text: "There is no enemy[8]. Possible: enemy[1 to 3]. (used by t.yaml line 6)".into() });
    std::fs::write(g.0.join("scripts/a.yaml"), "steps:\n  - run: b\n").unwrap();
    std::fs::write(g.0.join("scripts/b.yaml"), "steps:\n  - run: a\n").unwrap();
    let o = play_in(&g, Board::new(&[]), "- run: a");
    assert!(failed_any(&o).contains("run each other without end"), "{:?}", o.ran.end);
}

#[test]
fn answers_replace_defaults_and_are_checked() {
    let g = game("tower");
    std::fs::write(g.0.join("scripts/t.yaml"), "ask:\n  runs: { type: number, default: 3, max: 10 }\n  mode: { type: choice, options: [easy, hard], default: easy }\n  fast: { type: yesno, default: false }\n  must: { type: number }\nsteps:\n  - stop: ${runs} ${mode} ${fast} ${must}\n").unwrap();
    let go = |a: &[(&str, serde_json::Value)]| run(&g, "t.yaml", Fake::new(Board::new(&[])), a, StopSwitch::default()).end;
    let said = |text: &str| Event::Finished { text: text.into() };
    assert_eq!(go(&[("must", 1.into())]), said("3 easy false 1"));
    assert_eq!(go(&[("must", 2.5.into()), ("runs", 7.into()), ("mode", "hard".into()), ("fast", true.into())]), said("7 hard true 2.5"));
    assert!(matches!(go(&[]), Event::Failed { text, .. } if text == "'must' has no value."));
    assert!(matches!(go(&[("must", 1.into()), ("runs", 99.into())]), Event::Failed { text, .. } if text == "'runs' can't be 99."));
}

#[test]
fn the_same_script_works_on_other_screens() {
    for (w, h) in [(1280usize, 720usize), (1920, 1080), (2560, 1440), (1600, 900)] {
        let g = game("tower");
        std::fs::write(g.0.join("scripts/t.yaml"), "steps:\n  - tap: start\n  - tap: basic[1]\n  - tap: { right: 100, bottom: 50 }\n").unwrap();
        let mut d = Fake::new(Board::new(&[("start", 700, 300)]));
        (d.width, d.height) = (w, h);
        let world = d.world.clone();
        let ran = run(&g, "t.yaml", d, &[], StopSwitch::default());
        assert!(matches!(ran.end, Event::Finished { .. }), "{w}x{h}: {:?}", ran.end);
        assert_eq!(world.borrow().done, ["start", "200,640", "1180,670"], "{w}x{h}");
    }
    // A wider phone: things at the right edge move with it.
    let g = game("tower");
    std::fs::write(g.0.join("scripts/t.yaml"), "steps:\n  - tap: { right: 100, bottom: 50 }\n  - tap: next_room\n").unwrap();
    let mut d = Fake::new(Board::new(&[]));
    (d.width, d.height) = (2480, 1116);
    let world = d.world.clone();
    run(&g, "t.yaml", d, &[], StopSwitch::default());
    assert_eq!(world.borrow().done, ["1500,670", "800,360"]);
}

#[test]
fn one_look_answers_many_questions() {
    let d = Fake::new(Board::new(&[("crown", 100, 100)]));
    let grabs = d.grabs.clone();
    let g = game("tower");
    std::fs::write(g.0.join("scripts/t.yaml"), "steps:\n  - stop: ${see(sword) || see(shield) || see(potion) || see(crown) && count(crown) == 1} ${see(crown)}\n").unwrap();
    let ran = run(&g, "t.yaml", d, &[], StopSwitch::default());
    assert_eq!((ran.end, *grabs.borrow()), (Event::Finished { text: "true true".into() }, 1));
}

#[test]
fn progress_is_told_step_by_step() {
    let o = play(Board::new(&[("start", 100, 100)]), "- tap: start\n- repeat: 1\n  do:\n    - wait: 1\n- stop: Bye ${runs}");
    let lines: Vec<(usize, &str)> = o.ran.events.iter().filter_map(|e| if let Event::Step { line, text, .. } = e { Some((line - HEADER, text.as_str())) } else { None }).collect();
    assert_eq!(lines, [(1, "tap start"), (2, "repeat"), (4, "wait"), (5, "stop")]);
    assert_eq!(finished(&o), "Bye 3");
}
