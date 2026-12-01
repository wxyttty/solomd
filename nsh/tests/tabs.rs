use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn tabs_keep_separate_documents() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "A 文档").unwrap();
    app.press("+").unwrap();
    app.type_text("editor", "B 文档").unwrap();
    app.wait_for("B 文档").unwrap();
    app.press("tab-0").unwrap();
    app.wait_for("A 文档").unwrap();
    app.press("tab-other").unwrap();
    app.wait_for("B 文档").unwrap();
}
