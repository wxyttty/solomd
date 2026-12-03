use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn the_start_page_shows_recent_and_outline() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.wait_for("最近文件").unwrap();
    assert!(!app.screen().texts().contains(&"没有标题"));
}
