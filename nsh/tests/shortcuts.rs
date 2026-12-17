use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn shortcut_sheet_opens_and_closes() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.press_key("mod+shift+/").unwrap();
    app.wait_for("视图与排版").unwrap();
    app.wait_for("查找与替换").unwrap();
    app.wait_for("⇧⌘/").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for("打开 Markdown").unwrap();
}
