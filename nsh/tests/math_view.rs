use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn inline_and_block_math_render_as_canvas() {
    let path = std::env::temp_dir().join(format!("solomd-math-{}.md", std::process::id()));
    fs::write(&path, "行内 $x^2$ 公式\n\n$$\\frac{1}{2}$$\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    let nodes = app.screen().layout_nodes();
    assert!(
        nodes
            .iter()
            .any(|node| node.test_id.as_deref() == Some("math-block"))
    );
    let canvases = nodes
        .iter()
        .filter(|node| format!("{:?}", node.kind).contains("Canvas"))
        .count();
    assert!(canvases >= 2, "expected inline and block math canvases");
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|text| text.contains("$x^2$"))
    );
    let _ = fs::remove_file(&path);
}
