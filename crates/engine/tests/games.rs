//! A whole session of a sample game. The pretend game plays by its own rules and notes whether the
//! script behaved.

mod common;
use common::world::{Fake, World, near, run};
use common::{H, W, game};
use engine::run::{Event, StopSwitch};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
        (0..10).for_each(|_| {
            r.next();
        });
        r
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

fn inside(x: f64, y: f64, l: i32, t: i32, w: usize, h: usize) -> bool {
    x >= l as f64 && y >= t as f64 && x < (l + w as i32) as f64 && y < (t + h as i32) as f64
}
fn on(places: &[(&str, i32, i32)], x: f64, y: f64, shown: &[&str]) -> Option<String> {
    places.iter().find(|p| shown.contains(&p.0) && inside(x, y, p.1, p.2, W, H)).map(|p| p.0.to_string())
}
// ============================================================================ Star-Rail-like

const RAIL: &[(&str, i32, i32)] = &[
    ("challenge", 1100, 620),
    ("start_challenge", 1100, 560),
    ("auto_off", 1150, 20),
    ("speed_1x", 1050, 20),
    ("victory", 560, 100),
    ("fight_again", 800, 600),
    ("leave", 400, 600),
    ("power_empty", 560, 300),
    ("reconnect", 600, 400),
    ("month_card", 600, 300),
];

#[derive(Clone, Debug, PartialEq)]
enum R {
    Ready,
    Team,
    Battle { left: f64 },
    Load { until: f64, next: Box<R> },
    Victory,
    NoPower,
    Left,
}
struct Rail {
    r: Rng,
    t: f64,
    st: R,
    auto: bool,
    fast: bool,
    popup: Option<&'static str>,
    power: i32,
    won: usize,
    popups: usize,
    bad: Vec<String>,
}
impl Rail {
    fn new(seed: u64, power: i32) -> Rail {
        Rail { r: Rng::new(seed), t: 100.0, st: R::Ready, auto: false, fast: false, popup: None, power, won: 0, popups: 0, bad: vec![] }
    }
    fn begin(&mut self) -> R {
        if self.power <= 0 {
            return R::NoPower;
        }
        self.power -= 1;
        self.auto &= !self.r.chance(20); // the game sometimes forgets the setting
        R::Battle { left: 60.0 + self.r.below(900) as f64 / 10.0 }
    }
    fn shown(&self) -> Vec<&'static str> {
        if let Some(p) = self.popup {
            return vec![p];
        }
        match &self.st {
            R::Ready => vec!["challenge"],
            R::Team => vec!["start_challenge"],
            R::Victory => vec!["victory", "fight_again", "leave"],
            R::NoPower => vec!["power_empty"],
            R::Battle { .. } => [(!self.auto, "auto_off"), (!self.fast, "speed_1x")].into_iter().filter(|x| x.0).map(|x| x.1).collect(),
            _ => vec![],
        }
    }
}
impl World for Rail {
    fn shows(&self) -> Vec<(String, i32, i32)> {
        let s = self.shown();
        RAIL.iter().filter(|p| s.contains(&p.0)).map(|p| (p.0.to_string(), p.1, p.2)).collect()
    }
    fn press(&mut self, x: f64, y: f64, _s: f64) {
        let hit = on(RAIL, x, y, &self.shown());
        if let Some(p) = self.popup {
            if hit.as_deref() == Some(p) {
                self.popup = None;
            }
            return;
        }
        match (self.st.clone(), hit.as_deref()) {
            (R::Ready, Some("challenge")) => self.st = R::Team,
            (R::Team, Some("start_challenge")) | (R::Victory, Some("fight_again")) => {
                let n = self.begin();
                self.st = R::Load { until: self.t + 4.5, next: Box::new(n) };
            }
            (R::Battle { .. }, Some("speed_1x")) => self.fast = true,
            (R::Victory, Some("leave")) => self.st = R::Left,
            (s, h) => self.bad.push(format!("{h:?} while {s:?}")),
        }
    }
    fn key(&mut self, k: &str) {
        match (&self.st, k, self.popup) {
            (_, _, Some(_)) => {}
            (R::Battle { .. }, "v", None) if !self.auto => self.auto = true,
            (s, k, _) => self.bad.push(format!("key {k} while {s:?}")),
        }
    }
    fn pass(&mut self, now: f64) {
        let dt = now - self.t;
        self.t = now;
        match self.st.clone() {
            R::Load { until, next } if now >= until => {
                self.st = *next;
                if self.r.chance(10) {
                    self.popup = Some(if self.r.chance(50) { "reconnect" } else { "month_card" });
                    self.popups += 1;
                }
            }
            R::Battle { left } if self.auto && self.popup.is_none() => {
                let left = left - dt * if self.fast { 2.0 } else { 1.0 };
                self.st = if left > 0.0 {
                    R::Battle { left }
                } else {
                    self.won += 1;
                    R::Load { until: now + 3.0, next: Box::new(R::Victory) }
                };
            }
            _ => {}
        }
    }
}

#[test]
fn star_rail_repeats_battles_unattended() {
    let g = game("star_rail");
    near(&g, RAIL);
    let mut popups = 0;
    for seed in 1..=5 {
        let mut d = Fake::new(Rail::new(seed, 20));
        d.pause = 0.6;
        let world = d.world.clone();
        let ran = run(&g, "farm.yaml", d, &[("battles", 4.into())], StopSwitch::default());
        let w = world.borrow();
        assert_eq!((ran.end, w.won, &w.bad[..], &w.st), (Event::Finished { text: "Finished".into() }, 4, &[][..], &R::Left), "seed {seed}");
        popups += w.popups;
    }
    assert!(popups >= 2, "popups came up: {popups}");
    let mut d = Fake::new(Rail::new(5, 2));
    d.pause = 0.6;
    let world = d.world.clone();
    let ran = run(&g, "farm.yaml", d, &[("battles", 10.into())], StopSwitch::default());
    assert_eq!((ran.end, world.borrow().won), (Event::Finished { text: "Out of power".into() }, 2));
}

#[test]
fn the_engine_knows_no_game() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for f in std::fs::read_dir(dir).unwrap().flatten() {
        let code = std::fs::read_to_string(f.path()).unwrap();
        let code = code.split("#[cfg(test)]").next().unwrap().to_lowercase();
        for word in ["fgo", "servant", "noble", "buster", "apple", "star rail", "starrail", "tower", "enemy"] {
            let hits: Vec<&str> = code.lines().filter(|l| l.contains(word) && !l.contains("like starrail.exe")).collect();
            assert!(hits.is_empty(), "{:?} mentions {word}: {hits:?}", f.file_name());
        }
    }
}
