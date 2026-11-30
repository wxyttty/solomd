use std::fs;
use std::time::Duration;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn external_change_reloads_a_clean_document() {
    let path = std::env::temp_dir().join(format!("solomd-ext-{}.md", std::process::id()));
    fs::write(&path, "# 旧标题\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("旧标题").unwrap();
    // 等轮询基线建立（首轮只记路径）。
    std::thread::sleep(Duration::from_millis(2300));
    fs::write(&path, "# 新标题\n").unwrap();
    app.wait_for("新标题").unwrap();
    let _ = fs::remove_file(&path);
}
