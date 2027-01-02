use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn list_enter_continues_bullet_list() {
    let path = std::env::temp_dir().join(format!("solomd-list-{}.md", std::process::id()));
    fs::write(&path, "\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.type_text("editor", "- 第一项").unwrap();
    app.press_key("enter").unwrap();
    app.type_text("editor", "第二项").unwrap();
    app.press_key("mod+s").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let saved = fs::read_to_string(&path).unwrap_or_default();
    assert!(saved.contains("- 第一项\n- 第二项"), "unexpected: {saved:?}");
    let _ = fs::remove_file(&path);
}
