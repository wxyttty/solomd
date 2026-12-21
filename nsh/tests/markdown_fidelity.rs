use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

/// 打开再保存不丢引用式链接定义，也不把 HTML 块/注释转义。
#[test]
fn save_preserves_reference_definitions_and_html() {
    let path = std::env::temp_dir().join(format!("solomd-fidelity-{}.md", std::process::id()));
    fs::write(
        &path,
        "see [docs][ref] and <b>inline</b>\n\n<!-- comment -->\n\n<details>\n<summary>more</summary>\n\nhidden\n</details>\n\n[ref]: https://example.com \"Example\"\n",
    )
    .unwrap();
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
        if saved.contains("**") || saved.contains("[ref]:") {
            break;
        }
    }
    assert!(saved.contains("<!-- comment -->"), "comment escaped: {saved:?}");
    assert!(!saved.contains("\\<!--"), "comment escaped: {saved:?}");
    assert!(saved.contains("<details>"), "details escaped: {saved:?}");
    assert!(saved.contains("<b>inline</b>"), "inline html escaped: {saved:?}");
    assert!(
        saved.contains("[ref]: https://example.com \"Example\""),
        "definition dropped: {saved:?}"
    );
    assert!(!saved.contains("SOLOMDOPAQUE"), "placeholder leaked: {saved:?}");

    // 源码模式往返：切过去编辑再切回，HTML 与定义仍原样保存。
    app.press("源码").unwrap();
    app.wait_for("富文本").unwrap();
    app.type_text("source-editor", "x").unwrap();
    app.press("富文本").unwrap();
    app.wait_for("源码").unwrap();
    app.press_key("mod+s").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    let saved = fs::read_to_string(&path).unwrap_or_default();
    if saved.is_empty() {
        println!("path={} exists={}", path.display(), path.exists());
        let _ = fs::remove_file(&path);
        panic!("file empty after source round trip; texts={:?}", app.screen().texts());
    }
    let _ = fs::remove_file(&path);
    assert!(saved.contains("<!-- comment -->"), "source round trip lost comment: {saved:?}");
    assert!(saved.contains("<details>"), "source round trip lost details: {saved:?}");
    assert!(saved.contains("[ref]: https://example.com"), "source round trip lost definition: {saved:?}");
}

