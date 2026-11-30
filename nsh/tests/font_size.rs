use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

fn body_size(app: &Headless) -> f32 {
    app.screen()
        .layout_nodes()
        .into_iter()
        .filter_map(|node| node.text)
        .find(|text| text.text.text.contains("正文"))
        .and_then(|text| text.text.spans.first().map(|span| span.style.font_size.0))
        .expect("body text")
}

#[test]
fn body_font_size_follows_the_setting() {
    let original = Settings::load();
    let mut settings = original.clone();
    settings.font_size = 18.0;
    settings.save();

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "正文").unwrap();
    assert_eq!(body_size(&app), 18.0);

    original.save();
}
