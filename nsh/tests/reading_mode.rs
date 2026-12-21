use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn reading_mode_locks_editing_until_toggled_off() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "可写正文").unwrap();
    app.wait_for("4 字 · 约 1 分钟").unwrap();
    app.press("阅读").unwrap();
    app.wait_for("阅读模式：已锁定编辑（⌘⇧Y 退出）").unwrap();
    let _ = app.type_text("editor", "x");
    assert!(app.screen().texts().iter().any(|t| t.contains("可写正文")));
    assert!(
        !app.screen().texts().iter().any(|t| t.contains("x可写正文")),
        "reading mode accepted typing: {:?}",
        app.screen().texts()
    );
    app.press("阅读").unwrap();
    app.type_text("editor", "!").unwrap();
    app.wait_for("可写正文!").unwrap();
}
