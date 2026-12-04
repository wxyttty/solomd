use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

#[test]
fn switching_files_leaves_source_mode_and_shows_the_new_document() {
    let original = Settings::load();
    let dir = std::env::temp_dir().join(format!("solomd-srcswitch-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.md");
    let b = dir.join("b.md");
    fs::write(&a, "# A 文档\n").unwrap();
    fs::write(&b, "# B 文档\n").unwrap();
    let mut settings = original.clone();
    settings.recent = vec![b.to_string_lossy().to_string()];
    settings.save();
    solomd::set_initial_path(Some(a.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("A 文档").unwrap();
    app.press("源码").unwrap();
    app.wait_for("富文本").unwrap();
    app.press("最近").unwrap();
    app.wait_for("b.md").unwrap();
    app.press("b.md").unwrap();
    app.wait_for("B 文档").unwrap();
    // 源码开关是图标按钮，按无障碍名判断它是否回到「源码」文字。
    app.wait_for("源码").unwrap();

    original.save();
    let _ = fs::remove_dir_all(&dir);
}
