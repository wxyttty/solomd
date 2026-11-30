use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

#[test]
fn untitled_dirty_document_is_not_discarded_by_recent_open() {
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
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.press(&name).unwrap();
    app.wait_for("未命名文档还有未保存内容，请先保存").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|text| text.contains("脏内容"))
    );

    original.save();
    let _ = fs::remove_file(&path);
}
