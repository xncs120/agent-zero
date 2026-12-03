//! What the Android service calls. Screenshots arrive as direct byte buffers holding RGBA pixels.

use engine::{Frame, Layout, save_rgba};
use jni::JNIEnv;
use jni::objects::{JByteBuffer, JClass, JString};
use jni::sys::{jint, jstring};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

/// # Safety
/// The buffer must stay alive and unchanged while the frame is used, which holds during a JNI call.
unsafe fn frame<'a>(env: &JNIEnv, buf: &'a JByteBuffer, width: jint, height: jint, stride: jint) -> Result<Frame<'a>, String> {
    let ptr = env.get_direct_buffer_address(buf).map_err(|e| format!("The screenshot buffer can't be read: {e}"))?;
    let len = env.get_direct_buffer_capacity(buf).map_err(|e| format!("The screenshot buffer can't be read: {e}"))?;
    let size = |v: jint| u32::try_from(v).map_err(|_| "The screenshot has a wrong size.".to_string());
    let data = unsafe { std::slice::from_raw_parts(ptr, len) };
    Frame::new(data, size(width)?, size(height)?, size(stride)? as usize, Layout::Rgba).ok_or("The screenshot is incomplete.".into())
}

fn path(env: &mut JNIEnv, s: &JString) -> Result<PathBuf, String> {
    env.get_string(s).map(|s| PathBuf::from(String::from(s))).map_err(|e| format!("The file name can't be read: {e}"))
}

/// Never lets a panic cross into Java, which would kill the service.
fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("Something broke inside Agent Zero.".into()))
}

/// Returns null on success, otherwise what went wrong.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_agentzero_runner_Native_savePng<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    pixels: JByteBuffer<'l>,
    width: jint,
    height: jint,
    stride: jint,
    file: JString<'l>,
) -> jstring {
    let res = guarded(|| {
        let file = path(&mut env, &file)?;
        let f = unsafe { frame(&env, &pixels, width, height, stride) }?;
        save_rgba(&file, &f.to_rgba(), f.width, f.height).map_err(|e| e.to_string())
    });
    match res {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => env.new_string(e).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut()),
    }
}

// ------------------------------------------------------------------------ running scripts

use engine::library::Library;
use engine::run::{Device, End, Event, Runner, Shot, StopSwitch};
use engine::script::Script;
use jni::JavaVM;
use jni::objects::{GlobalRef, JObject, JValue};
use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Mutex;
use std::time::Instant;

/// The run going on, so `stop` can reach it.
static RUNNING: Mutex<Option<StopSwitch>> = Mutex::new(None);

fn vm_of(env: &JNIEnv) -> Result<JavaVM, String> {
    env.get_java_vm().map_err(|e| e.to_string())
}

/// What a Java exception said, after clearing it.
fn java_problem(env: &mut JNIEnv, e: jni::errors::Error) -> String {
    if !matches!(e, jni::errors::Error::JavaException) {
        return e.to_string();
    }
    let Ok(ex) = env.exception_occurred() else { return "Android reported a problem.".into() };
    let _ = env.exception_clear();
    let text = env
        .call_method(&ex, "getMessage", "()Ljava/lang/String;", &[])
        .and_then(|m| m.l())
        .ok()
        .filter(|m| !m.is_null())
        .and_then(|m| env.get_string(&JString::from(m)).ok().map(String::from));
    text.unwrap_or_else(|| "Android reported a problem.".into())
}

/// Plays through the service: a Kotlin object with grab, tap, swipe and key.
struct PhoneDevice {
    vm: JavaVM,
    bridge: GlobalRef,
    start: Instant,
}

impl PhoneDevice {
    /// Works inside its own local frame. The whole run is one long native call, so without this every
    /// object handed over from Java, screenshots included, would stay in memory until the run ends.
    fn with_env<T>(&self, work: impl FnOnce(&mut JNIEnv) -> Result<T, String>) -> Result<T, String> {
        let mut env = self.vm.attach_current_thread().map_err(|e| e.to_string())?;
        env.with_local_frame(16, |env| -> Result<Result<T, String>, jni::errors::Error> { Ok(work(env)) }).unwrap_or_else(|e| Err(e.to_string()))
    }

    fn call(&self, name: &str, sig: &str, args: &[JValue]) -> Result<(), String> {
        self.with_env(|env| match env.call_method(&self.bridge, name, sig, args) {
            Ok(_) => Ok(()),
            Err(e) => Err(java_problem(env, e)),
        })
    }

    fn try_grab(&self) -> Result<Shot, String> {
        self.with_env(|env| {
            let shot = match env.call_method(&self.bridge, "grab", "()Ldev/agentzero/runner/Shot;", &[]).and_then(|v| v.l()) {
                Ok(s) => s,
                Err(e) => return Err(java_problem(env, e)),
            };
            let int = |env: &mut JNIEnv, n: &str| env.get_field(&shot, n, "I").and_then(|v| v.i()).map_err(|e| e.to_string());
            let (w, h, stride) = (int(env, "width")?, int(env, "height")?, int(env, "stride")?);
            let buf = env.get_field(&shot, "pixels", "Ljava/nio/ByteBuffer;").and_then(|v| v.l()).map_err(|e| e.to_string())?;
            let buf = JByteBuffer::from(buf);
            let f = unsafe { frame(env, &buf, w, h, stride) }?;
            // The buffer is used again for the next screenshot, so keep a copy.
            let need = (stride as usize * h as usize).min(f.data.len());
            Ok(Shot { width: w as u32, height: h as u32, stride: stride as usize, layout: Layout::Rgba, data: f.data[..need].to_vec() })
        })
    }
}

impl Device for PhoneDevice {
    fn grab(&mut self) -> Result<Shot, String> {
        self.try_grab()
    }
    fn tap(&mut self, x: f64, y: f64, seconds: f64) -> Result<(), String> {
        self.call("tap", "(FFJ)V", &[JValue::Float(x as f32), JValue::Float(y as f32), JValue::Long(ms(seconds))])
    }
    fn swipe(&mut self, a: (f64, f64), b: (f64, f64), seconds: f64) -> Result<(), String> {
        let f = |v: f64| JValue::Float(v as f32);
        self.call("swipe", "(FFFFJ)V", &[f(a.0), f(a.1), f(b.0), f(b.1), JValue::Long(ms(seconds))])
    }
    fn key(&mut self, key: &str, _seconds: f64) -> Result<(), String> {
        self.with_env(|env| {
            let k = env.new_string(key).map_err(|e| e.to_string())?;
            match env.call_method(&self.bridge, "key", "(Ljava/lang/String;)V", &[JValue::Object(&k)]) {
                Ok(_) => Ok(()),
                Err(e) => Err(java_problem(env, e)),
            }
        })
    }
    fn sleep(&mut self, seconds: f64) {
        std::thread::sleep(std::time::Duration::from_secs_f64(seconds.max(0.0)));
    }
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn pause(&self) -> f64 {
        // Android allows a screenshot every 333 ms anyway.
        0.35
    }
}

fn ms(seconds: f64) -> i64 {
    (seconds * 1000.0).round().max(1.0) as i64
}

#[derive(serde::Serialize)]
struct RunMessage<'a> {
    run: &'a str,
    at: f64,
    event: &'a Event,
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

struct RunArgs {
    dir: PathBuf,
    file: String,
    text: String,
    answers: String,
    run: String,
    log: PathBuf,
    picture: PathBuf,
}

/// Runs the script to its end on this thread. Every event goes to `bridge.event(json)`.
fn run_script(env: &mut JNIEnv, bridge: &JObject, a: RunArgs) -> Result<(), String> {
    let vm = vm_of(env)?;
    let bridge = env.new_global_ref(bridge).map_err(|e| e.to_string())?;
    let answers: BTreeMap<String, serde_json::Value> = if a.answers.trim().is_empty() { BTreeMap::new() } else { serde_json::from_str(&a.answers).map_err(|e| e.to_string())? };
    let (pack, script, problems) = Script::parse(&a.dir, &a.file, &a.text);
    let start = Instant::now();
    let (tvm, tbridge, run) = (vm_of(env)?, bridge.clone(), a.run.clone());
    let mut log = a.log.parent().and_then(|d| {
        std::fs::create_dir_all(d).ok()?;
        std::fs::File::create(&a.log).ok()
    });
    let mut tell = move |event: Event| {
        let at = start.elapsed().as_secs_f64();
        if let Some(f) = &mut log {
            let _ = writeln!(f, "{at:8.1}  {}", line(&event));
        }
        let Ok(json) = serde_json::to_string(&RunMessage { run: &run, at, event: &event }) else { return };
        if let Ok(mut env) = tvm.attach_current_thread() {
            // In its own frame, like the device's calls, so the texts don't pile up.
            let _ = env.with_local_frame(4, |env| -> Result<(), jni::errors::Error> {
                let s = env.new_string(&json)?;
                if env.call_method(&tbridge, "event", "(Ljava/lang/String;)V", &[JValue::Object(&s)]).is_err() {
                    let _ = env.exception_clear();
                }
                Ok(())
            });
        }
    };
    let Some(script) = script else {
        let first = problems.into_iter().find(|p| !p.warning);
        let (file, line, text) = first.map(|p| (p.file, p.line, p.message)).unwrap_or((a.file.clone(), 1, "The script has mistakes.".into()));
        tell(Event::Failed { file, line, text: format!("The script has mistakes, so it did not start: {text}") });
        return Ok(());
    };
    let stop = StopSwitch::default();
    *RUNNING.lock().map_err(|_| "Restart the service.")? = Some(stop.clone());
    let device = PhoneDevice { vm, bridge, start };
    let End { picture, .. } = Runner::new(pack, Box::new(device), stop, Box::new(tell)).run(&script, &answers);
    if let Ok(mut r) = RUNNING.lock() {
        *r = None;
    }
    if let Some(p) = picture
        && let Some(f) = p.frame()
    {
        let _ = save_rgba(&a.picture, &f.to_rgba(), p.width, p.height);
    }
    Ok(())
}

fn text(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s).map(String::from).map_err(|e| format!("A value can't be read: {e}"))
}

/// Runs a script until it ends. Returns null, or why it could not start.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_dev_agentzero_runner_Native_run<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    bridge: JObject<'l>,
    dir: JString<'l>,
    file: JString<'l>,
    script: JString<'l>,
    answers: JString<'l>,
    run: JString<'l>,
    log: JString<'l>,
    picture: JString<'l>,
) -> jstring {
    let res = guarded(|| {
        let a = RunArgs {
            dir: path(&mut env, &dir)?,
            file: text(&mut env, &file)?,
            text: text(&mut env, &script)?,
            answers: text(&mut env, &answers)?,
            run: text(&mut env, &run)?,
            log: path(&mut env, &log)?,
            picture: path(&mut env, &picture)?,
        };
        run_script(&mut env, &bridge, a)
    });
    if let Ok(mut r) = RUNNING.lock() {
        *r = None;
    }
    match res {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => env.new_string(e).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut()),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_agentzero_runner_Native_stop<'l>(_env: JNIEnv<'l>, _class: JClass<'l>) {
    if let Ok(r) = RUNNING.lock()
        && let Some(s) = &*r
    {
        s.stop();
    }
}

#[derive(serde::Serialize)]
struct Choice {
    game: String,
    #[serde(rename = "gameName")]
    game_name: String,
    file: String,
    name: String,
    problems: usize,
}

/// Scripts of the games set up for `app`, as JSON.
fn scripts_for(base: &std::path::Path, app: &str) -> String {
    let l = Library::new(base);
    let mut out = vec![];
    for g in l.games().into_iter().filter(|g| g.phone.as_ref().is_some_and(|p| p.app == app)) {
        for s in l.scripts(&g.id).unwrap_or_default() {
            out.push(Choice { game: g.id.clone(), game_name: g.name.clone(), file: s.file, name: s.name, problems: s.problems + g.problems });
        }
    }
    serde_json::to_string(&out).unwrap_or_else(|_| "[]".into())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_agentzero_runner_Native_scriptsFor<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, base: JString<'l>, app: JString<'l>) -> jstring {
    let res = guarded(|| Ok(scripts_for(&path(&mut env, &base)?, &text(&mut env, &app)?))).unwrap_or_else(|_| "[]".into());
    env.new_string(res).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[derive(serde::Serialize)]
struct GameChoice {
    game: String,
    name: String,
    dir: PathBuf,
}

/// The games set up for `app`, with their folders, as JSON.
fn games_for(base: &std::path::Path, app: &str) -> String {
    let l = Library::new(base);
    let out: Vec<GameChoice> = l
        .games()
        .into_iter()
        .filter(|g| g.phone.as_ref().is_some_and(|p| p.app == app))
        .filter_map(|g| Some(GameChoice { dir: l.dir(&g.id).ok()?, game: g.id, name: g.name }))
        .collect();
    serde_json::to_string(&out).unwrap_or_else(|_| "[]".into())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_agentzero_runner_Native_gamesFor<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, base: JString<'l>, app: JString<'l>) -> jstring {
    let res = guarded(|| Ok(games_for(&path(&mut env, &base)?, &text(&mut env, &app)?))).unwrap_or_else(|_| "[]".into());
    env.new_string(res).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// The game's folder and the script's text, for a run started from the floating button.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_agentzero_runner_Native_scriptText<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, base: JString<'l>, game: JString<'l>, file: JString<'l>) -> jstring {
    let res = guarded(|| {
        let l = Library::new(&path(&mut env, &base)?);
        let (g, f) = (text(&mut env, &game)?, text(&mut env, &file)?);
        let dir = l.dir(&g).map_err(|e| e.to_string())?;
        let t = l.read(&g, &f).map_err(|e| e.to_string())?.text;
        Ok(serde_json::json!({ "dir": dir, "text": t }).to_string())
    });
    let out = res.unwrap_or_else(|e| serde_json::json!({ "error": e }).to_string());
    env.new_string(out).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// Where the log and picture of a run go.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_agentzero_runner_Native_logPath<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, base: JString<'l>, game: JString<'l>, stamp: JString<'l>, file: JString<'l>, ext: JString<'l>) -> jstring {
    let res = guarded(|| {
        let l = Library::new(&path(&mut env, &base)?);
        let p = l.log_path(&text(&mut env, &game)?, &text(&mut env, &stamp)?, &text(&mut env, &file)?, &text(&mut env, &ext)?).map_err(|e| e.to_string())?;
        Ok(p.to_string_lossy().into_owned())
    })
    .unwrap_or_default();
    env.new_string(res).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}
