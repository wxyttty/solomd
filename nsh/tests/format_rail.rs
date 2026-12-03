use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn formatting_rail_is_available_while_editing() {
    let path = std::env::temp_dir().join(format!("solomd-format-{}.md", std::process::id()));
    fs::write(&path, "正文\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.wait_for("format-bold").unwrap();
    app.type_text("editor", "hello").unwrap();
    app.press_key("mod+a").unwrap();
    app.press("format-bold").unwrap();
    app.press("format-italic").unwrap();
    app.press("format-bullet").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));

    let _ = fs::remove_file(path);
}
