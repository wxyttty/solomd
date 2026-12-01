use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn toc_marker_renders_an_outline_block() {
    let path = std::env::temp_dir().join(format!("solomd-toc-{}.md", std::process::id()));
    fs::write(&path, "# 一\n\n[toc]\n\n## 二\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("一").unwrap();
    assert!(
        app.screen()
            .layout_nodes()
            .iter()
            .any(|node| node.test_id.as_deref() == Some("toc"))
    );
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|text| text.contains("[toc]"))
    );
    let _ = fs::remove_file(&path);
}
