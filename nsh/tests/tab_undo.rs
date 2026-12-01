use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn undo_history_survives_switching_tabs() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "A 文档").unwrap();
    app.press("+").unwrap();
    app.type_text("editor", "B 文档").unwrap();
    app.wait_for("B 文档").unwrap();
    app.press("tab-0").unwrap();
    app.wait_for("A 文档").unwrap();
    app.press_key("mod+z").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|text| text.contains("A 文档"))
    );
    app.press_key("mod+shift+z").unwrap();
    app.wait_for("A 文档").unwrap();
}
