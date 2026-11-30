use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn quick_open_filters_recent_files() {
    let path = std::env::temp_dir().join(format!("solomd-quick-{}.md", std::process::id()));
    fs::write(&path, "# 快速打开\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("快速打开").unwrap();
    app.press_key("mod+p").unwrap();
    app.wait_for("关闭").unwrap();
    app.type_text("快速搜索", "no-such-file").unwrap();
    app.wait_for("没有最近文件").unwrap();
    let _ = fs::remove_file(&path);
}
