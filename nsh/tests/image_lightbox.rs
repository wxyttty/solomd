use std::fs;
use std::path::PathBuf;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn pressing_an_image_opens_the_lightbox() {
    let path = std::env::temp_dir().join(format!("solomd-image-{}.md", std::process::id()));
    let icon = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icon.png");
    fs::write(&path, format!("![图标]({})\n", icon.display())).unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    app.press("inline-image").unwrap();
    app.wait_for("关闭").unwrap();
    let _ = fs::remove_file(&path);
}
