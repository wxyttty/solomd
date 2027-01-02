//! 富文本括号自动配对：输入 `(` / `[` / `{` 补全右括号并把光标放到中间；
//! 光标紧贴对应右括号时再输一次右括号直接跳过。引号与 Markdown 标记交给
//! 现有的 typography 与输入规则处理。

use std::sync::Arc;

use nsh_base::rich_editor::state::{
    EditorState, Plugin, PluginKey, PluginSpec, TextSelection, Transaction,
};

pub fn plugin() -> Plugin {
    Arc::new(AutoPair)
}

struct AutoPair;

const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

impl PluginSpec for AutoPair {
    fn key(&self) -> PluginKey {
        PluginKey::new("solomd-autopair")
    }

    fn handle_text_input(
        &self,
        state: &EditorState,
        from: usize,
        to: usize,
        text: &str,
        dispatch: &mut dyn FnMut(Transaction),
    ) -> bool {
        if from != to || !state.selection().empty() {
            return false;
        }
        let mut chars = text.chars();
        let Some(ch) = chars.next() else {
            return false;
        };
        if chars.next().is_some() {
            return false;
        }
        let doc = state.doc();
        let size = doc.content().size();
        let next = if to < size {
            doc.text_between(to, (to + 1).min(size), None, None)
        } else {
            String::new()
        };
        if PAIRS.iter().any(|(_, close)| *close == ch) && next.starts_with(ch) {
            let mut tr = state.tr();
            tr.set_selection(TextSelection::create(doc, to + 1, None));
            dispatch(tr);
            return true;
        }
        let Some((_, close)) = PAIRS.iter().find(|(open, _)| *open == ch) else {
            return false;
        };
        if next.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            return false;
        }
        let mut tr = state.tr();
        tr.insert_text(&format!("{ch}{close}"), Some(from), Some(to));
        let selection = {
            let doc = &tr.transform().doc;
            TextSelection::create(doc, from + ch.len_utf16(), None)
        };
        tr.set_selection(selection);
        dispatch(tr);
        true
    }
}
