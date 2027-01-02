//! `$...$` 与 `$$...$$`：解析成自定义 atom 节点，用 RaTeX 画成 canvas；
//! 保存时还原成 TeX 源码。编辑公式请用源码模式（⌘/）。

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};

use nsh_base::rich_editor::{
    extensions::Extension,
    model::{AttrSpec, Node, NodeSpec},
    view::{NodeView, NodeViewCx},
};
use nsh_core::prelude::*;
use serde_json::{Value, json};

static BASE_SIZE: AtomicU32 = AtomicU32::new(18.0f32.to_bits());

/// 块级公式点击后的就地编辑目标：节点位置、TeX 与是否独立成行。
#[derive(Clone, Debug, PartialEq)]
pub struct MathEditTarget {
    pub pos: usize,
    pub tex: String,
    pub display: bool,
}

thread_local! {
    static EDITOR: RefCell<Option<(Signal<Option<MathEditTarget>>, Signal<String>)>> =
        const { RefCell::new(None) };
}

pub fn install_editor(signal: Signal<Option<MathEditTarget>>, draft: Signal<String>) {
    EDITOR.with_borrow_mut(|slot| *slot = Some((signal, draft)));
}

fn open_editor(target: MathEditTarget) {
    EDITOR.with_borrow(|slot| {
        if let Some((signal, draft)) = slot {
            draft.set(target.tex.clone());
            signal.set(Some(target));
        }
    });
}

pub fn set_base_size(size: f32) {
    BASE_SIZE.store(size.to_bits(), Ordering::Relaxed);
}

fn base_size() -> f32 {
    f32::from_bits(BASE_SIZE.load(Ordering::Relaxed))
}

const INLINE: &str = "mathInline";
const BLOCK: &str = "mathBlock";

pub fn extensions() -> Vec<Extension> {
    let inline = Extension::node(INLINE, |_| {
        let mut spec = NodeSpec::default();
        spec.group = Some("inline".into());
        spec.inline = true;
        spec.atom = true;
        spec.selectable = true;
        spec.attrs = vec![("tex".into(), tex_attr())];
        spec
    });
    let block = Extension::node(BLOCK, |_| {
        let mut spec = NodeSpec::default();
        spec.group = Some("block".into());
        spec.atom = true;
        spec.selectable = true;
        spec.attrs = vec![("tex".into(), tex_attr())];
        spec
    });
    vec![inline, block]
}

fn tex_attr() -> AttrSpec {
    let mut attr = AttrSpec::default();
    attr.default = Some(json!(""));
    attr
}

pub struct MathInlineView;
pub struct MathBlockView;

impl NodeView for MathInlineView {
    fn create(&self, cx: &NodeViewCx, _node: &Node) -> AnyElement {
        math_element(cx.node(), false, None)
    }
}

impl NodeView for MathBlockView {
    fn create(&self, cx: &NodeViewCx, _node: &Node) -> AnyElement {
        math_element(cx.node(), true, cx.pos())
    }
}

fn math_element(node: ReadSignal<Node>, display: bool, pos: Option<usize>) -> AnyElement {
    let tex = node
        .get_untracked()
        .attrs()
        .get("tex")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let rendered: AnyElement = if let Some(formula) = crate::math_render::formula(
        &tex,
        display,
        if display {
            base_size() * 1.25
        } else {
            base_size()
        },
    ) {
        formula
    } else {
        let source = if display {
            format!("$${tex}$$")
        } else {
            format!("${tex}$")
        };
        text(source)
            .font_family("SF Mono, ui-monospace, Menlo, monospace")
            .text_size(px(13.0))
            .text_color(move || nsh_base::theme().destructive)
            .into_element()
    };
    if !display {
        return rendered;
    }
    view()
        .w_full()
        .my(px(8.0))
        .items_center()
        .test_id("math-block")
        .cursor_pointer()
        .on_press(move || {
            let Some(pos) = pos else { return };
            let tex = node
                .get_untracked()
                .attrs()
                .get("tex")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            open_editor(MathEditTarget {
                pos,
                tex,
                display: true,
            });
        })
        .child(rendered)
        .into_element()
}

/// 在 Markdown JSON 树上把 TeX 文本与 math 节点互转。
pub fn rewrite_blocks(value: &mut Value, to_node: bool) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "codeBlock" {
        return;
    }
    if to_node
        && kind == "paragraph"
        && let Some(tex) = block_tex(object)
    {
        *value = json!({ "type": BLOCK, "attrs": { "tex": tex } });
        return;
    }
    if !to_node && kind == BLOCK {
        let tex = object
            .get("attrs")
            .and_then(|attrs| attrs.get("tex"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        *value = paragraph(&math_token('B', &tex));
        return;
    }
    if !to_node && kind == INLINE {
        let tex = object
            .get("attrs")
            .and_then(|attrs| attrs.get("tex"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        *value = text_node(&math_token('I', &tex), None);
        return;
    }
    let Some(children) = object.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    if to_node {
        let mut rewritten = Vec::with_capacity(children.len());
        for mut child in std::mem::take(children) {
            if let Some(parts) = split_text(&child) {
                rewritten.extend(parts);
            } else {
                rewrite_blocks(&mut child, true);
                rewritten.push(child);
            }
        }
        *children = rewritten;
    } else {
        for child in children.iter_mut() {
            rewrite_blocks(child, false);
        }
    }
}

fn split_text(value: &Value) -> Option<Vec<Value>> {
    let object = value.as_object()?;
    if object.get("type").and_then(Value::as_str) != Some("text") {
        return None;
    }
    if object
        .get("marks")
        .and_then(Value::as_array)
        .is_some_and(|marks| {
            marks
                .iter()
                .any(|mark| mark.get("type").and_then(Value::as_str) == Some("code"))
        })
    {
        return None;
    }
    let text = object.get("text").and_then(Value::as_str)?;
    let marks = object.get("marks").cloned();
    let mut out = Vec::new();
    let mut rest = 0;
    for (start, end, tex) in inline_math(text) {
        if start > rest {
            out.push(text_node(&text[rest..start], marks.clone()));
        }
        out.push(json!({ "type": INLINE, "attrs": { "tex": tex } }));
        rest = end;
    }
    if rest == 0 {
        return None;
    }
    if rest < text.len() {
        out.push(text_node(&text[rest..], marks));
    }
    Some(out)
}

/// `$...$` 的字节范围与内容；跳过空串、两侧空白和转义的 `\$`。
fn inline_math(text: &str) -> Vec<(usize, usize, String)> {
    let Ok(pattern) = regex::Regex::new(r"\$([^$\n]+?)\$") else {
        return Vec::new();
    };
    pattern
        .captures_iter(text)
        .filter_map(|captures| {
            let whole = captures.get(0)?;
            let tex = captures.get(1)?.as_str();
            if tex.trim() != tex || tex.is_empty() {
                return None;
            }
            if whole.start() > 0 && text.as_bytes()[whole.start() - 1] == b'\\' {
                return None;
            }
            if whole.end() < text.len() && text.as_bytes()[whole.end()] == b'$' {
                return None;
            }
            Some((whole.start(), whole.end(), tex.to_string()))
        })
        .collect()
}

fn block_tex(object: &serde_json::Map<String, Value>) -> Option<String> {
    let content = object.get("content")?.as_array()?;
    if content.len() != 1 {
        return None;
    }
    let text = content[0].get("text")?.as_str()?.trim();
    let tex = text.strip_prefix("$$")?.strip_suffix("$$")?;
    (!tex.trim().is_empty()).then(|| tex.trim().to_string())
}

/// 写盘前把公式占位符换回 $tex$ / $$tex$$。
///
/// 公式不能直接以文本进 MarkdownFormat 序列化：序列化器会把下划线、星号、
/// 反斜杠等当普通文本转义，导致编辑器、PDF 与 Word 导出的公式都损坏。
/// 占位符只含 ASCII 字母数字，序列化不会改它。
pub fn restore_markdown(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find("SOLOMDMATH") {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        match decode_token(rest) {
            Some((kind, tex, consumed)) => {
                if kind == 'B' {
                    out.push_str("$$");
                    out.push_str(&tex);
                    out.push_str("$$");
                } else {
                    out.push('$');
                    out.push_str(&tex);
                    out.push('$');
                }
                rest = &rest[consumed..];
            }
            None => {
                out.push_str("SOLOMDMATH");
                rest = &rest["SOLOMDMATH".len()..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn fnv1a(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c9dc5;
    for byte in bytes {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x01000193);
    }
    hash
}

/// SOLOMDMATH<kind><hash8><hex>Z：hex 是 TeX 的 UTF-8 字节，hash 防误认。
fn math_token(kind: char, tex: &str) -> String {
    let mut hex = String::with_capacity(tex.len() * 2);
    for byte in tex.as_bytes() {
        use std::fmt::Write;
        let _ = write!(hex, "{byte:02x}");
    }
    let hash = fnv1a(tex.as_bytes());
    format!("SOLOMDMATH{kind}{hash:08x}{hex}Z")
}

/// 解析一个占位符，返回（种类，TeX，消耗字节数）；校验失败返回 None。
fn decode_token(text: &str) -> Option<(char, String, usize)> {
    let rest = text.strip_prefix("SOLOMDMATH")?;
    let kind = rest.chars().next()?;
    if kind != 'I' && kind != 'B' {
        return None;
    }
    let rest = &rest[1..];
    if rest.len() < 9 {
        return None;
    }
    let (hash_text, rest) = rest.split_at(8);
    let hash = u32::from_str_radix(hash_text, 16).ok()?;
    let hex_len = rest.find(|c: char| !c.is_ascii_hexdigit())?;
    if rest[hex_len..].chars().next()? != 'Z' {
        return None;
    }
    let hex = &rest[..hex_len];
    if hex.len() % 2 != 0 {
        return None;
    }
    let mut bytes = Vec::with_capacity(hex.len() / 2);
    for pair in hex.as_bytes().chunks(2) {
        let pair = std::str::from_utf8(pair).ok()?;
        bytes.push(u8::from_str_radix(pair, 16).ok()?);
    }
    if fnv1a(&bytes) != hash {
        return None;
    }
    let tex = String::from_utf8(bytes).ok()?;
    let consumed = "SOLOMDMATH".len() + 1 + 8 + hex_len + 1;
    Some((kind, tex, consumed))
}

/// 把粘贴/插入文本里的 LaTeX 分隔符 \(...\)、\[...\] 规整成
/// $...$ / $$...$$，跳过围栏代码与行内代码。
pub fn normalize_latex_delimiters(input: &str) -> String {
    normalize_latex_with_snapshots(input).0
}

/// 同 normalize_latex_delimiters，并给每个改写记录（渲染后文本、原文）对，
/// 供文档保存时把未改动的公式还原成用户原来的分隔符。
pub fn normalize_latex_with_snapshots(input: &str) -> (String, Vec<(String, String)>) {
    if !input.contains("\\[") && !input.contains("\\(") {
        return (input.to_string(), Vec::new());
    }
    let mut out = String::with_capacity(input.len() + 16);
    let mut snapshots = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut in_fence = false;
    let mut fence_char = b'~';
    let mut in_inline_code = false;
    while i < bytes.len() {
        let at_line_start = i == 0 || bytes[i - 1] == b'\n';
        if !in_inline_code && at_line_start {
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j + 3 <= bytes.len()
                && ((bytes[j] == 0x60 && bytes[j + 1] == 0x60 && bytes[j + 2] == 0x60)
                    || (bytes[j] == b'~' && bytes[j + 1] == b'~' && bytes[j + 2] == b'~'))
            {
                let fc = bytes[j];
                if !in_fence {
                    in_fence = true;
                    fence_char = fc;
                } else if fc == fence_char {
                    in_fence = false;
                }
                let line_end = input[i..].find('\n').map_or(bytes.len(), |off| i + off + 1);
                out.push_str(&input[i..line_end]);
                i = line_end;
                continue;
            }
        }
        if !in_fence && bytes[i] == 0x60 {
            in_inline_code = !in_inline_code;
            out.push('\u{60}');
            i += 1;
            continue;
        }
        if !in_fence && !in_inline_code && bytes[i] == b'\\' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'['
                && let Some(rel_end) = input[i + 2..].find("\\]")
            {
                let original = &input[i..i + 2 + rel_end + 2];
                let inner = input[i + 2..i + 2 + rel_end].trim();
                if !inner.is_empty() {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push_str("$$");
                    out.push('\n');
                    out.push_str(inner);
                    out.push('\n');
                    out.push_str("$$");
                    let after = i + 2 + rel_end + 2;
                    if after < bytes.len() && bytes[after] != b'\n' {
                        out.push('\n');
                    }
                    snapshots.push((format!("{}{}{}", "$$", inner, "$$"), original.to_string()));
                    i = after;
                    continue;
                }
            } else if bytes[i + 1] == b'('
                && let Some(rel_end) = input[i + 2..].find("\\)")
            {
                let inner = input[i + 2..i + 2 + rel_end].trim();
                let original = &input[i..i + 2 + rel_end + 2];
                if !inner.is_empty() && !inner.contains('\n') {
                    out.push('$');
                    out.push_str(inner);
                    out.push('$');
                    snapshots.push((format!("{}{}{}", "$", inner, "$"), original.to_string()));
                    i = i + 2 + rel_end + 2;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    (out, snapshots)
}

struct PasteMath;

impl nsh_base::rich_editor::state::PluginSpec for PasteMath {
    fn key(&self) -> nsh_base::rich_editor::state::PluginKey {
        nsh_base::rich_editor::state::PluginKey::new("solomd-paste-math")
    }

    fn transform_pasted_text(
        &self,
        _state: &nsh_base::rich_editor::state::EditorState,
        text: String,
        _plain: bool,
    ) -> String {
        normalize_latex_delimiters(&text)
    }
}

/// 粘贴文本时把 \(...\)、\[...\] 公式分隔符换成数学节点可解析的 $...$。
pub fn plugin() -> std::sync::Arc<dyn nsh_base::rich_editor::state::PluginSpec> {
    std::sync::Arc::new(PasteMath)
}

fn paragraph(text: &str) -> Value {
    json!({ "type": "paragraph", "content": [text_node(text, None)] })
}

fn text_node(text: &str, marks: Option<Value>) -> Value {
    let mut node = json!({ "type": "text", "text": text });
    if let Some(marks) = marks
        && let Some(object) = node.as_object_mut()
    {
        object.insert("marks".into(), marks);
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_base::rich_editor::{
        extensions::ExtensionManager, formats::DocFormat, formats::MarkdownFormat, model::Schema,
    };

    fn schema() -> Schema {
        let mut list = vec![
            nsh_base::rich_editor::extensions::kit::starter_kit(),
            nsh_base::rich_editor::extensions::kit::table_kit(),
            crate::mermaid::extension(),
            crate::toc::extension(),
        ];
        list.extend(super::extensions());
        let manager = ExtensionManager::with_core(list).unwrap();
        manager.schema().clone()
    }

    #[test]
    fn multiline_block_math_becomes_a_math_block() {
        let schema = schema();
        let body = "$$\n\\frac{1}{2}\n$$\n";
        let doc = crate::mermaid::from_markdown(&schema, body).unwrap();
        let json = doc.to_json().to_string();
        assert!(json.contains("mathBlock"), "{json}");
        let back = crate::mermaid::to_markdown(&schema, &doc).unwrap();
        let markdown = MarkdownFormat::default().serialize(&back).unwrap();
        let markdown = restore_markdown(&markdown);
        assert!(markdown.contains("$$"));
        assert!(markdown.contains("frac"));
    }

    #[test]
    fn inline_and_block_math_round_trip() {
        let schema = schema();
        let body = "行内 $x^2$ 公式\n\n$$\\frac{1}{2}$$\n";
        let doc = crate::mermaid::from_markdown(&schema, body).unwrap();
        let json = doc.to_json().to_string();
        assert!(json.contains("mathInline"));
        assert!(json.contains("mathBlock"));
        let back = crate::mermaid::to_markdown(&schema, &doc).unwrap();
        let markdown = MarkdownFormat::default().serialize(&back).unwrap();
        let markdown = restore_markdown(&markdown);
        assert!(markdown.contains("$x^2$"));
        assert!(markdown.contains("$$"));
    }

    #[test]
    fn formulas_keep_tex_escapes_when_saved() {
        let schema = schema();
        let body = "行内 $a_1*b + \\frac{1}{2} + \\sqrt{x}$ 公式\n\n$$\\sum_{i=1}^n i$$\n";
        let doc = crate::mermaid::from_markdown(&schema, body).unwrap();
        let back = crate::mermaid::to_markdown(&schema, &doc).unwrap();
        let markdown = MarkdownFormat::default().serialize(&back).unwrap();
        let markdown = restore_markdown(&markdown);
        assert!(
            markdown.contains("$a_1*b + \\frac{1}{2} + \\sqrt{x}$"),
            "escaped TeX: {markdown:?}"
        );
        assert!(
            markdown.contains("$$\\sum_{i=1}^n i$$"),
            "escaped block TeX: {markdown:?}"
        );
        assert!(!markdown.contains("SOLOMDMATH"));
    }

    #[test]
    fn normalizes_latex_delimiters_outside_code() {
        let input = "inline \\(x^2\\) and\n\\[\n\\frac{1}{2}\n\\]\n\u{60}\\(not math\\)\u{60}\n";
        let (out, snaps) = normalize_latex_with_snapshots(input);
        assert!(out.contains("inline $x^2$ and"), "{out}");
        assert!(out.contains("$$\n\\frac{1}{2}\n$$"), "{out}");
        assert!(out.contains("\\(not math\\)"), "code untouched: {out}");
        assert_eq!(snaps.len(), 2);
        let fenced = "```\n\\(x\\)\n```\n";
        assert_eq!(normalize_latex_delimiters(fenced), fenced);
    }
}
