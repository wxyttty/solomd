use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn selection_bubble_applies_inline_marks() {
    let path = std::env::temp_dir().join(format!("solomd-bubble-{}.md", std::process::id()));
    fs::write(&path, "hello\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.type_text("editor", "!").unwrap();
    app.press_key("mod+a").unwrap();
    app.wait_for("加粗所选").unwrap();
    app.wait_for("斜体所选").unwrap();
    app.wait_for("AI 写作").unwrap();
    app.press("加粗所选").unwrap();
    app.press_key("mod+s").unwrap();
    let mut saved = String::new();
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        saved = fs::read_to_string(&path).unwrap_or_default();
        if saved.contains("**!hello**") {
            break;
        }
    }
    let _ = fs::remove_file(&path);
    assert!(saved.contains("**!hello**"), "saved file was {saved:?}");
}
