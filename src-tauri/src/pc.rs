//! Windows: the app itself captures the game, clicks in it and runs scripts.

use crate::{blocking, with};
use engine::library::Library;
use engine::run::{Device, End, Event, Runner, Shot, StopSwitch};
use engine::script::{Pack, PcTarget, Problem, Script};
use engine::{Found, Layout, Look, Matcher, Target, save_rgba};
use screen_win::{Capturer, ClickMethod, WindowInfo, capture_once, find_window, window_info};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The function key that stops a script whatever window is in front.
const STOP_KEY: u32 = 10;

#[derive(Default)]
pub struct State {
    running: Arc<Mutex<Option<Running>>>,
    /// Why the stop key does not work, if so.
    hotkey_problem: Mutex<Option<String>>,
}

struct Running {
    info: RunInfo,
    stop: StopSwitch,
}

#[derive(Clone, Serialize)]
pub struct RunInfo {
    /// Tells runs apart.
    id: String,
    game: String,
    file: String,
    name: String,
}

pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let state = app.state::<State>();
    let running = state.running.clone();
    let res = screen_win::watch_function_key(STOP_KEY, move || {
        if let Ok(r) = running.lock()
            && let Some(r) = &*r
        {
            r.stop.stop();
        }
    });
    if let Ok(mut p) = state.hotkey_problem.lock() {
        *p = res.err();
    }
    Ok(())
}

pub fn base_folder(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().document_dir().map(|d| d.join("AgentZero")).map_err(|e| format!("Can't find the Documents folder: {e}"))
}

pub fn show_folder(_app: &AppHandle, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
    std::process::Command::new("explorer").arg(dir).spawn().map(|_| ()).map_err(|e| format!("Can't open the folder: {e}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PcStatus {
    elevated: bool,
    stop_key: String,
    stop_key_problem: Option<String>,
}

#[tauri::command]
pub fn pc_status(state: tauri::State<'_, State>) -> PcStatus {
    PcStatus {
        elevated: screen_win::is_elevated(),
        stop_key: format!("F{STOP_KEY}"),
        stop_key_problem: state.hotkey_problem.lock().ok().and_then(|p| p.clone()),
    }
}

#[tauri::command]
pub async fn list_windows() -> Result<Vec<WindowInfo>, String> {
    blocking(|| Ok(screen_win::list_windows())).await
}

#[tauri::command]
pub async fn restart_as_admin(app: AppHandle) -> Result<(), String> {
    blocking(screen_win::restart_as_admin).await?;
    app.exit(0);
    Ok(())
}

// ------------------------------------------------------------------------ screenshots

#[derive(Serialize)]
pub struct ShotResult {
    name: String,
    width: u32,
    height: u32,
}

/// The game's window, found by its program.
fn game_window(target: &PcTarget) -> Result<WindowInfo, String> {
    let w = find_window(&target.exe, target.title.as_deref()).ok_or_else(|| format!("{} is not running. Start the game first.", target.exe))?;
    if w.minimized { Err(format!("{} is minimised. Open its window first.", target.exe)) } else { Ok(w) }
}

fn pc_target(pack: &Pack) -> Result<PcTarget, String> {
    pack.pc.clone().ok_or_else(|| "This game has no PC window yet. On the Games page, press Edit on this game and choose one.".to_string())
}

/// Saves a screenshot of a game's window, or of `window` when given.
#[tauri::command]
pub async fn take_shot(app: AppHandle, game: String, window: Option<i64>, stamp: String) -> Result<ShotResult, String> {
    with(app, move |l| {
        let id = match window {
            Some(id) => id,
            None => game_window(&pc_target(&Pack::load(&l.dir(&game)?))?)?.id,
        };
        let shot = to_shot(capture_once(id)?);
        let name = format!("{stamp}.png");
        let rgba = shot.frame().ok_or("The picture is incomplete.")?.to_rgba();
        save_rgba(&l.shot_path(&game, &name)?, &rgba, shot.width, shot.height).map_err(|e| e.to_string())?;
        Ok(ShotResult { name, width: shot.width, height: shot.height })
    })
    .await
}

fn to_shot(s: screen_win::Shot) -> Shot {
    Shot { width: s.width, height: s.height, stride: s.width as usize * 4, layout: Layout::Bgra, data: s.bgra }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FindNow {
    /// Places that look like the image, best first.
    places: Vec<Found>,
    min_score: f32,
    min_colour: f32,
    /// Milliseconds for the search.
    ms: f64,
    shot: ShotResult,
}

/// Looks for an image in the game right now.
#[tauri::command]
pub async fn find_now(app: AppHandle, game: String, image: String) -> Result<FindNow, String> {
    with(app, move |l| {
        let pack = Pack::load(&l.dir(&game)?);
        let info = pack.images.get(image.as_str()).ok_or("There is no such image.")?;
        let target = Target::load(&info.file).map_err(|e| e.to_string())?;
        let shot = to_shot(capture_once(game_window(&pc_target(&pack)?)?.id)?);
        let frame = shot.frame().ok_or("The picture is incomplete.")?;
        let t = Instant::now();
        let (gray, size) = frame.to_work();
        let places = Look::new(frame, &gray, size).find(&target, &mut Matcher::new(), info.area.map(|a| a.rect(&size)), 0.6, 5);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        // One file is enough; it is only there to be shown.
        let name = engine::library::FIND_SHOT.to_string();
        save_rgba(&l.shot_path(&game, &name)?, &frame.to_rgba(), shot.width, shot.height).map_err(|e| e.to_string())?;
        Ok(FindNow { places, min_score: info.min_score, min_colour: info.min_colour, ms, shot: ShotResult { name, width: shot.width, height: shot.height } })
    })
    .await
}

// ------------------------------------------------------------------------ running scripts

/// Plays on a window.
struct PcDevice {
    window: i64,
    method: ClickMethod,
    capturer: Option<Capturer>,
    stop: StopSwitch,
    start: Instant,
}

impl PcDevice {
    fn try_grab(&mut self) -> Result<Shot, String> {
        if self.capturer.is_none() {
            self.capturer = Some(Capturer::open(self.window)?);
        }
        let res = self.capturer.as_mut().expect("just opened").grab(Duration::from_secs(2));
        if res.is_err() {
            self.capturer = None; // start over next time
        }
        res.map(to_shot)
    }
}

impl Device for PcDevice {
    /// Waits while the window is minimised, so a slip does not end a long run.
    fn grab(&mut self) -> Result<Shot, String> {
        let start = Instant::now();
        loop {
            match self.try_grab() {
                Ok(s) => return Ok(s),
                Err(e) if self.stop.is_stopped() || start.elapsed() > Duration::from_secs(120) || window_info(self.window).is_err() => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(300)),
            }
        }
    }
    fn tap(&mut self, x: f64, y: f64, seconds: f64) -> Result<(), String> {
        screen_win::click(self.window, x.round() as i32, y.round() as i32, Duration::from_secs_f64(seconds), self.method)
    }
    fn swipe(&mut self, a: (f64, f64), b: (f64, f64), seconds: f64) -> Result<(), String> {
        let p = |p: (f64, f64)| (p.0.round() as i32, p.1.round() as i32);
        screen_win::drag(self.window, p(a), p(b), Duration::from_secs_f64(seconds), self.method)
    }
    fn key(&mut self, key: &str, seconds: f64) -> Result<(), String> {
        screen_win::press_key(self.window, key, Duration::from_secs_f64(seconds), self.method)
    }
    fn sleep(&mut self, seconds: f64) {
        std::thread::sleep(Duration::from_secs_f64(seconds.max(0.0)));
    }
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn pause(&self) -> f64 {
        0.2
    }
}

#[derive(Clone, Serialize)]
struct RunEvent<'a> {
    run: &'a str,
    /// Seconds since the start.
    at: f64,
    event: &'a Event,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Started {
    Ok { run: RunInfo },
    Problems { problems: Vec<Problem> },
}

/// Starts a script. `text` replaces the saved text, to try out a step.
#[tauri::command]
pub async fn run_script(
    app: AppHandle,
    state: tauri::State<'_, State>,
    game: String,
    file: String,
    text: Option<String>,
    answers: BTreeMap<String, serde_json::Value>,
    stamp: String,
) -> Result<Started, String> {
    let running = state.running.clone();
    blocking(move || {
        let library = Library::new(&base_folder(&app)?);
        let dir = library.dir(&game)?;
        let text = match text {
            Some(t) => t,
            None => library.read(&game, &file)?.text,
        };
        let (pack, script, problems) = Script::parse(&dir, &file, &text);
        let Some(script) = script else {
            return Ok(Started::Problems { problems });
        };
        let target = pc_target(&pack)?;
        let window = game_window(&target)?;
        if window.elevated == Some(true) && !screen_win::is_elevated() {
            return Err("ADMIN: The game runs as administrator, so Agent Zero must too.".into());
        }
        let info = RunInfo { id: format!("{stamp}-{game}"), game: game.clone(), file: file.clone(), name: script.name.clone() };
        let stop = StopSwitch::default();
        {
            let mut r = running.lock().map_err(|_| "The app needs a restart.")?;
            if r.is_some() {
                return Err("A script is already running.".into());
            }
            *r = Some(Running { info: info.clone(), stop: stop.clone() });
        }
        let log = library.log_path(&game, &stamp, &file, ".log")?;
        let picture = library.log_path(&game, &stamp, &file, ".png")?;
        let method = if target.click == "background" { ClickMethod::Background } else { ClickMethod::Normal };
        // The script and its pack hold values that must stay on one thread, so load them again there.
        drop((pack, script));
        let (run, back) = (info.clone(), running.clone());
        std::thread::spawn(move || {
            let job = Job { app, dir, file, text, answers, run: run.id, window: window.id, method, stop, log, picture };
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.work()));
            if let Ok(mut r) = back.lock() {
                *r = None;
            }
            if let Err(event) = res.unwrap_or_else(|_| Err(Event::Failed { file: String::new(), line: 1, text: "Something broke inside Agent Zero.".into() })) {
                job.tell(0.0, &event);
            }
        });
        Ok(Started::Ok { run: info })
    })
    .await
}

struct Job {
    app: AppHandle,
    dir: PathBuf,
    file: String,
    text: String,
    answers: BTreeMap<String, serde_json::Value>,
    run: String,
    window: i64,
    method: ClickMethod,
    stop: StopSwitch,
    log: PathBuf,
    picture: PathBuf,
}

impl Job {
    fn tell(&self, at: f64, event: &Event) {
        let _ = self.app.emit("run", RunEvent { run: &self.run, at, event });
    }

    fn work(&self) -> Result<(), Event> {
        let fail = |text: String| Event::Failed { file: self.file.clone(), line: 1, text };
        let (pack, script, _) = Script::parse(&self.dir, &self.file, &self.text);
        let script = script.ok_or_else(|| fail("The script changed and has mistakes now.".into()))?;
        let mut log = self.log.parent().and_then(|d| {
            std::fs::create_dir_all(d).ok()?;
            std::fs::File::create(&self.log).ok()
        });
        let start = Instant::now();
        let (app, run) = (self.app.clone(), self.run.clone());
        let tell = move |event: Event| {
            let at = start.elapsed().as_secs_f64();
            if let Some(f) = &mut log {
                let _ = writeln!(f, "{at:8.1}  {}", line(&event));
            }
            let _ = app.emit("run", RunEvent { run: &run, at, event: &event });
        };
        let device = PcDevice { window: self.window, method: self.method, capturer: None, stop: self.stop.clone(), start };
        let End { picture, .. } = Runner::new(pack, Box::new(device), self.stop.clone(), Box::new(tell)).run(&script, &self.answers);
        if let Some(p) = picture
            && let Some(f) = p.frame()
        {
            let _ = save_rgba(&self.picture, &f.to_rgba(), p.width, p.height);
        }
        Ok(())
    }
}

/// One line of the log file.
fn line(e: &Event) -> String {
    match e {
        Event::Step { file, line, text } => format!("{file}:{line}  {text}"),
        Event::Finished { text } => format!("END  {text}"),
        Event::Stopped => "END  Stopped.".into(),
        Event::Failed { file, line, text } => format!("FAILED  {file}:{line}  {text}"),
    }
}

#[tauri::command]
pub fn run_status(state: tauri::State<'_, State>) -> Option<RunInfo> {
    state.running.lock().ok()?.as_ref().map(|r| r.info.clone())
}

#[tauri::command]
pub fn stop_run(state: tauri::State<'_, State>) {
    if let Ok(r) = state.running.lock()
        && let Some(r) = &*r
    {
        r.stop.stop();
    }
}
