use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn opening_a_file_hides_the_start_sidebar_and_it_toggles() {
    let path = std::env::temp_dir().join(format!("solomd-sidebar-{}.md", std::process::id()));
    fs::write(&path, "# 打开后收起侧栏\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    assert!(!app.screen().texts().contains(&"最近文件"));

    app.press("最近").unwrap();
    app.wait_for("最近文件").unwrap();
    app.press("大纲").unwrap();
    app.wait_for("大纲").unwrap();
    assert!(!app.screen().texts().contains(&"最近文件"));
    app.press("关闭侧栏").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!app.screen().texts().contains(&"最近文件"));

    let _ = fs::remove_file(path);
}
