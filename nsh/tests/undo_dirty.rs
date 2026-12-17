use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

/// 撤销回到已保存内容后，标签页的未保存标记必须消失。
#[test]
fn undo_clears_the_unsaved_marker() {
    let original = Settings::load();
    let path = std::env::temp_dir().join(format!("solomd-undo-{}.md", std::process::id()));
    fs::write(&path, "# 标题\n\n原始正文\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();

    app.type_text("editor", "补充一句").unwrap();
    app.wait_for(&format!("• {name}")).unwrap();

    app.press_key("mod+z").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| t == &name),
        "撤销后应回到未修改状态，仍看到标记：{texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t == &format!("• {name}")),
        "撤销后未保存标记没有消失：{texts:?}"
    );

    original.save();
    let _ = fs::remove_file(&path);
}
