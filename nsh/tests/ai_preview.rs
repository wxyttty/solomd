use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

/// 预览按 Markdown 渲染：流式输出里的标题和强调先变成排版结果，
/// 不会以 `##` / `**` 这样的标记原样停在面板里。
#[test]
fn ai_preview_renders_markdown_while_streaming() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 8192];
        let _ = stream.read(&mut request);
        let head = "data: {\"choices\":[{\"delta\":{\"content\":\"## 小标题\\n\\n\"}}]}\n\n";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{}",
            head
        );
        stream.write_all(response.as_bytes()).unwrap();
        stream.flush().unwrap();
        // 留出观察窗口：此时面板还在生成，第二轮才结束。
        std::thread::sleep(std::time::Duration::from_millis(800));
        let _ = stream.write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"**\xe5\x8a\xa0\xe7\xb2\x97**\"}}]}\n\n");
        let _ = stream.write_all(b"data: [DONE]\n\n");
    });

    let original = Settings::load();
    let mut settings = original.clone();
    settings.ai.provider = "mock".into();
    settings.ai.base_url = format!("http://{addr}/v1");
    settings.ai.model = "mock".into();
    settings.ai.api_key = "k".into();
    settings.save();

    let path = std::env::temp_dir().join(format!("solomd-ai-preview-{}.md", std::process::id()));
    fs::write(&path, "原文").unwrap();
    solomd::set_initial_path(Some(path.clone()));

    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    app.wait_for(&name).unwrap();
    app.type_text("editor", "原文").unwrap();
    app.press_key("mod+a").unwrap();
    app.wait_for("AI 写作").unwrap();
    app.press("AI").unwrap();
    app.wait_for("改写").unwrap();
    app.press("改写").unwrap();
    app.wait_for("小标题").unwrap();
    let texts = app.screen().texts();
    assert!(
        !texts.iter().any(|text| text.contains("## 小标题")),
        "preview keeps the heading markup: {texts:?}"
    );

    original.save();
    let _ = fs::remove_file(&path);
    server.join().unwrap();
}
