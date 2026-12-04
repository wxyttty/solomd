use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

#[test]
fn ai_key_is_saved_to_the_local_settings_file() {
    let original = Settings::load();
    let mut settings = original.clone();
    settings.ai.api_key.clear();
    settings.save();

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.press("AI").unwrap();
    app.press("设置").unwrap();
    app.wait_for("API Key").unwrap();
    app.type_text("ai-key", "sk-local-test").unwrap();
    app.press("ai-settings-save").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));

    assert_eq!(Settings::load().ai.api_key, "sk-local-test");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(Settings::path())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    original.save();
}
