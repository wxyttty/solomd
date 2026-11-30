use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn mermaid_fence_renders_a_diagram_not_source() {
    let path = std::env::temp_dir().join(format!("solomd-mermaid-{}.md", std::process::id()));
    fs::write(&path, "# 图\n\n```mermaid\ngraph TD\n  A --> B\n```\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("图").unwrap();
    let nodes = app.screen().layout_nodes();
    let has_diagram = nodes.iter().any(|node| {
        format!("{:?}", node.kind).contains("Canvas")
            || format!("{:?}", node.kind).contains("Image")
    });
    for node in &nodes {
        if format!("{:?}", node.kind).contains("Canvas")
            || format!("{:?}", node.kind).contains("Image")
        {
            println!("diagram node: {:?} {:?}", node.kind, node.bounds);
        }
    }
    assert!(has_diagram, "expected a rendered Mermaid canvas/image");
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("```mermaid"))
    );
    let _ = fs::remove_file(&path);
}
