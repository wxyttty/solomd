use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn split_view_shows_source_and_preview() {
    let path = std::env::temp_dir().join(format!("solomd-split-{}.md", std::process::id()));
    fs::write(&path, "# 分屏标题\n\n正文段落\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("分屏标题").unwrap();
    app.press("源码").unwrap();
    app.wait_for("# 分屏标题").unwrap();
    app.press_key("mod+shift+d").unwrap();
    app.wait_for("分屏标题").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().filter(|text| text.contains("正文段落")).count() >= 2,
        "preview pane did not render: {texts:?}"
    );
    app.press_key("mod+shift+d").unwrap();

    let _ = fs::remove_file(&path);
}
