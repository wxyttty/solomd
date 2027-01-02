//! 富文本视图折叠：标题与 GitHub Callout 块。状态只存于插件，不进文档，
//! 不影响 Markdown 序列化；折叠的块通过 display:none 装饰隐藏。

use std::collections::BTreeMap;
use std::sync::Arc;

use nsh_base::button;
use nsh_base::rich_editor::{
    model::Node,
    state::{
        Decoration, DecorationKind, DecorationSet, EditorState, EditorStateConfig, Plugin,
        PluginKey, PluginSpec, PluginState, Transaction,
    },
    view::{NodeView, NodeViewCx},
};
use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::{Value, json};

pub const KEY: &str = "solomd-fold";
const META: &str = "solomd-fold-toggle";
const HIDE_STYLE: &str = "display: none";
const MARKER_CLASS: &str = "solomd-folded";
const BUTTON_LABEL: &str = "折叠或展开";

#[derive(Clone, Debug, Default)]
pub struct FoldState {
    folded: Vec<usize>,
}

pub fn plugin() -> Plugin {
    Arc::new(Folding)
}

struct Folding;

impl PluginSpec for Folding {
    fn key(&self) -> PluginKey {
        PluginKey::new(KEY)
    }

    fn init_state(&self, _config: &EditorStateConfig, _state: &EditorState) -> Option<PluginState> {
        Some(Arc::new(FoldState::default()))
    }

    fn apply_state(
        &self,
        tr: &Transaction,
        value: &PluginState,
        _old: &EditorState,
        _new: &EditorState,
    ) -> PluginState {
        let mut state = value
            .downcast_ref::<FoldState>()
            .cloned()
            .unwrap_or_default();
        if let Some(target) = tr
            .get_meta(META)
            .and_then(|value| value.get("toggle"))
            .and_then(Value::as_u64)
            .map(|pos| pos as usize)
        {
            if let Some(index) = state.folded.iter().position(|&pos| pos == target) {
                state.folded.remove(index);
            } else {
                state.folded.push(target);
            }
        }
        if tr.transform().doc_changed() {
            let mapping = &tr.transform().mapping;
            for pos in &mut state.folded {
                *pos = mapping.map(*pos, 1);
            }
            state.folded.sort_unstable();
            state.folded.dedup();
        }
        Arc::new(state)
    }

    fn decorations(&self, state: &EditorState) -> Option<DecorationSet> {
        let folded = PluginKey::new(KEY)
            .get_state::<FoldState>(state)
            .map(|state| state.folded.clone())
            .unwrap_or_default();
        let decorations = build(state, &folded);
        (!decorations.is_empty()).then(|| DecorationSet::create(state.doc(), decorations))
    }
}

/// 切换指定块（标题或 Callout 块引用）的折叠状态。
pub fn toggle(session: &nsh_base::rich_editor::view::EditorSession, pos: usize) -> bool {
    let state = session.state();
    let mut tr = state.tr();
    tr.set_meta(META, json!({ "toggle": pos as u64 }));
    tr.set_add_to_history(false);
    session.dispatch(tr).is_ok()
}

fn hide(from: usize, to: usize) -> Decoration {
    let mut attrs = BTreeMap::new();
    attrs.insert("style".into(), Value::from(HIDE_STYLE));
    Decoration::node(from, to, attrs)
}

fn marker(from: usize, to: usize) -> Decoration {
    let mut attrs = BTreeMap::new();
    attrs.insert("class".into(), Value::from(MARKER_CLASS));
    Decoration::node(from, to, attrs)
}

fn block_is_collapsible(node: &Node) -> bool {
    match node.ty().name() {
        "heading" => true,
        "blockquote" => crate::callout::kind_of(&node.text_content()).is_some(),
        _ => false,
    }
}

fn heading_level(node: &Node) -> u8 {
    node.attrs()
        .get("level")
        .and_then(Value::as_u64)
        .unwrap_or(1) as u8
}

fn is_marked(decorations: &[Decoration]) -> bool {
    decorations.iter().any(|decoration| match &decoration.kind {
        DecorationKind::Node { attrs } => attrs
            .get("class")
            .and_then(Value::as_str)
            .is_some_and(|classes| classes.split_whitespace().any(|class| class == MARKER_CLASS)),
        _ => false,
    })
}

fn build(state: &EditorState, folded: &[usize]) -> Vec<Decoration> {
    let doc = state.doc();
    let mut blocks = Vec::new();
    let mut pos = 0usize;
    for index in 0..doc.child_count() {
        let child = doc.child(index);
        let size = child.node_size();
        blocks.push((pos, size, child));
        pos += size;
    }
    let mut out = Vec::new();
    for (index, (start, size, node)) in blocks.clone().into_iter().enumerate() {
        if !block_is_collapsible(&node) {
            continue;
        }
        let is_folded = folded.contains(&start);
        let mut attrs = BTreeMap::new();
        if is_folded {
            attrs.insert("class".into(), Value::from(MARKER_CLASS));
            out.push(Decoration::node(start, start + size, attrs.clone()));
            match node.ty().name() {
                "heading" => {
                    let level = heading_level(&node);
                    for (next_start, next_size, next) in blocks.iter().skip(index + 1) {
                        if next.ty().name() == "heading" && heading_level(next) <= level {
                            break;
                        }
                        out.push(hide(*next_start, *next_start + *next_size));
                    }
                }
                "blockquote" => {
                    let mut child_pos = start + 1;
                    for child_index in 0..node.child_count() {
                        let child = node.child(child_index);
                        let child_size = child.node_size();
                        if child_index > 0 {
                            out.push(hide(child_pos, child_pos + child_size));
                        }
                        child_pos += child_size;
                    }
                }
                _ => {}
            }
        } else if node.ty().name() == "heading" || node.ty().name() == "blockquote" {
            // 未折叠的块也挂一个空标记，让节点视图知道折叠状态已读取。
            out.push(marker(start, start + size));
        }
    }
    out
}

fn fold_button(cx: &NodeViewCx) -> AnyElement {
    let session = cx.session.clone();
    let get_pos = cx.get_pos();
    let decorations = cx.decorations();
    let folded_style = decorations;
    button()
        .px(px(2.0))
        .mr(px(4.0))
        .rounded(px(4.0))
        .hover(|style| style.bg(move || theme().accent))
        .focus_visible(|style| style.bg(move || theme().accent))
        .accessibility_label(BUTTON_LABEL)
        .test_id("fold-toggle")
        .on_press(move || {
            if let Some(pos) = get_pos() {
                toggle(&session, pos);
            }
        })
        .child(
            text(move || {
                if is_marked(&folded_style.get()) {
                    "▸"
                } else {
                    "▾"
                }
            })
            .text_size(px(11.0))
            .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// 标题节点视图：在标题文本前放折叠按钮；标题文本本身保持独立文本节点。
pub struct HeadingView;

impl NodeView for HeadingView {
    fn create(&self, cx: &NodeViewCx, _node: &Node) -> AnyElement {
        let content = cx.take_content().unwrap_or_else(|| view().into_element());
        view()
            .flex_row()
            .items_center()
            .child(fold_button(cx))
            .child(content)
            .into_element()
    }

    fn update(
        &self,
        _node: &Node,
        _decorations: &[Decoration],
    ) -> bool {
        true
    }

    fn editable_content_slot(&self) -> bool {
        true
    }
}

/// 引用节点视图：Callout 块引用在第一段前放折叠按钮，普通引用保持原样。
pub struct BlockquoteView;

impl NodeView for BlockquoteView {
    fn create(&self, cx: &NodeViewCx, node: &Node) -> AnyElement {
        let content = cx.take_content().unwrap_or_else(|| view().into_element());
        if crate::callout::kind_of(&node.text_content()).is_none() {
            return content;
        }
        view()
            .flex_row()
            .items_start()
            .child(fold_button(cx))
            .child(view().flex_1().min_w(px(0.0)).child(content))
            .into_element()
    }

    fn update(
        &self,
        _node: &Node,
        _decorations: &[Decoration],
    ) -> bool {
        true
    }

    fn editable_content_slot(&self) -> bool {
        true
    }
}

pub fn heading_view() -> Arc<dyn NodeView> {
    Arc::new(HeadingView)
}

pub fn blockquote_view() -> Arc<dyn NodeView> {
    Arc::new(BlockquoteView)
}
