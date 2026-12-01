use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

#[test]
fn closing_a_clean_tab_returns_to_the_previous_document() {
    let original = Settings::load();
    let dir = std::env::temp_dir().join(format!("solomd-tabclose-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.md");
    let b = dir.join("b.md");
    fs::write(&a, "# A 文档\n").unwrap();
    fs::write(&b, "# B 文档\n").unwrap();
    let mut settings = original.clone();
    settings.recent = vec![b.to_string_lossy().to_string()];
    settings.save();
    solomd::set_initial_path(Some(a.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("A 文档").unwrap();
    app.press("最近").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    app.press("b.md").unwrap();
    app.wait_for("B 文档").unwrap();
    app.press("tab-close-other").unwrap();
    app.wait_for("A 文档").unwrap();

    original.save();
    let _ = fs::remove_dir_all(&dir);
}
