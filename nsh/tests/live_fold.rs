use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

fn joined(app: &Headless) -> String {
    app.screen().texts().join("")
}

#[test]
fn live_fold_hides_and_restores_section_body() {
    let path = std::env::temp_dir().join(format!("solomd-fold-{}.md", std::process::id()));
    fs::write(&path, "# 折叠标题\n\n隐藏段落\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    assert!(joined(&app).contains("折叠标题"));
    assert!(joined(&app).contains("隐藏段落"));
    app.press("折叠或展开").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert!(!joined(&app).contains("隐藏段落"));
    app.press("折叠或展开").unwrap();
    app.wait_for("隐藏段落").unwrap();

    app.press_key("mod+alt+f").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert!(!joined(&app).contains("隐藏段落"));
    app.press_key("mod+alt+f").unwrap();
    app.wait_for("隐藏段落").unwrap();
    let _ = fs::remove_file(&path);
}
