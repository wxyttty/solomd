use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn source_mode_survives_switching_tabs() {
    let path = std::env::temp_dir().join(format!("solomd-tab-source-{}.md", std::process::id()));
    fs::write(&path, "# A\n\nA 文档\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.press("源码").unwrap();
    app.wait_for("富文本").unwrap();
    app.press("+").unwrap();
    app.wait_for("未命名").unwrap();
    app.press("tab-0").unwrap();
    app.wait_for("富文本").unwrap();
    app.press("富文本").unwrap();
    app.wait_for("源码").unwrap();

    let _ = fs::remove_file(path);
}
