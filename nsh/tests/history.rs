use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn outline_jump_can_go_back_and_forward() {
    let path = std::env::temp_dir().join(format!("solomd-history-{}.md", std::process::id()));
    fs::write(&path, "# 第一节\n\n正文\n\n# 第二节\n\n更多正文\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.wait_for("1:1").unwrap();
    app.press("大纲").unwrap();
    app.wait_for("第一节").unwrap();
    app.press("outline-item >> nth=0").unwrap();
    app.wait_for("1:1").unwrap();
    app.press("outline-item >> nth=1").unwrap();
    app.wait_for("3:1").unwrap();
    app.press_key("alt+left").unwrap();
    app.wait_for("1:1").unwrap();
    app.press_key("alt+right").unwrap();
    app.wait_for("3:1").unwrap();
    let _ = fs::remove_file(&path);
}
