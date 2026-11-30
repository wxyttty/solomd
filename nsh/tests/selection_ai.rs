use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn selection_shows_ai_bubble_and_opens_panel() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "hello world").unwrap();
    app.press_key("mod+a").unwrap();
    app.wait_for("AI 写作").unwrap();
    app.press("AI 写作").unwrap();
    // 没有 key 时先落到设置页；有 key 时直接是动作面板。
    app.wait_for("API Key").unwrap();
    app.wait_for("供应商").unwrap();
}

#[test]
fn typing_marks_document_dirty_and_counts_words() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "你好 world").unwrap();
    app.wait_for("• 未命名").unwrap();
    app.wait_for("3 字 · 7 字符 · 1 行 · 约 1 分钟").unwrap();
}
