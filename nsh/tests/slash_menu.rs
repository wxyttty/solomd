use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn slash_menu_inserts_a_block_and_removes_the_slash() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "/").unwrap();
    app.wait_for("一级标题").unwrap();
    app.wait_for("表格").unwrap();
    app.press("表格").unwrap();
    app.wait_for("列 1").unwrap();
    assert!(
        !app.screen().texts().iter().any(|t| t.trim() == "/"),
        "slash left behind: {:?}",
        app.screen().texts()
    );
}
