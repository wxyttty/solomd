use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

#[test]
fn starts_with_a_saved_palette() {
    let original = Settings::load();
    let mut settings = original.clone();
    settings.theme = "graphite".into();
    settings.save();

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();

    original.save();
}
