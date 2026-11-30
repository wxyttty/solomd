use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn source_mode_round_trips_markdown() {
    let path = std::env::temp_dir().join(format!("solomd-source-{}.md", std::process::id()));
    fs::write(&path, "# 标题\n\n正文\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("标题").unwrap();
    app.press("源码").unwrap();
    app.wait_for("# 标题").unwrap();
    app.press("富文本").unwrap();
    app.wait_for("标题").unwrap();

    let _ = fs::remove_file(&path);
}
