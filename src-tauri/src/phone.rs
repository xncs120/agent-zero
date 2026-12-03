//! Android: a separate service takes the screenshots and taps. The app sets it up and edits files.

use crate::blocking;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use engine::library::Library;
use engine::script::{Problem, Script};
use serde::Serialize;
use std::collections::BTreeMap;
use tauri_plugin_agent::{AgentExt, AppEntry, PhoneStatus, RunInfo, StartRun};

pub fn base_folder(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(PathBuf::from(app.agent().status()?.folder))
}

pub fn show_folder(app: &AppHandle, dir: &Path) -> Result<(), String> {
    app.agent().open_folder(dir.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn phone_status(app: AppHandle) -> Result<PhoneStatus, String> {
    blocking(move || app.agent().status()).await
}

/// `page` is "files", "service" or "app".
#[tauri::command]
pub async fn open_settings(app: AppHandle, page: String) -> Result<(), String> {
    blocking(move || app.agent().open_settings(page)).await
}

#[tauri::command]
pub async fn show_button(app: AppHandle) -> Result<(), String> {
    blocking(move || app.agent().show_button()).await
}

/// Apps that can be opened from the home screen.
#[tauri::command]
pub async fn list_apps(app: AppHandle) -> Result<Vec<AppEntry>, String> {
    blocking(move || app.agent().list_apps()).await
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Started {
    Ok { run: RunInfo },
    Problems { problems: Vec<Problem> },
}

/// Checks the script here, then the service opens the game and runs it there.
#[tauri::command]
pub async fn run_script(
    app: AppHandle,
    game: String,
    file: String,
    text: Option<String>,
    answers: BTreeMap<String, serde_json::Value>,
    stamp: String,
) -> Result<Started, String> {
    blocking(move || {
        let library = Library::new(&base_folder(&app)?);
        let dir = library.dir(&game)?;
        let saved = library.read(&game, &file)?.text;
        let (pack, script, problems) = Script::parse(&dir, &file, text.as_deref().unwrap_or(&saved));
        let Some(script) = script else {
            return Ok(Started::Problems { problems });
        };
        let phone = pack.phone.clone().ok_or("This game has no phone app yet. On the Games page, press Edit on this game and choose its app.")?;
        let run = RunInfo { id: format!("{stamp}-{game}"), game: game.clone(), file: file.clone(), name: script.name.clone() };
        let answers = serde_json::to_string(&answers).map_err(|e| e.to_string())?;
        app.agent().start_run(StartRun { game, file, name: run.name.clone(), text, answers, run: run.id.clone(), app: phone.app })?;
        Ok(Started::Ok { run })
    })
    .await
}

#[tauri::command]
pub async fn run_status(app: AppHandle) -> Result<Option<RunInfo>, String> {
    blocking(move || app.agent().run_status()).await
}

#[tauri::command]
pub async fn stop_run(app: AppHandle) -> Result<(), String> {
    blocking(move || app.agent().stop_run()).await
}
