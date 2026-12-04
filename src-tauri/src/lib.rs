use engine::library::{FileText, GameInfo, ImageEntry, Renamed, ScriptInfo, ShotInfo, Vocabulary};
use engine::script::Problem;
use engine::{Library, Rect};
use serde::Serialize;
use std::path::PathBuf;
use tauri::AppHandle;
use tauri::ipc::Response;

#[cfg(windows)]
mod pc;
#[cfg(target_os = "android")]
mod phone;

#[cfg(windows)]
use pc as platform;
#[cfg(target_os = "android")]
use phone as platform;

#[cfg(not(any(windows, target_os = "android")))]
compile_error!("Agent Zero runs on Windows and Android.");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    platform: &'static str,
    version: String,
    folder: PathBuf,
}

/// Runs slow work away from the threads that keep the app responsive.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// Does something with the games folder.
async fn with<T: Send + 'static>(app: AppHandle, work: impl FnOnce(Library) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    blocking(move || work(Library::new(&platform::base_folder(&app)?))).await
}

#[tauri::command]
async fn app_info(app: AppHandle) -> Result<AppInfo, String> {
    let version = app.package_info().version.to_string();
    let folder = blocking(move || platform::base_folder(&app)).await?;
    Ok(AppInfo { platform: if cfg!(windows) { "windows" } else { "android" }, version, folder })
}

/// Opens the Agent Zero folder, or the folder of one game.
#[tauri::command]
async fn open_folder(app: AppHandle, game: Option<String>) -> Result<(), String> {
    blocking(move || {
        let library = Library::new(&platform::base_folder(&app)?);
        let dir = match game {
            Some(id) => library.dir(&id)?,
            None => library.base().to_path_buf(),
        };
        platform::show_folder(&app, &dir)
    })
    .await
}

// ---- games
#[tauri::command]
async fn list_games(app: AppHandle) -> Result<Vec<GameInfo>, String> {
    with(app, |l| Ok(l.games())).await
}

#[tauri::command]
async fn add_game(app: AppHandle, name: String, text: String) -> Result<String, String> {
    with(app, move |l| l.add_game(&name, &text)).await
}

#[tauri::command]
async fn delete_game(app: AppHandle, game: String) -> Result<(), String> {
    with(app, move |l| l.delete_game(&game)).await
}

// ---- text files
#[tauri::command]
async fn read_file(app: AppHandle, game: String, file: String) -> Result<FileText, String> {
    with(app, move |l| l.read(&game, &file)).await
}

#[tauri::command]
async fn write_file(app: AppHandle, game: String, file: String, text: String, version: String) -> Result<FileText, String> {
    with(app, move |l| l.write(&game, &file, &text, &version)).await
}

// ---- scripts
#[tauri::command]
async fn list_scripts(app: AppHandle, game: String) -> Result<Vec<ScriptInfo>, String> {
    with(app, move |l| l.scripts(&game)).await
}

#[tauri::command]
async fn add_script(app: AppHandle, game: String, name: String, text: String) -> Result<String, String> {
    with(app, move |l| l.add_script(&game, &name, &text)).await
}

#[tauri::command]
async fn rename_script(app: AppHandle, game: String, file: String, to: String) -> Result<String, String> {
    with(app, move |l| l.rename_script(&game, &file, &to)).await
}

#[tauri::command]
async fn delete_script(app: AppHandle, game: String, file: String) -> Result<(), String> {
    with(app, move |l| l.delete_script(&game, &file)).await
}

/// Everything worth saying about a text, saved or not.
#[tauri::command]
async fn check_script(app: AppHandle, game: String, file: String, text: String) -> Result<Vec<Problem>, String> {
    with(app, move |l| l.check(&game, &file, &text)).await
}

#[tauri::command]
async fn vocabulary(app: AppHandle, game: String) -> Result<Vocabulary, String> {
    with(app, move |l| l.vocabulary(&game)).await
}

/// Renames an image, point or area everywhere it is used.
#[tauri::command]
async fn rename_place(app: AppHandle, game: String, from: String, to: String) -> Result<Renamed, String> {
    with(app, move |l| l.rename_place(&game, &from, &to)).await
}

// ---- images
#[tauri::command]
async fn list_images(app: AppHandle, game: String) -> Result<Vec<ImageEntry>, String> {
    with(app, move |l| l.images(&game)).await
}

#[tauri::command]
async fn read_image(app: AppHandle, game: String, name: String) -> Result<Response, String> {
    with(app, move |l| l.read_image(&game, &name).map(Response::new)).await
}

#[tauri::command]
async fn read_source(app: AppHandle, game: String, name: String) -> Result<Response, String> {
    with(app, move |l| l.read_source(&game, &name).map(Response::new)).await
}

#[tauri::command]
async fn save_image(app: AppHandle, game: String, name: String, shot: String, rect: Rect) -> Result<(u32, u32), String> {
    with(app, move |l| l.save_image(&game, &name, &shot, rect)).await
}

#[tauri::command]
async fn delete_image(app: AppHandle, game: String, name: String) -> Result<(), String> {
    with(app, move |l| l.delete_image(&game, &name)).await
}

// ---- screenshots, kept in each game's folder
#[tauri::command]
async fn list_shots(app: AppHandle, game: String) -> Result<Vec<ShotInfo>, String> {
    with(app, move |l| l.shots(&game)).await
}

#[tauri::command]
async fn read_shot(app: AppHandle, game: String, name: String) -> Result<Response, String> {
    with(app, move |l| {
        let path = l.shot_path(&game, &name)?;
        std::fs::read(&path).map(Response::new).map_err(|e| format!("Can't read {}: {e}", path.display()))
    })
    .await
}

#[tauri::command]
async fn delete_shot(app: AppHandle, game: String, name: String) -> Result<(), String> {
    with(app, move |l| l.delete_shot(&game, &name)).await
}

/// A box on a screenshot in work-size units, with the size of the whole picture in those units.
#[tauri::command]
fn to_work(width: u32, height: u32, rect: Rect) -> (Rect, u32, u32) {
    engine::library::to_work(width, height, rect)
}

macro_rules! handlers {
    ($($more:path),* $(,)?) => {
        tauri::generate_handler![
            app_info, open_folder, list_games, add_game, delete_game, read_file, write_file, list_scripts, add_script, rename_script,
            rename_place,
            delete_script, check_script,
            vocabulary, list_images, read_image, read_source, save_image, delete_image, list_shots, read_shot, delete_shot, to_work, $($more),*
        ]
    };
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    screen_win::wait_for_previous();

    let builder = tauri::Builder::default();

    #[cfg(windows)]
    let builder = builder.manage(pc::State::default()).setup(|app| pc::setup(app)).invoke_handler(handlers![
        pc::pc_status,
        pc::list_windows,
        pc::take_shot,
        pc::find_now,
        pc::run_script,
        pc::run_status,
        pc::stop_run,
        pc::restart_as_admin,
    ]);

    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_agent::init()).invoke_handler(handlers![
        phone::phone_status,
        phone::open_settings,
        phone::show_button,
        phone::list_apps,
        phone::run_script,
        phone::run_status,
        phone::stop_run,
    ]);

    builder.run(tauri::generate_context!()).expect("the app could not start");
}
