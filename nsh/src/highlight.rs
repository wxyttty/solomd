//! 代码块语法高亮：用 syntect 计算 RichEditor 的行内 decorations。
//!
//! RichEditor 的代码块是普通文本节点，不能挂 NodeView；这里在文档变化时扫一遍
//! 代码块，把 token 颜色变成 inline decoration 的 Tailwind 类。

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

use nsh_base::rich_editor::{
    model::Node,
    state::{Decoration, DecorationSet, EditorState, Plugin, PluginKey, PluginSpec},
};
use serde_json::Value;
use syntect::{
    easy::HighlightLines,
    highlighting::{FontStyle, Style, Theme, ThemeSet},
    parsing::SyntaxSet,
};

struct CodeHighlight;

/// 注册进每个编辑器状态的插件。
pub fn plugin() -> Plugin {
    Arc::new(CodeHighlight)
}

impl PluginSpec for CodeHighlight {
    fn key(&self) -> PluginKey {
        PluginKey::new("solomd-code-highlight")
    }

    fn decorations(&self, state: &EditorState) -> Option<DecorationSet> {
        let decorations = decorations_for(state, nsh_core::element::dark());
        (!decorations.is_empty()).then(|| DecorationSet::create(state.doc(), decorations))
    }
}

/// 当前文档里所有代码块的 token decorations。测试与插件共用。
pub fn decorations_for(state: &EditorState, dark: bool) -> Vec<Decoration> {
    let mut out = Vec::new();
    state.doc().descendants(&mut |node, pos, _, _| {
        if node.ty().name() == "codeBlock" {
            highlight_block(node, pos, dark, &mut out);
        }
        true
    });
    out
}

/// 一个 token 的颜色类，相对代码块内容起点的 UTF-16 偏移。
type Token = (usize, usize, BTreeMap<String, Value>);

thread_local! {
    /// 按内容缓存高亮结果：编辑正文时不必重新解析没变的代码块。
    static BLOCK_CACHE: RefCell<HashMap<(String, String, bool), Arc<Vec<Token>>>> =
        RefCell::new(HashMap::new());
}

/// 缓存上限：超出的代码块不再缓存，避免大文档无限累积。
const CACHE_LIMIT: usize = 64;

fn highlight_block(node: &Node, pos: usize, dark: bool, out: &mut Vec<Decoration>) {
    let language = node
        .attrs()
        .get("language")
        .and_then(Value::as_str)
        .unwrap_or("");
    if language.is_empty() {
        return;
    }
    let syntax_set = syntax_set();
    if syntax_set.find_syntax_by_token(language).is_none() {
        return;
    }
    let text = node.text_content();
    if text.is_empty() {
        return;
    }
    let key = (language.to_string(), text.clone(), dark);
    let cached = BLOCK_CACHE.with_borrow(|cache| cache.get(&key).cloned());
    let tokens = match cached {
        Some(tokens) => tokens,
        None => {
            let tokens = Arc::new(highlight_tokens(language, &text, dark, syntax_set));
            BLOCK_CACHE.with_borrow_mut(|cache| {
                if cache.len() >= CACHE_LIMIT {
                    cache.clear();
                }
                cache.insert(key, tokens.clone());
            });
            tokens
        }
    };
    let base = pos + 1;
    for (from, to, attrs) in tokens.iter() {
        out.push(Decoration::inline(base + from, base + to, attrs.clone()));
    }
}

fn highlight_tokens(
    language: &str,
    text: &str,
    dark: bool,
    syntax_set: &SyntaxSet,
) -> Vec<Token> {
    let Some(syntax) = syntax_set.find_syntax_by_token(language) else {
        return Vec::new();
    };
    let theme = theme(dark);
    let mut highlighter = HighlightLines::new(syntax, theme);
    let mut tokens = Vec::new();
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let Ok(ranges) = highlighter.highlight_line(line, syntax_set) else {
            offset += line.encode_utf16().count();
            continue;
        };
        let mut column = 0usize;
        for (style, piece) in ranges {
            let len = piece.encode_utf16().count();
            if len == 0 {
                continue;
            }
            if let Some(class) = class_for(style) {
                let mut attrs = BTreeMap::new();
                attrs.insert("class".into(), Value::String(class));
                tokens.push((offset + column, offset + column + len, attrs));
            }
            column += len;
        }
        offset += line.encode_utf16().count();
    }
    tokens
}

fn class_for(style: Style) -> Option<String> {
    let color = style.foreground;
    if color.a == 0 {
        return None;
    }
    let mut classes = vec![format!(
        "text-[#{:02x}{:02x}{:02x}]",
        color.r, color.g, color.b
    )];
    if style.font_style.contains(FontStyle::BOLD) {
        classes.push("font-bold".into());
    }
    if style.font_style.contains(FontStyle::ITALIC) {
        classes.push("italic".into());
    }
    if style.font_style.contains(FontStyle::UNDERLINE) {
        classes.push("underline".into());
    }
    Some(classes.join(" "))
}

fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme(dark: bool) -> &'static Theme {
    static THEMES: OnceLock<ThemeSet> = OnceLock::new();
    let themes = THEMES.get_or_init(ThemeSet::load_defaults);
    let name = if dark {
        "base16-ocean.dark"
    } else {
        "InspiredGitHub"
    };
    themes
        .themes
        .get(name)
        .or_else(|| themes.themes.values().next())
        .expect("syntect ships themes")
}

/// 一段 Markdown 里代码块的颜色数量，供测试断言高亮真的生效。
#[cfg(test)]
pub fn color_classes(decorations: &[Decoration]) -> Vec<String> {
    decorations
        .iter()
        .filter_map(|d| match &d.kind {
            nsh_base::rich_editor::state::DecorationKind::Inline { attrs, .. } => attrs
                .get("class")
                .and_then(Value::as_str)
                .map(str::to_owned),
            _ => None,
        })
        .filter(|class| class.starts_with("text-[#"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Document, split_front_matter};

    #[test]
    fn rust_code_block_gets_token_colors() {
        let mut doc = Document::new();
        doc.apply_text(None, "```rust\nfn main() { let x = 1; }\n```\n".into())
            .unwrap();
        let decorations = decorations_for(&doc.session.state(), true);
        assert!(!decorations.is_empty());
        let colors = color_classes(&decorations);
        assert!(colors.iter().any(|c| c != "text-[#000000]"));
    }

    #[test]
    fn plain_code_block_has_no_colors() {
        let mut doc = Document::new();
        doc.apply_text(None, "```\nplain text\n```\n".into())
            .unwrap();
        let decorations = decorations_for(&doc.session.state(), true);
        assert!(decorations.is_empty());
    }

    #[test]
    fn front_matter_helper_still_public() {
        let (fm, body) = split_front_matter("---\na: 1\n---\nbody\n");
        assert!(fm.starts_with("---"));
        assert!(body.starts_with("body"));
    }
}
