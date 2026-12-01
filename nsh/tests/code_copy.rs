use std::fs;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn code_block_copy_button_puts_the_code_on_the_clipboard() {
    let path = std::env::temp_dir().join(format!("solomd-copy-{}.md", std::process::id()));
    fs::write(&path, "```rust\nfn main() {}\n```\n").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.wait_for("rust").unwrap();
    app.press("code-copy").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let clipboard = app.screen().clipboard().unwrap_or_default();
    assert!(clipboard.contains("fn main() {}"), "{clipboard:?}");
    let _ = fs::remove_file(&path);
}
