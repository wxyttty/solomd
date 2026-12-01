use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn footnote_reference_and_definition_survive_rendering() {
    let path = std::env::temp_dir().join(format!("solomd-foot-{}.md", std::process::id()));
    fs::write(&path, "正文[^1]\n\n[^1]: 注释文字\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    let joined = app.screen().texts().join("\n");
    assert!(joined.contains("[^1]: 注释文字"), "{joined}");
    let _ = fs::remove_file(&path);
}
