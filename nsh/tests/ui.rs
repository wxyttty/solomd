use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn app_starts_and_opens_ai_panel_and_settings() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.press("AI").unwrap();
    app.wait_for("AI 写作").unwrap();
    app.wait_for("改写").unwrap();
    app.press("设置").unwrap();
    app.wait_for("AI 设置").unwrap();
    app.wait_for("API Key").unwrap();
    app.wait_for("保存").unwrap();
}
