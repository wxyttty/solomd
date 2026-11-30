//! 当前文档内查找：按文本节点收集匹配位置（UTF-16 偏移），供查找条跳转。

use nsh_base::rich_editor::state::EditorState;

/// 当前文档里 `query` 的匹配范围，按文档顺序。
pub fn matches(state: &EditorState, query: &str, case_sensitive: bool) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let needle = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    let mut out = Vec::new();
    state.doc().descendants(&mut |node, pos, _, _| {
        if let Some(text) = node.text() {
            for (start, end) in find_in(text, &needle, case_sensitive) {
                out.push((pos + start, pos + end));
            }
        }
        true
    });
    out
}

fn find_in(text: &str, needle: &str, case_sensitive: bool) -> Vec<(usize, usize)> {
    let haystack = if case_sensitive {
        text.to_string()
    } else {
        text.to_lowercase()
    };
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(index) = haystack[from..].find(needle) {
        let start = from + index;
        let end = start + needle.len();
        if let (Some(a), Some(b)) = (utf16_at(text, start), utf16_at(text, end)) {
            out.push((a, b));
        }
        from = end.max(start + 1);
    }
    out
}

/// 字节偏移 → UTF-16 偏移；不在字符边界时返回 `None`。
fn utf16_at(text: &str, byte: usize) -> Option<usize> {
    let mut utf16 = 0;
    for (index, ch) in text.char_indices() {
        if index == byte {
            return Some(utf16);
        }
        utf16 += ch.len_utf16();
    }
    (byte == text.len()).then_some(utf16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;

    #[test]
    fn finds_text_across_the_document() {
        let mut doc = Document::new();
        doc.apply_text(None, "# 标题\n\nhello **world**\n\nhello again\n".into())
            .unwrap();
        let found = matches(&doc.session.state(), "hello", false);
        assert_eq!(found.len(), 2);
        let found = matches(&doc.session.state(), "WORLD", false);
        assert_eq!(found.len(), 1);
        assert!(matches(&doc.session.state(), "HELLO", true).is_empty());
    }

    #[test]
    fn utf16_positions_cover_non_bmp_text() {
        let mut doc = Document::new();
        doc.apply_text(None, "😀 你好\n".into()).unwrap();
        let found = matches(&doc.session.state(), "你好", false);
        assert_eq!(found.len(), 1);
        let (from, to) = found[0];
        assert_eq!(to - from, 2);
    }
}
