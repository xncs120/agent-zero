//! Prints the step list as JSON, for the browser-only version of the interface.
fn main() {
    println!("{}", serde_json::to_string(engine::spec::STEPS).unwrap());
}
