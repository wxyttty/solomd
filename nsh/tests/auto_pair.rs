use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn rich_editor_auto_pairs_brackets_and_skips_closer() {
    let path = std::env::temp_dir().join(format!("solomd-autopair-{}.md", std::process::id()));
    fs::write(&path, "\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.type_text("editor", "(").unwrap();
    app.type_text("editor", "x").unwrap();
    app.type_text("editor", ")").unwrap();
    app.press_key("mod+s").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let saved = fs::read_to_string(&path).unwrap_or_default();
    assert!(saved.contains("(x)"), "unexpected: {saved:?}");
    assert!(!saved.contains("(x))"), "unexpected: {saved:?}");
    let _ = fs::remove_file(&path);
}
