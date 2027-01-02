use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn settings_center_opens_and_filters() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.press_key("mod+,").unwrap();
    app.wait_for("设置").unwrap();
    app.type_text("设置搜索", "no-such-setting").unwrap();
    app.wait_for("没有匹配的设置").unwrap();
}
