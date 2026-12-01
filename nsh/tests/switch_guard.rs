use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

#[test]
fn untitled_dirty_document_survives_recent_open_in_a_new_tab() {
    let original = Settings::load();
    let path = std::env::temp_dir().join(format!("solomd-switch-{}.md", std::process::id()));
    fs::write(&path, "# 另一篇\n").unwrap();
    let mut settings = original.clone();
    settings.recent = vec![path.to_string_lossy().to_string()];
    settings.save();
    solomd::set_initial_path(None);

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "脏内容").unwrap();
    app.press("最近").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.press(&name).unwrap();
    app.wait_for("另一篇").unwrap();
    app.press("tab-0").unwrap();
    app.wait_for("脏内容").unwrap();

    original.save();
    let _ = fs::remove_file(&path);
}
