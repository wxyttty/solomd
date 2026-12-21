//! 图片 NodeView：点击图片打开应用内 lightbox。

use std::cell::RefCell;

use nsh_base::rich_editor::{
    model::Node,
    view::{NodeView, NodeViewCx},
};
use nsh_base::theme;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use serde_json::Value;

thread_local! {
    static LIGHTBOX: RefCell<Option<Signal<Option<String>>>> = const { RefCell::new(None) };
}

pub fn install(signal: Signal<Option<String>>) {
    LIGHTBOX.with_borrow_mut(|slot| *slot = Some(signal));
}

fn open(src: String) {
    LIGHTBOX.with_borrow(|slot| {
        if let Some(signal) = slot {
            signal.set(Some(src));
        }
    });
}

pub struct ImageView;

/// 把 `file://` 本地图片地址解成可解码路径：去 scheme、percent 解码，
/// 并处理 `localhost/` 与 Windows 盘符前多余的 `/`；其他 src 原样返回。
fn resolve_src(src: &str) -> String {
    let Some(rest) = src
        .strip_prefix("file://")
        .or_else(|| src.strip_prefix("FILE://"))
    else {
        return src.to_string();
    };
    let path = match rest.strip_prefix("localhost/") {
        Some(rest) => format!("/{rest}"),
        None => rest.to_string(),
    };
    let bytes = path.as_bytes();
    if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        percent_decode(&path[1..])
    } else {
        percent_decode(&path)
    }
}

/// 解码 `%20` 这类 UTF-8 百分号编码；格式不完整时保留原样。
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) = (
                (bytes[index + 1] as char).to_digit(16),
                (bytes[index + 2] as char).to_digit(16),
            )
        {
            out.push(((high << 4) | low) as u8);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

impl NodeView for ImageView {
    fn create(&self, _cx: &NodeViewCx, node: &Node) -> AnyElement {
        let raw_src = node
            .attrs()
            .get("src")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let alt = node
            .attrs()
            .get("alt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if raw_src.is_empty() {
            return text(alt)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground)
                .into_element();
        }
        let src = resolve_src(&raw_src);
        let click_src = src.clone();
        view()
            .my(px(4.0))
            .min_w(px(24.0))
            .min_h(px(24.0))
            .cursor_pointer()
            .test_id("inline-image")
            .on_press(move || open(click_src.clone()))
            .child(image(ImageSrc::from(src)).max_w(px(760.0)).rounded(px(6.0)))
            .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_file_uris_and_percent_encoding() {
        assert_eq!(
            resolve_src("file:///Users/a/my%20notes/%E6%B5%8B%E8%AF%95.png"),
            "/Users/a/my notes/测试.png"
        );
        assert_eq!(
            resolve_src("file://localhost/Users/a/pic.png"),
            "/Users/a/pic.png"
        );
        assert_eq!(
            resolve_src("file:///C:/Users/a/pic.png"),
            "C:/Users/a/pic.png"
        );
        assert_eq!(resolve_src("assets/a.png"), "assets/a.png");
        assert_eq!(resolve_src("/abs/a.png"), "/abs/a.png");
    }
}
