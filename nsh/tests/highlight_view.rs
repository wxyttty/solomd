use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn code_block_renders_with_multiple_token_colors() {
    let path = std::env::temp_dir().join(format!("solomd-highlight-{}.md", std::process::id()));
    fs::write(
        &path,
        "```rust\nfn main() {\n    let answer = 42;\n    println!(\"hi\");\n}\n```\n",
    )
    .unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("fn main() {\n    let answer = 42;\n    println!(\"hi\");\n}")
        .unwrap();

    let mut colors = std::collections::BTreeSet::new();
    for node in app.screen().layout_nodes() {
        if let Some(text) = &node.text
            && (text.text.text.contains("fn main") || text.text.text.contains("let answer"))
        {
            for span in &text.text.spans {
                colors.insert(format!("{:?}", span.style.color));
            }
        }
    }
    assert!(colors.len() > 1, "expected token colors, got {colors:?}");
    let _ = fs::remove_file(&path);
}
