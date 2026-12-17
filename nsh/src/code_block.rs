//! 代码块 NodeView：保留可编辑内容槽，加语言标签与复制按钮。

use nsh_base::rich_editor::{
    model::Node,
    view::{NodeView, NodeViewCx},
};
use nsh_base::button;
use nsh_base::theme;
use nsh_core::prelude::*;

pub struct CodeBlockView;

impl NodeView for CodeBlockView {
    fn create(&self, cx: &NodeViewCx, _node: &Node) -> AnyElement {
        let node = cx.node();
        let content = cx.take_content().unwrap_or_else(|| view().into_element());
        view()
            .w_full()
            .my(px(10.0))
            .rounded(px(10.0))
            .overflow_hidden()
            .border(px(1.0))
            .border_color(move || theme().border)
            .bg(move || theme().muted)
            .child(
                view()
                    .h(px(28.0))
                    .px(px(12.0))
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .border_b(px(1.0))
                    .border_color(move || theme().border)
                    .child(
                        text(move || language(&node.get()))
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(copy_button(node)),
            )
            .child(view().px(px(14.0)).py(px(10.0)).child(content))
            .into_element()
    }

    fn update(
        &self,
        _node: &Node,
        _decorations: &[nsh_base::rich_editor::state::Decoration],
    ) -> bool {
        true
    }

    fn editable_content_slot(&self) -> bool {
        true
    }
}

fn language(node: &Node) -> String {
    node.attrs()
        .get("language")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("代码")
        .to_string()
}

fn copy_button(node: ReadSignal<Node>) -> impl IntoElement {
    button()
        .test_id("code-copy")
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .hover(|style| style.bg(move || theme().accent))
        .focus_visible(|style| style.bg(move || theme().accent))
        .on_press(move || {
            let code = node.get_untracked().text_content();
            spawn(async move {
                let _ = nsh_core::element::set_clipboard_text(code).await;
            });
        })
        .child(
            text("复制")
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground),
        )
}
