use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

fn joined(app: &Headless) -> String {
    app.screen().texts().join("")
}

#[test]
fn source_mode_find_replace_uses_the_editor_search() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "hello hello").unwrap();
    app.press("源码").unwrap();
    app.wait_for("富文本").unwrap();
    app.press("查找").unwrap();
    app.type_text("查找", "hello").unwrap();
    app.wait_for("1 / 2").unwrap();
    app.press("下一个").unwrap();
    app.wait_for("2 / 2").unwrap();
    app.type_text("替换为", "dog").unwrap();
    app.press("替换").unwrap();
    app.wait_for("1 / 1").unwrap();
    assert!(joined(&app).contains("dog"));
    assert!(joined(&app).contains("hello"));
    app.press("全部替换").unwrap();
    app.wait_for("无匹配").unwrap();
    assert!(joined(&app).contains("dog dog"));
}
