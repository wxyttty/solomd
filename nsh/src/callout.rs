//! GitHub Callouts：`> [!NOTE]` 等块引用的类名装饰。
//!
//! 不改文档模型：块引用里保留 `[!TYPE]` 原文，这里给含标记的顶层块引用挂
//! 彩色底色类，类型文案由原文自己显示；写盘时 `restore_html` 把转义换回。

use std::sync::Arc;

use nsh_base::rich_editor::{
    model::Node,
    state::{Decoration, DecorationSet, EditorState, Plugin, PluginKey, PluginSpec},
};
use serde_json::Value;

/// 注册进每个编辑器状态的插件。
pub fn plugin() -> Plugin {
    Arc::new(Callout)
}

/// 块引用首行的 Callout 类型。
pub fn kind_of(text: &str) -> Option<&'static str> {
    let rest = text.trim_start().strip_prefix("[!")?;
    let end = rest.find(']')?;
    match &rest[..end] {
        "NOTE" => Some("NOTE"),
        "TIP" => Some("TIP"),
        "IMPORTANT" => Some("IMPORTANT"),
        "WARNING" => Some("WARNING"),
        "CAUTION" => Some("CAUTION"),
        _ => None,
    }
}

/// 每种 Callout 的 Tailwind 底色类。
fn class_for(kind: &str) -> &'static str {
    match kind {
        "NOTE" => "bg-blue-500/10",
        "TIP" => "bg-emerald-500/10",
        "IMPORTANT" => "bg-purple-500/10",
        "WARNING" => "bg-amber-500/10",
        _ => "bg-red-500/10",
    }
}

/// 当前文档里 Callout 块引用的节点装饰。测试与插件共用。
pub fn decorations_for(state: &EditorState) -> Vec<Decoration> {
    let mut out = Vec::new();
    let doc: &Node = state.doc();
    let mut pos = 0usize;
    for index in 0..doc.child_count() {
        let child = doc.child(index);
        let size = child.node_size();
        if child.ty().name() == "blockquote"
            && let Some(kind) = kind_of(&child.text_content())
        {
            let mut attrs = std::collections::BTreeMap::new();
            attrs.insert("class".into(), Value::from(class_for(kind)));
            out.push(Decoration::node(pos, pos + size, attrs));
        }
        pos += size;
    }
    out
}

struct Callout;

impl PluginSpec for Callout {
    fn key(&self) -> PluginKey {
        PluginKey::new("solomd-callout")
    }

    fn decorations(&self, state: &EditorState) -> Option<DecorationSet> {
        let decorations = decorations_for(state);
        (!decorations.is_empty()).then(|| DecorationSet::create(state.doc(), decorations))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_each_callout_kind() {
        for kind in ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"] {
            assert_eq!(kind_of(&format!("[!{kind}]\nbody")), Some(kind));
        }
        assert_eq!(kind_of("plain quote"), None);
        assert_eq!(kind_of("[!UNKNOWN]"), None);
    }
}
