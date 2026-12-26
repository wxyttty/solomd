use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

/// GitHub Callout 的 `[!TIP]` 标记保存后不被转义。
#[test]
fn save_preserves_callout_markers() {
    let path = std::env::temp_dir().join(format!("solomd-callout-{}.md", std::process::id()));
    fs::write(&path, "前言\n\n> [!TIP]\n> 提示正文\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.type_text("editor", "!").unwrap();
    app.press_key("mod+s").unwrap();
    let mut saved = String::new();
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        saved = fs::read_to_string(&path).unwrap_or_default();
        if saved.contains("!前言") || saved.contains("\\[!TIP\\]") {
            break;
        }
    }
    let _ = fs::remove_file(&path);
    assert!(
        saved.contains("> [!TIP]"),
        "callout marker escaped or lost: {saved:?}"
    );
}
