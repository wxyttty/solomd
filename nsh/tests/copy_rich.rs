use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn copy_as_rich_text_puts_html_and_text_on_the_clipboard() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "hello").unwrap();
    app.press_key("mod+a").unwrap();
    app.press("加粗所选").unwrap();
    app.press("复制为富文本").unwrap();
    app.settle();
    let item = match app.screen().clipboard_item().cloned() {
        Some(item) => item,
        None => {
            println!("texts: {:?}", app.screen().texts());
            panic!("clipboard item was not written");
        }
    };
    assert_eq!(item.text, "hello");
    let html = item.html.clone().expect("html format missing");
    assert!(html.contains("<strong>hello</strong>"), "html was {html:?}");
}
