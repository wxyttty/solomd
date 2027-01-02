use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn command_palette_filters_commands() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.press_key("mod+shift+p").unwrap();
    app.wait_for("关闭").unwrap();
    app.type_text("命令面板输入", "no-such-command").unwrap();
    app.wait_for("没有匹配的命令").unwrap();
}
