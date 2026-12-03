//! A pretend game screen: pictures are really drawn and really searched for.
#![allow(dead_code)]

use super::{H, TempGame, W, texture};
use engine::Layout;
use engine::run::{Device, End, Event, Runner, Shot, StopSwitch};
use engine::script::Script;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// The rules of a pretend game. Positions are on a 1280 x 720 screen.
pub trait World {
    /// Pictures on screen now: name and top left corner.
    fn shows(&self) -> Vec<(String, i32, i32)>;
    fn press(&mut self, x: f64, y: f64, seconds: f64);
    fn swipe(&mut self, _from: (f64, f64), _to: (f64, f64)) {}
    fn key(&mut self, _key: &str) {}
    /// Time goes on.
    fn pass(&mut self, _now: f64) {}
}

pub struct Fake<T> {
    pub world: Rc<RefCell<T>>,
    pub now: Rc<RefCell<f64>>,
    /// Real pixels; pictures are drawn bigger or smaller to fit.
    pub width: usize,
    pub height: usize,
    pub textures: Rc<RefCell<HashMap<String, Vec<u8>>>>,
    /// Seconds between looks, like a phone or a PC.
    pub pause: f64,
    pub grabs: Rc<RefCell<usize>>,
    ground: Vec<u8>,
}

impl<T: World> Fake<T> {
    pub fn new(world: T) -> Fake<T> {
        Fake { world: Rc::new(RefCell::new(world)), now: Rc::new(RefCell::new(100.0)), width: 1280, height: 720, textures: Default::default(), pause: 0.25, grabs: Default::default(), ground: vec![] }
    }
    fn scale(&self) -> f64 {
        self.height as f64 / 720.0
    }
}

impl<T: World> Device for Fake<T> {
    fn grab(&mut self) -> Result<Shot, String> {
        *self.grabs.borrow_mut() += 1;
        let stride = self.width * 4 + 32;
        if self.ground.len() != stride * self.height {
            self.ground = vec![0u8; stride * self.height];
            for (y, row) in self.ground.chunks_exact_mut(stride).enumerate() {
                for (x, p) in row[..self.width * 4].chunks_exact_mut(4).enumerate() {
                    p.copy_from_slice(&[(x * 50 / self.width + 20) as u8, (y * 60 / self.height + 30) as u8, 40, 255]);
                }
            }
        }
        let mut data = self.ground.clone();
        let k = self.scale();
        for (name, left, top) in self.world.borrow().shows() {
            let mut cache = self.textures.borrow_mut();
            let tex = cache.entry(name.clone()).or_insert_with(|| texture(&name));
            let (w, h) = ((W as f64 * k).round() as usize, (H as f64 * k).round() as usize);
            let (x0, y0) = ((left as f64 * k).round() as usize, (top as f64 * k).round() as usize);
            for y in 0..h.min(self.height - y0) {
                for x in 0..w.min(self.width - x0) {
                    let (u, v) = (((x as f64 + 0.5) / k) as usize, ((y as f64 + 0.5) / k) as usize);
                    let s = &tex[(v.min(H - 1) * W + u.min(W - 1)) * 4..][..3];
                    let d = (y0 + y) * stride + (x0 + x) * 4;
                    data[d..d + 3].copy_from_slice(&[s[2], s[1], s[0]]);
                }
            }
        }
        Ok(Shot { width: self.width as u32, height: self.height as u32, stride, layout: Layout::Bgra, data })
    }
    fn tap(&mut self, x: f64, y: f64, seconds: f64) -> Result<(), String> {
        let k = self.scale();
        self.world.borrow_mut().press(x / k, y / k, seconds);
        self.sleep(seconds);
        Ok(())
    }
    fn swipe(&mut self, a: (f64, f64), b: (f64, f64), seconds: f64) -> Result<(), String> {
        let k = self.scale();
        self.world.borrow_mut().swipe((a.0 / k, a.1 / k), (b.0 / k, b.1 / k));
        self.sleep(seconds);
        Ok(())
    }
    fn key(&mut self, key: &str, seconds: f64) -> Result<(), String> {
        self.world.borrow_mut().key(key);
        self.sleep(seconds);
        Ok(())
    }
    fn sleep(&mut self, seconds: f64) {
        *self.now.borrow_mut() += seconds;
        let now = *self.now.borrow();
        self.world.borrow_mut().pass(now);
    }
    fn now(&self) -> f64 {
        *self.now.borrow()
    }
    fn pause(&self) -> f64 {
        self.pause
    }
}

/// Appends image settings that look only where the pretend game draws the pictures.
pub fn near(g: &TempGame, places: &[(&str, i32, i32)]) {
    let p = g.0.join("game.yaml");
    let mut t = std::fs::read_to_string(&p).unwrap() + "\nimages:\n";
    for (name, x, y) in places {
        t += &format!("  {name}: {{ in: [{}, {}, {}, {}] }}\n", x - 16, y - 16, W + 32, H + 32);
    }
    std::fs::write(p, t).unwrap();
}

pub struct Ran {
    pub end: Event,
    pub events: Vec<Event>,
    pub picture: bool,
}

pub fn run<T: World + 'static>(g: &TempGame, file: &str, device: Fake<T>, answers: &[(&str, serde_json::Value)], stop: StopSwitch) -> Ran {
    let (pack, script) = match Script::load(&g.0, file) {
        Ok(x) => x,
        Err(p) => panic!("{file} does not load: {p:#?}"),
    };
    let events: Rc<RefCell<Vec<Event>>> = Default::default();
    let sink = events.clone();
    let runner = Runner::new(pack, Box::new(device), stop, Box::new(move |e| sink.borrow_mut().push(e)));
    let answers: BTreeMap<String, serde_json::Value> = answers.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    let End { event, picture } = runner.run(&script, &answers);
    let events = events.take();
    assert_eq!(events.last(), Some(&event), "the end is also the last event");
    Ran { end: event, events, picture: picture.is_some() }
}
