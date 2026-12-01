use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

#[test]
fn typewriter_mode_keeps_the_caret_near_the_upper_middle() {
    let original = Settings::load();
    let mut settings = original.clone();
    settings.typewriter = true;
    settings.save();

    let text = (1..=60)
        .map(|index| format!("第 {index} 行内容"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", &text).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));

    let line = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| {
            node.text
                .as_ref()
                .is_some_and(|text| text.text.text.contains("第 60 行内容"))
        })
        .expect("line 60 laid out");
    assert!(line.bounds.origin.y.0 < 600.0, "{:?}", line.bounds);

    original.save();
}
