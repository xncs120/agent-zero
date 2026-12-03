//! Connects the app to its Android service and settings.
#![cfg(target_os = "android")]

use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Manager, Runtime};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneStatus {
    /// The Agent Zero folder.
    pub folder: String,
    /// "All files access" is allowed, so that folder is the shared one.
    pub files_allowed: bool,
    /// The service is switched on in Android's accessibility settings.
    pub service_on: bool,
    pub android: String,
    pub device: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AppEntry {
    pub name: String,
    /// Its package, like com.example.game.
    pub app: String,
}

/// A run, as the service tells it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RunInfo {
    pub id: String,
    pub game: String,
    pub file: String,
    pub name: String,
}

/// What the service needs to start a script.
#[derive(Serialize)]
pub struct StartRun {
    pub game: String,
    pub file: String,
    pub name: String,
    pub text: Option<String>,
    /// JSON object.
    pub answers: String,
    pub run: String,
    /// The game's package.
    pub app: String,
}

#[derive(Deserialize)]
struct Status {
    run: Option<RunInfo>,
}

pub struct Agent<R: Runtime>(PluginHandle<R>);

#[derive(Serialize)]
struct Page {
    page: String,
}
#[derive(Serialize)]
struct Folder {
    path: String,
}
#[derive(Deserialize)]
struct Apps {
    apps: Vec<AppEntry>,
}

impl<R: Runtime> Agent<R> {
    fn run<T: serde::de::DeserializeOwned>(&self, command: &str, args: impl Serialize) -> Result<T, String> {
        self.0.run_mobile_plugin(command, args).map_err(|e| e.to_string())
    }

    pub fn status(&self) -> Result<PhoneStatus, String> {
        self.run("status", ())
    }

    pub fn open_settings(&self, page: String) -> Result<(), String> {
        self.run("openSettings", Page { page })
    }

    pub fn open_folder(&self, path: String) -> Result<(), String> {
        self.run("openFolder", Folder { path })
    }

    /// Apps that can be opened from the home screen, by name.
    pub fn list_apps(&self) -> Result<Vec<AppEntry>, String> {
        self.run::<Apps>("listApps", ()).map(|a| a.apps)
    }

    pub fn show_button(&self) -> Result<(), String> {
        self.run("showButton", ())
    }

    /// Hands a script to the service, which opens the game and runs it.
    pub fn start_run(&self, start: StartRun) -> Result<(), String> {
        self.run("startRun", start)
    }

    pub fn stop_run(&self) -> Result<(), String> {
        self.run("stopRun", ())
    }

    pub fn run_status(&self) -> Result<Option<RunInfo>, String> {
        self.run::<Status>("runStatus", ()).map(|s| s.run)
    }
}

pub trait AgentExt<R: Runtime> {
    fn agent(&self) -> &Agent<R>;
}

impl<R: Runtime, T: Manager<R>> AgentExt<R> for T {
    fn agent(&self) -> &Agent<R> {
        self.state::<Agent<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("agent")
        .setup(|app, api| {
            let handle = api.register_android_plugin("dev.agentzero.runner", "AgentPlugin")?;
            app.manage(Agent(handle));
            Ok(())
        })
        .build()
}
