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

impl NodeView for ImageView {
    fn create(&self, _cx: &NodeViewCx, node: &Node) -> AnyElement {
        let src = node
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
        if src.is_empty() {
            return text(alt)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground)
                .into_element();
        }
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
