fn main() {
    // Web pages may only listen for run events; everything else goes through the app's Rust code.
    tauri_plugin::Builder::new(&["registerListener", "removeListener"]).android_path("android").build();
}
