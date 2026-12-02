use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use solomd::settings::Settings;

#[test]
fn ai_result_is_reviewed_in_place_before_accepting() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 8192];
        let _ = stream.read(&mut request);
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"好\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).unwrap();
    });

    let original = Settings::load();
    let mut settings = original.clone();
    settings.ai.provider = "mock".into();
    settings.ai.base_url = format!("http://{addr}/v1");
    settings.ai.model = "mock".into();
    settings.ai.api_key = "test-key".into();
    settings.save();

    let path = std::env::temp_dir().join(format!("solomd-ai-review-{}.md", std::process::id()));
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
    app.wait_for("拒绝").unwrap();
    app.wait_for("接受").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|text| text.contains("你好"))
    );
    app.press("接受").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!app.screen().texts().contains(&"拒绝"));

    original.save();
    let _ = fs::remove_file(&path);
    server.join().unwrap();
}
