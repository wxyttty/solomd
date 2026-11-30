//! AI 写作：改写、续写、翻译、格式化、润色。
//!
//! 只接 OpenAI 兼容的 `/chat/completions`（DeepSeek、OpenAI、Ollama、
//! OpenRouter、硅基流动、LM Studio、vLLM 与自定义 base URL 都走它）。
//! 请求在后台线程阻塞执行，结果经 channel 回到 UI 线程，避免阻塞引擎线程。

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use serde::Serialize;

use crate::settings::AiSettings;

const KEYRING_SERVICE: &str = "solomd";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Rewrite,
    Continue,
    Translate,
    Format,
    Polish,
}

impl Action {
    pub const ALL: [Action; 5] = [
        Action::Rewrite,
        Action::Continue,
        Action::Translate,
        Action::Format,
        Action::Polish,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Action::Rewrite => "改写",
            Action::Continue => "续写",
            Action::Translate => "翻译",
            Action::Format => "格式化",
            Action::Polish => "润色",
        }
    }

    fn instruction(self) -> &'static str {
        match self {
            Action::Rewrite => {
                "重写下面的文字：保留原意与信息量，换一种更清晰的表达，不要添加原文没有的事实。"
            }
            Action::Continue => {
                "接着下面的文字继续写下去：保持同样的语气、人称和主题，只输出续写的部分。"
            }
            Action::Translate => {
                "翻译下面的文字：中文译成英文，其他语言译成中文。只输出译文，保留 Markdown 格式。"
            }
            Action::Format => {
                "把下面的文字整理成规范的 Markdown：补上合适的标题层级、列表和段落分隔，不改变文字内容。"
            }
            Action::Polish => {
                "润色下面的文字：修正错别字、语病和标点，让表达更顺畅，不改变原意和篇幅。"
            }
        }
    }
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<Message<'a>>,
    temperature: f32,
    stream: bool,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'a str,
    content: &'a str,
}

/// 一次 AI 请求的结果，按到达顺序投递到 UI。
#[derive(Debug, Clone)]
pub enum AiEvent {
    Delta(String),
    Done,
    Failed(String),
}

pub struct AiRequest {
    pub action: Action,
    pub selection: String,
}

/// 在后台线程发起请求；返回事件接收端。UI 侧用 `set_interval` 轮询。
pub fn start(settings: AiSettings, request: AiRequest) -> Receiver<AiEvent> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let result = run(&settings, &request, &tx);
        if let Err(e) = result {
            let _ = tx.send(AiEvent::Failed(e));
        }
    });
    rx
}

fn run(settings: &AiSettings, request: &AiRequest, tx: &Sender<AiEvent>) -> Result<(), String> {
    let key = read_key(&settings.provider)?;
    run_with_key(settings, request, &key, tx)
}

fn run_with_key(
    settings: &AiSettings,
    request: &AiRequest,
    key: &str,
    tx: &Sender<AiEvent>,
) -> Result<(), String> {
    let url = endpoint(&settings.base_url);
    let user = if request.selection.trim().is_empty() {
        "（没有选中文字，请直接给出一个示例。）".to_string()
    } else {
        request.selection.clone()
    };
    let body = ChatRequest {
        model: &settings.model,
        messages: vec![
            Message {
                role: "system",
                content: request.action.instruction(),
            },
            Message {
                role: "user",
                content: &user,
            },
        ],
        temperature: settings.temperature,
        stream: true,
    };

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败：{e}"))?;
    let resp = client
        .post(&url)
        .header("Authorization", format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .map_err(|e| format!("请求 {url} 失败：{e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().unwrap_or_default();
        return Err(format!("{status}：{}", truncate(&text, 400)));
    }

    let reader = std::io::BufReader::new(resp);
    use std::io::BufRead;
    for line in reader.lines() {
        let line = line.map_err(|e| format!("读取响应失败：{e}"))?;
        let Some(data) = line.trim().strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data.is_empty() {
            continue;
        }
        if data == "[DONE]" {
            let _ = tx.send(AiEvent::Done);
            return Ok(());
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(data) else {
            continue;
        };
        if let Some(error) = value
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str)
        {
            return Err(format!("AI 返回错误：{error}"));
        }
        let piece = value
            .pointer("/choices/0/delta/content")
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                value
                    .pointer("/choices/0/message/content")
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or("");
        if !piece.is_empty() {
            let _ = tx.send(AiEvent::Delta(piece.to_string()));
        }
    }
    let _ = tx.send(AiEvent::Done);
    Ok(())
}

fn endpoint(base: &str) -> String {
    let base = base.trim_end_matches('/');
    if base.ends_with("/chat/completions") {
        base.to_string()
    } else if base.ends_with("/v1") {
        format!("{base}/chat/completions")
    } else {
        format!("{base}/v1/chat/completions")
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

fn entry(provider: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("ai-{provider}"))
        .map_err(|e| format!("打开钥匙串失败：{e}"))
}

pub fn read_key(provider: &str) -> Result<String, String> {
    match entry(provider)?.get_password() {
        Ok(key) if !key.trim().is_empty() => Ok(key),
        Ok(_) => Err(format!("{provider} 的 API key 为空")),
        Err(keyring::Error::NoEntry) => Err(format!("尚未设置 {provider} 的 API key")),
        Err(e) => Err(format!("读取 {provider} 的 API key 失败：{e}")),
    }
}

pub fn save_key(provider: &str, key: &str) -> Result<(), String> {
    entry(provider)?
        .set_password(key)
        .map_err(|e| format!("保存 API key 失败：{e}"))
}

pub fn has_key(provider: &str) -> bool {
    entry(provider)
        .and_then(|e| match e.get_password() {
            Ok(key) => Ok(!key.trim().is_empty()),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(e) => Err(format!("{e}")),
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_an_instruction() {
        for action in Action::ALL {
            assert!(!action.instruction().is_empty());
            assert!(!action.label().is_empty());
        }
    }

    #[test]
    fn endpoint_normalizes_base_urls() {
        assert_eq!(
            endpoint("https://api.openai.com/v1"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            endpoint("https://api.deepseek.com"),
            "https://api.deepseek.com/v1/chat/completions"
        );
        assert_eq!(
            endpoint("http://localhost:11434"),
            "http://localhost:11434/v1/chat/completions"
        );
        assert_eq!(
            endpoint("https://openrouter.ai/api/v1/chat/completions"),
            "https://openrouter.ai/api/v1/chat/completions"
        );
    }

    #[test]
    fn streams_sse_deltas() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let body = "data: {\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\n\n                        data: {\"choices\":[{\"delta\":{\"content\":\"好\"}}]}\n\n                        data: [DONE]\n\n";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).unwrap();
        });
        let settings = AiSettings {
            provider: "test".into(),
            base_url: format!("http://{addr}/v1"),
            model: "test-model".into(),
            temperature: 0.0,
        };
        let (tx, rx) = channel();
        run_with_key(
            &settings,
            &AiRequest {
                action: Action::Polish,
                selection: "原文".into(),
            },
            "test-key",
            &tx,
        )
        .unwrap();
        drop(tx);
        let events: Vec<AiEvent> = rx.into_iter().collect();
        assert!(matches!(&events[0], AiEvent::Delta(s) if s == "你"));
        assert!(matches!(&events[1], AiEvent::Delta(s) if s == "好"));
        assert!(matches!(&events[2], AiEvent::Done));
        server.join().unwrap();
    }

    #[test]
    fn request_body_is_openai_compatible() {
        let body = ChatRequest {
            model: "deepseek-chat",
            messages: vec![Message {
                role: "user",
                content: "hi",
            }],
            temperature: 0.3,
            stream: true,
        };
        let json = serde_json::to_string(&body).unwrap();
        assert!(json.contains("\"model\":\"deepseek-chat\""));
        assert!(json.contains("\"stream\":true"));
    }
}
