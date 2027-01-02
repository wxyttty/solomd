//! 单文档模型：磁盘 Markdown、front matter、换行符与 RichEditor 会话。
//!
//! 富文本文档与源码之间只在接口处转换：读盘 -> 切 front matter -> Markdown
//! 解析为文档；保存时反向序列化并原样带回 front matter 与换行符。

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nsh_base::rich_editor::{
    commands::CommandRegistry,
    extensions::{
        ExtensionManager, kit, markdown::markdown,
        search::{self, SearchOptions, SearchQuery},
    },
    formats::{DocFormat, MarkdownFormat},
    model::{Fragment, Schema, Slice},
    state::{EditorState, EditorStateConfig, Plugin, TextSelection},
    view::EditorSession,
};

/// 一次查找的条件：查询、大小写、正则、整词、替换词与可选范围。
pub struct SearchSpec<'a> {
    pub query: &'a str,
    pub case_sensitive: bool,
    pub regex: bool,
    pub whole_word: bool,
    pub replace: &'a str,
    pub range: Option<(usize, usize)>,
}

/// 摘出 mdast 确认的 HTML 节点原文与引用式链接定义行。
///
/// NSH 解析把 HTML 当普通文本，序列化会给它加转义反斜杠；`[id]: url` 定义则
/// 整行丢弃。这里只记录，不改正文：写盘时把转义形式换回原文、把定义附在文末。
fn preserve_unsupported(body: &str) -> (Vec<String>, Vec<String>) {
    use markdown::mdast::Node as Mdast;

    fn first_text(node: &Mdast) -> Option<&str> {
        match node {
            Mdast::Text(text) => Some(text.value.as_str()),
            _ => node.children()?.iter().find_map(first_text),
        }
    }

    /// GitHub Callout 的首行标记：`> [!NOTE]` 之类。
    fn callout_marker(node: &Mdast) -> Option<String> {
        let Mdast::Blockquote(_) = node else {
            return None;
        };
        let first = node.children()?.first()?;
        let text = first_text(first)?;
        let rest = text.strip_prefix("[!")?;
        let end = rest.find(']')?;
        let kind = &rest[..end];
        matches!(kind, "NOTE" | "TIP" | "IMPORTANT" | "WARNING" | "CAUTION")
            .then(|| format!("[!{kind}]"))
    }

    fn collect(node: &Mdast, body: &str, htmls: &mut Vec<String>, defs: &mut Vec<String>) {
        if let Some(marker) = callout_marker(node) {
            htmls.push(marker);
        }
        match node {
            Mdast::Html(html) => {
                let raw = html
                    .position
                    .as_ref()
                    .and_then(|pos| body.get(pos.start.offset..pos.end.offset))
                    .map(str::to_string)
                    .unwrap_or_else(|| html.value.clone());
                htmls.push(raw);
            }
            Mdast::Definition(def) => {
                if let Some(pos) = &def.position
                    && let Some(raw) = body.get(pos.start.offset..pos.end.offset)
                {
                    defs.push(raw.trim_end().to_string());
                }
            }
            _ => {}
        }
        if let Some(children) = node.children() {
            for child in children {
                collect(child, body, htmls, defs);
            }
        }
    }

    let Ok(tree) = markdown::to_mdast(body, &markdown::ParseOptions::gfm()) else {
        return (Vec::new(), Vec::new());
    };
    let mut htmls = Vec::new();
    let mut defs = Vec::new();
    collect(&tree, body, &mut htmls, &mut defs);
    (htmls, defs)
}

/// 把序列化时被加上转义反斜杠的 HTML 原文换回来；每个字符前的反斜杠可有可无。
fn restore_html(body: &str, htmls: &[String]) -> String {
    let mut out = body.to_string();
    for raw in htmls {
        let pattern: String = raw
            .chars()
            .map(|c| format!(r"\\?{}", regex::escape(&c.to_string())))
            .collect();
        if let Ok(re) = regex::Regex::new(&pattern) {
            out = re
                .replace_all(&out, |_: &regex::Captures| raw.as_str())
                .into_owned();
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DiskStamp {
    modified: std::time::SystemTime,
    len: u64,
}

/// 比较磁盘内容与内存内容前统一 BOM 与换行符，避免只差换行就判定为脏。
fn comparable(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
}

fn disk_stamp(path: &Path) -> Option<DiskStamp> {
    let meta = fs::metadata(path).ok()?;
    Some(DiskStamp {
        modified: meta.modified().ok()?,
        len: meta.len(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eol {
    Lf,
    Crlf,
}

impl Eol {
    fn detect(text: &str) -> Self {
        let crlf = text.matches("\r\n").count();
        let lf = text.matches('\n').count();
        if crlf > 0 && crlf * 2 >= lf {
            Self::Crlf
        } else {
            Self::Lf
        }
    }

    fn normalize(self, text: &str) -> String {
        let lf = text.replace("\r\n", "\n").replace('\r', "\n");
        match self {
            Self::Lf => lf,
            Self::Crlf => lf.replace('\n', "\r\n"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub words: usize,
    pub chars: usize,
    pub lines: usize,
    pub minutes: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutlineItem {
    /// 文档位置（标题节点后一个位置），用来放光标。
    pub pos: usize,
    pub level: u8,
    pub text: String,
}

pub struct Document {
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub session: EditorSession,
    /// 源码模式下的整份源码；保存时优先于富文本序列化。
    source_override: Option<String>,
    /// front matter 原文（含上下 `---`，不含结尾换行）。
    front_matter: String,
    /// 原始正文里的 HTML 节点原文；序列化时转义了 `<` 等字符，写盘时换回。
    html_snapshots: Vec<String>,
    /// 被规整成 `$...$` / `$$...$$` 的 `\(...\)` / `\[...\]` 原文对，
    /// 写盘时未改动的公式还原成用户原来的分隔符。
    latex_delims: Vec<(String, String)>,
    /// 原样保留的引用式链接定义行（写盘时附在正文后）。
    link_defs: Vec<String>,
    eol: Eol,
    /// 磁盘文件的原编码：默认 UTF-8；打开 GBK 等文件时保留原编码写回。
    encoding: &'static encoding_rs::Encoding,
    disk_stamp: Option<DiskStamp>,
    schema: Schema,
    plugins: Vec<Plugin>,
    commands: Arc<CommandRegistry>,
}

impl Document {
    pub fn new() -> Self {
        let mut extensions = vec![
            // NSH 0.12 默认把图片当块节点；保持 0.11 的行内图片，避免打开旧文档时拆段或丢链接。
            kit::starter_kit().configure(serde_json::json!({ "image": { "inline": true } })),
            kit::table_kit().configure(serde_json::json!({ "table": { "fullWidth": true } })),
            crate::mermaid::extension(),
            crate::toc::extension(),
            crate::ai_review::extension(),
        ];
        extensions.extend(crate::math_nodes::extensions());
        extensions.extend(crate::footnote::extensions());
        let manager = ExtensionManager::with_core(extensions).expect("starter kit");
        let schema = manager.schema().clone();
        let mut plugins = manager.plugins();
        plugins.insert(0, crate::rich_autopair::plugin());
        plugins.push(crate::rich_fold::plugin());
        plugins.push(crate::highlight::plugin());
        plugins.push(crate::callout::plugin());
        plugins.push(crate::math_nodes::plugin());
        plugins.push(search::search(SearchOptions::default()));
        let mut commands = (**manager.commands()).clone();
        search::register_commands(&mut commands);
        let commands = Arc::new(commands);
        let mut doc = Self {
            path: None,
            dirty: false,
            session: EditorSession::new(
                empty_state(&schema, &plugins),
                crate::mermaid::node_views()
                    .with("heading", crate::rich_fold::heading_view())
                    .with("blockquote", crate::rich_fold::blockquote_view())
                    .with("toc", Arc::new(crate::toc::TocView))
                    .with("mathInline", Arc::new(crate::math_nodes::MathInlineView))
                    .with("mathBlock", Arc::new(crate::math_nodes::MathBlockView))
                    .with("footnoteRef", Arc::new(crate::footnote::RefView))
                    .with("footnoteDef", Arc::new(crate::footnote::DefView))
                    .with("codeBlock", Arc::new(crate::code_block::CodeBlockView))
                    .with("image", Arc::new(crate::image_view::ImageView))
                    .with("aiReview", Arc::new(crate::ai_review::AiReviewView)),
            ),
            source_override: None,
            front_matter: String::new(),
            html_snapshots: Vec::new(),
            latex_delims: Vec::new(),
            link_defs: Vec::new(),
            eol: Eol::Lf,
            encoding: encoding_rs::UTF_8,
            disk_stamp: None,
            schema,
            plugins,
            commands,
        };
        doc.reset_text(None, String::new()).ok();
        doc
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let mut doc = Self::new();
        doc.open_path(path)?;
        Ok(doc)
    }

    /// 构建只读预览文档：与正式文档同路径上下文，但只用于渲染。
    pub fn preview(path: Option<PathBuf>, raw: String) -> Result<Self, String> {
        let mut doc = Self::new();
        doc.apply_text(path, raw)?;
        Ok(doc)
    }

    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        let bytes = fs::read(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
        let (encoding, raw) = decode_bytes(&bytes);
        self.apply_text(Some(path.to_path_buf()), raw)?;
        self.encoding = encoding;
        self.disk_stamp = disk_stamp(path);
        Ok(())
    }

    /// 用一份新的 Markdown 文本替换当前文档；`path` 为 `None` 表示未命名文档。
    pub fn apply_text(&mut self, path: Option<PathBuf>, raw: String) -> Result<(), String> {
        let eol = Eol::detect(&raw);
        let text = strip_bom(&eol.normalize(&raw));
        let (front_matter, body) = split_front_matter(&text);
        let (body, latex_delims) = crate::math_nodes::normalize_latex_with_snapshots(&body);
        let (html_snapshots, link_defs) = preserve_unsupported(&body);
        let body = absolutize_image_paths(&body, path.as_deref().and_then(Path::parent));
        let state = self.build_state(&body)?;
        self.session.update_state(state);
        self.path = path;
        self.front_matter = front_matter;
        self.html_snapshots = html_snapshots;
        self.latex_delims = latex_delims;
        self.link_defs = link_defs;
        self.eol = eol;
        self.encoding = encoding_rs::UTF_8;
        self.source_override = None;
        self.dirty = false;
        if self.path.is_none() {
            self.disk_stamp = None;
        }
        Ok(())
    }

    /// 用崩溃恢复草稿替换当前内容并标记为未保存；磁盘文件还在时保留它的
    /// 版本戳，后续保存仍能发现外部修改。
    pub fn restore_draft(path: Option<PathBuf>, raw: String) -> Result<Self, String> {
        let mut doc = Self::new();
        let on_disk = path.as_deref().filter(|p| p.is_file());
        if let Some(p) = on_disk
            && doc.open_path(p).is_err()
        {
            doc.apply_text(None, raw)?;
            doc.dirty = true;
            return Ok(doc);
        }
        let encoding = doc.encoding;
        doc.apply_text(on_disk.map(Path::to_path_buf), raw)?;
        doc.encoding = encoding;
        doc.dirty = true;
        Ok(doc)
    }

    /// 源码模式写回：整份源码（含 front matter）重新解析。
    pub fn apply_source(&mut self, source: &str) -> Result<(), String> {
        let eol = Eol::detect(source);
        let text = strip_bom(&eol.normalize(source));
        let (front_matter, body) = split_front_matter(&text);
        let (body, latex_delims) = crate::math_nodes::normalize_latex_with_snapshots(&body);
        let (html_snapshots, link_defs) = preserve_unsupported(&body);
        let body = absolutize_image_paths(&body, self.path.as_deref().and_then(Path::parent));
        let state = self.build_state(&body)?;
        self.session.update_state(state);
        self.front_matter = front_matter;
        self.html_snapshots = html_snapshots;
        self.latex_delims = latex_delims;
        self.link_defs = link_defs;
        self.eol = eol;
        self.source_override = None;
        self.dirty = true;
        Ok(())
    }

    /// 进入源码模式：把当前富文本序列化为整份源码，之后的保存直接写它。
    pub fn begin_source(&mut self) -> Result<String, String> {
        let text = self.current_markdown()?;
        self.source_override = Some(text.clone());
        Ok(text)
    }

    /// 源码模式下的编辑：只更新待保存文本，不在每次按键时重解析。
    pub fn set_source(&mut self, text: String) {
        self.source_override = Some(text);
        self.dirty = true;
    }

    /// 离开源码模式：把源码解析回富文本；解析失败时保留源码并报错。
    pub fn end_source(&mut self) -> Result<(), String> {
        let Some(source) = self.source_override.clone() else {
            return Ok(());
        };
        self.apply_source(&source)
    }

    pub fn reset_text(&mut self, path: Option<PathBuf>, raw: String) -> Result<(), String> {
        self.apply_text(path, raw)
    }

    fn build_state(&self, body: &str) -> Result<EditorState, String> {
        let (body, footnotes) = crate::footnote::protect(body);
        let parsed = crate::mermaid::from_markdown(&self.schema, &body)?;
        let parsed = crate::footnote::attach(&self.schema, parsed, &footnotes)?;
        let mut plugins = markdown(Default::default());
        plugins.extend(self.plugins.iter().cloned());
        EditorState::create(
            EditorStateConfig::new(self.schema.clone())
                .doc(parsed)
                .plugins(plugins),
        )
        .map_err(|e| format!("编辑器状态创建失败：{e}"))
    }

    /// 当前文档对应的完整文件内容（front matter + 正文，原换行符）。
    pub fn current_markdown(&self) -> Result<String, String> {
        if let Some(source) = &self.source_override {
            return Ok(source.clone());
        }
        let body = MarkdownFormat::default()
            .serialize(&crate::mermaid::to_markdown(
                &self.schema,
                self.session.state().doc(),
            )?)
            .map_err(|e| format!("Markdown 序列化失败：{e}"))?;
        let body = crate::toc::restore_marker(&body);
        let body = crate::footnote::restore_markdown(&body);
        let body = crate::math_nodes::restore_markdown(&body);
        let mut body = restore_html(&body, &self.html_snapshots);
        for (converted, original) in &self.latex_delims {
            body = body.replace(converted, original);
        }
        let body = match self.path.as_deref().and_then(Path::parent) {
            Some(dir) => relativize_image_paths(&body, dir),
            None => body,
        };
        let mut out = String::new();
        if !self.front_matter.is_empty() {
            out.push_str(&self.front_matter);
            out.push('\n');
        }
        out.push_str(&body);
        if !self.link_defs.is_empty() {
            if !out.is_empty() && !out.ends_with("\n\n") {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push('\n');
            }
            for def in &self.link_defs {
                out.push_str(def);
                out.push('\n');
            }
        }
        if !out.ends_with('\n') {
            out.push('\n');
        }
        Ok(self.eol.normalize(&out))
    }

    /// 保存到当前路径；没有路径时返回错误，由调用方走“另存为”。
    pub fn save(&mut self) -> Result<PathBuf, String> {
        let Some(path) = self.path.clone() else {
            return Err("未命名文档".into());
        };
        self.save_as(&path)?;
        Ok(path)
    }

    pub fn save_as(&mut self, path: &Path) -> Result<(), String> {
        if self.path.as_deref() == Some(path) && self.disk_changed() {
            return Err("文件已在磁盘修改；请另存为或重新载入".into());
        }
        let text = self.current_markdown()?;
        let bytes = encode_text(&text, self.encoding)?;
        atomic_write(path, &bytes)
            .map_err(|e| format!("保存 {} 失败：{e}", path.display()))?;
        self.path = Some(path.to_path_buf());
        self.disk_stamp = disk_stamp(path);
        self.dirty = false;
        Ok(())
    }

    /// 明确覆盖磁盘：跳过版本校验，用于用户在冲突提示里选择“覆盖”。
    pub fn save_overwrite(&mut self) -> Result<PathBuf, String> {
        let Some(path) = self.path.clone() else {
            return Err("未命名文档".into());
        };
        self.disk_stamp = None;
        self.save_as(&path)?;
        Ok(path)
    }

    /// 磁盘版本是否已不同于上次读取/保存的版本。
    pub fn eol(&self) -> Eol {
        self.eol
    }

    /// 切换行尾符：富文本在序列化时统一换行，源码模式则同步已缓存的源码。
    pub fn encoding_name(&self) -> &'static str {
        self.encoding.name()
    }

    /// 切换保存编码：不改编辑期内存文本，下一次保存按新编码写盘。
    pub fn set_encoding(&mut self, encoding: &'static encoding_rs::Encoding) {
        if self.encoding.name() == encoding.name() {
            return;
        }
        self.encoding = encoding;
        self.dirty = true;
    }

    pub fn set_eol(&mut self, eol: Eol) {
        if self.eol == eol {
            return;
        }
        self.eol = eol;
        if let Some(source) = &mut self.source_override {
            *source = eol.normalize(source);
        }
        self.dirty = true;
    }

    pub fn disk_changed(&self) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        match (self.disk_stamp, disk_stamp(path)) {
            (Some(known), Some(current)) => known != current,
            (Some(_), None) => true,
            _ => false,
        }
    }

    pub fn word_stats(&self) -> Stats {
        let state = self.session.state();
        let doc = state.doc();
        let text = doc.text_between(0, doc.content().size(), Some(" "), Some("\n"));
        let chars = text.chars().filter(|c| !c.is_whitespace()).count();
        let words = count_words(&text);
        let minutes = words.div_ceil(300).max(if words == 0 { 0 } else { 1 });
        let lines = text.matches('\n').count() + 1;
        Stats {
            words,
            chars,
            lines,
            minutes,
        }
    }

    pub fn outline(&self) -> Vec<OutlineItem> {
        let state = self.session.state();
        let doc = state.doc();
        let mut out = Vec::new();
        let mut pos = 1usize;
        for i in 0..doc.child_count() {
            let child = doc.child(i);
            if child.ty().name() == "heading" {
                let level = child
                    .attrs()
                    .get("level")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(1)
                    .clamp(1, 6) as u8;
                out.push(OutlineItem {
                    pos,
                    level,
                    text: child.text_content().trim().to_string(),
                });
            }
            pos += child.node_size();
        }
        out
    }

    /// 图片落盘目录：命名文档用同目录 `assets/`，未命名文档用 `~/Documents/SoloMD/assets/`。
    pub fn assets_dir(&self) -> PathBuf {
        match self.path.as_deref().and_then(Path::parent) {
            Some(dir) => dir.join("assets"),
            None => dirs::document_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("SoloMD")
                .join("assets"),
        }
    }

    /// 修改指定位置节点的单个属性，用于公式与 Mermaid 的就地编辑。
    pub fn set_node_attr(
        &mut self,
        pos: usize,
        attr: &str,
        value: serde_json::Value,
    ) -> Result<(), String> {
        let state = self.session.state();
        let mut tr = state.tr();
        tr.set_node_attribute(pos, attr, value)
            .map_err(|e| format!("更新节点失败：{e}"))?;
        self.session
            .dispatch(tr)
            .map_err(|e| format!("更新节点失败：{e}"))?;
        self.dirty = true;
        Ok(())
    }

    /// 在当前选区插入一张图片；`src` 可以是绝对路径，保存时会转回相对路径。
    pub fn insert_image(&mut self, src: &str, alt: &str) -> Result<(), String> {
        let command = self
            .commands
            .make(
                "setImage",
                &serde_json::json!({ "src": src, "alt": alt }),
                &self.schema,
            )
            .map_err(|e| format!("插入图片失败：{e}"))?;
        if !self.session.run(&command) {
            return Err("当前光标位置不能插入图片".into());
        }
        self.dirty = true;
        Ok(())
    }

    /// 修复中文括号紧贴 `**` 导致 CommonMark 不识别加粗的写法：
    /// `**（重点）**` → `（**重点**）`，返回修复处数。
    pub fn repair_cjk_emphasis(&mut self) -> Result<usize, String> {
        let source = self.current_markdown()?;
        // 未解析的 `**` 在序列化时会被转义成 `\*\*`；两种写法都要认。
        let escaped =
            regex::Regex::new(r"\\\*\\\*([（「『【《〈“‘])([^*\n]+?)([）」』】》〉”’])\\\*\\\*")
                .map_err(|e| format!("正则编译失败：{e}"))?;
        let raw = regex::Regex::new(r"\*\*([（「『【《〈“‘])([^*\n]+?)([）」』】》〉”’])\*\*")
            .map_err(|e| format!("正则编译失败：{e}"))?;
        let mut fixed = source.clone();
        let mut count = 0;
        let replaced = escaped.replace_all(&fixed, "$1**$2**$3").into_owned();
        if replaced != fixed {
            count += escaped.find_iter(&fixed).count();
            fixed = replaced;
        }
        let replaced = raw.replace_all(&fixed, "$1**$2**$3").into_owned();
        if replaced != fixed {
            count += raw.find_iter(&fixed).count();
            fixed = replaced;
        }
        if count == 0 {
            return Ok(0);
        }
        let path = self.path.clone();
        self.apply_text(path, fixed)?;
        self.dirty = true;
        Ok(count)
    }

    /// 纯文本替换 `from..to`；查找替换用，避免把替换词当 Markdown 解析。
    pub fn replace_plain(&mut self, from: usize, to: usize, text: &str) -> Result<(), String> {
        let state = self.session.state();
        let max = state.doc().content().size();
        let from = from.min(max);
        let to = to.min(max).max(from);
        let mut tr = state.tr();
        tr.set_selection(TextSelection::create(state.doc(), from, Some(to)));
        self.session
            .dispatch(tr)
            .map_err(|e| format!("定位替换范围失败：{e}"))?;
        if !self.session.paste_text(text) {
            return Err("替换失败".into());
        }
        self.dirty = true;
        Ok(())
    }

    /// 当前选区的纯文本与 Markdown（富文本剪贴板与复制 Markdown 用）。
    fn selection_parts(&self) -> Option<(String, String)> {
        let state = self.session.state();
        let selection = state.selection();
        if selection.empty() {
            return None;
        }
        let (from, to) = (selection.from(), selection.to());
        let plain = state
            .doc()
            .text_between(from, to, Some("\n"), Some("\n"));
        let slice = state.doc().slice(from, to, false).ok()?;
        let doc = match self
            .schema
            .top_node_type()
            .create(None, slice.content, Vec::new())
        {
            Ok(doc) => doc,
            Err(_) => return None,
        };
        let markdown = MarkdownFormat::default().serialize(&doc).ok()?;
        let markdown = crate::math_nodes::restore_markdown(&markdown);
        Some((plain, markdown))
    }

    /// 当前选区的纯文本与 HTML 片段（富文本剪贴板用）；无选区返回 None。
    pub fn selection_html(&self) -> Option<(String, String)> {
        let (plain, markdown) = self.selection_parts()?;
        let html = crate::export::fragment_html(&markdown);
        Some((plain, html))
    }

    /// 当前选区的 Markdown 文本（复制为 Markdown 用）；无选区返回 None。
    pub fn selection_markdown(&self) -> Option<String> {
        self.selection_parts().map(|(_, markdown)| markdown)
    }

    /// 把当前 Markdown 过一遍解析与规范序列化；返回是否发生改动。
    pub fn format_markdown(&mut self) -> Result<bool, String> {
        let before = self.current_markdown()?;
        let probe = Document::preview(self.path.clone(), before.clone())?;
        let after = probe.current_markdown()?;
        if comparable(&before) == comparable(&after) {
            return Ok(false);
        }
        if self.source_override.is_some() {
            self.set_source(after);
        } else {
            self.apply_source(&after)?;
        }
        Ok(true)
    }

    /// 折叠或展开光标所在的标题/Callout；光标在正文段落里时作用于所属标题。
    pub fn toggle_fold_at_cursor(&mut self) -> bool {
        let state = self.session.state();
        let cursor = state.selection().from();
        let doc = state.doc();
        let mut pos = 0usize;
        let mut last_heading = None;
        let mut target = None;
        for index in 0..doc.child_count() {
            let child = doc.child(index);
            let size = child.node_size();
            let end = pos + size;
            if cursor >= pos && cursor <= end {
                let kind = child.ty().name();
                target = if kind == "heading" {
                    Some(pos)
                } else if kind == "blockquote"
                    && crate::callout::kind_of(&child.text_content()).is_some()
                {
                    Some(pos)
                } else {
                    last_heading
                };
                break;
            }
            if child.ty().name() == "heading" {
                last_heading = Some(pos);
            }
            pos = end;
        }
        let Some(target) = target else {
            return false;
        };
        let state = self.session.state();
        let mut tr = state.tr();
        tr.set_meta(
            "solomd-fold-toggle",
            serde_json::json!({ "toggle": target as u64 }),
        );
        tr.set_add_to_history(false);
        self.session.dispatch(tr).is_ok()
    }

    /// 把查找条件写进编辑器状态；匹配高亮由 search 插件按这些条件画。
    /// 正则写错时清掉上一轮匹配并返回错误，交给查找条显示。
    pub fn set_search(&mut self, spec: &SearchSpec) -> Option<String> {
        let mut query = SearchQuery::new(spec.query)
            .replace(spec.replace)
            .literal(!spec.regex);
        if spec.case_sensitive {
            query = query.case_sensitive(true);
        }
        if spec.regex {
            query = query.regexp(true);
        }
        if spec.whole_word {
            query = query.whole_word(true);
        }
        let error = query.error();
        let query = if error.is_some() {
            SearchQuery::new("")
        } else {
            query
        };
        let state = self.session.state();
        let mut tr = state.tr();
        search::set_search_state(&mut tr, &query, spec.range);
        let _ = self.session.dispatch(tr);
        error
    }

    /// 当前匹配范围与选中匹配的下标；查找条只读这两项。
    pub fn search_snapshot(&self) -> (Vec<(usize, usize)>, usize) {
        let state = self.session.state();
        let matches: Vec<(usize, usize)> = search::get_search_state(&state)
            .map(|s| s.matches.iter().map(|m| (m.from, m.to)).collect())
            .unwrap_or_default();
        let selection = state.selection();
        let active = matches
            .iter()
            .position(|&(from, to)| from == selection.from() && to == selection.to())
            .unwrap_or(0);
        (matches, active)
    }

    /// 选中第 `index` 个匹配；打开查找条或改条件后停在原匹配上用。
    pub fn select_search_match(&mut self, index: usize) {
        let (matches, _) = self.search_snapshot();
        let Some(&(from, to)) = matches.get(index) else {
            return;
        };
        let state = self.session.state();
        let mut tr = state.tr();
        tr.set_selection(TextSelection::create(state.doc(), from, Some(to)));
        tr.scroll_into_view();
        let _ = self.session.dispatch(tr);
    }

    /// 运行命令注册表里的命令（表格编辑等）；返回是否生效。
    pub fn run_command(&mut self, name: &str) -> Result<bool, String> {
        self.run_command_args(name, serde_json::json!({}))
    }

    /// 运行带参数的富文本命令（标题级别、mark 名称等）。
    pub fn run_command_args(
        &mut self,
        name: &str,
        args: serde_json::Value,
    ) -> Result<bool, String> {
        let command = self
            .commands
            .make(name, &args, &self.schema)
            .map_err(|error| format!("命令 {name} 不可用：{error}"))?;
        let applied = self.session.run(&command);
        if applied {
            self.dirty = true;
        }
        Ok(applied)
    }

    /// 在当前选区插入一个 3×3 GFM 表格。
    pub fn insert_table(&mut self) -> Result<(), String> {
        let state = self.session.state();
        let selection = state.selection();
        self.replace_selection(
            selection.from(),
            selection.to(),
            "| 列 1 | 列 2 | 列 3 |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\n",
        )
    }

    /// 在当前选区插入 `[toc]` 目录块。
    pub fn insert_toc(&mut self) -> Result<(), String> {
        let json = serde_json::json!([{ "type": "toc" }]);
        let fragment =
            Fragment::from_json(&self.schema, &json).map_err(|e| format!("创建目录块失败：{e}"))?;
        let state = self.session.state();
        let mut tr = state.tr();
        tr.replace_selection(Slice::max_open(fragment, true));
        self.session
            .dispatch(tr)
            .map_err(|e| format!("插入目录失败：{e}"))?;
        self.dirty = true;
        Ok(())
    }

    /// 在 `from..to` 插入 AI 复核节点；原文与结果并排显示在文档里。
    pub fn insert_ai_review(
        &mut self,
        from: usize,
        to: usize,
        original: &str,
        result: &str,
        action: &str,
    ) -> Result<(), String> {
        let json = serde_json::json!([{
            "type": crate::ai_review::NODE,
            "attrs": {
                "original": original,
                "result": result,
                "action": action,
            }
        }]);
        let fragment =
            Fragment::from_json(&self.schema, &json).map_err(|e| format!("创建复核块失败：{e}"))?;
        let slice = Slice::max_open(fragment, true);
        let state = self.session.state();
        let max = state.doc().content().size();
        let from = from.min(max);
        let to = to.min(max).max(from);
        let mut tr = state.tr();
        tr.set_selection(TextSelection::create(state.doc(), from, Some(to)));
        tr.replace_selection(slice);
        self.session
            .dispatch(tr)
            .map_err(|e| format!("插入复核块失败：{e}"))?;
        self.dirty = true;
        Ok(())
    }

    /// 撤销最近一次可撤销事务；AI 复核拒绝时用它恢复原始富文本格式。
    pub fn undo(&mut self) -> bool {
        let command = nsh_base::rich_editor::commands::command(
            nsh_base::rich_editor::extensions::history::undo,
        );
        let applied = self.session.run(&command);
        if applied {
            self.refresh_dirty();
        }
        applied
    }

    /// 按当前文档内容与磁盘内容是否一致重算 dirty。
    ///
    /// 撤销或重做回到已保存的内容时，未保存标记必须消失；只看
    /// "改过没有"会留下假标记。
    pub fn refresh_dirty(&mut self) {
        let Some(path) = self.path.clone() else {
            // 未命名文档没有磁盘参照，改过就算脏。
            self.dirty = true;
            return;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            self.dirty = true;
            return;
        };
        let (_, disk) = decode_bytes(&bytes);
        let mine = self.current_markdown().unwrap_or_default();
        self.dirty = comparable(&disk) != comparable(&mine);
        if !self.dirty {
            self.disk_stamp = disk_stamp(&path);
        }
    }

        pub fn redo(&mut self) -> bool {
        let command = nsh_base::rich_editor::commands::command(
            nsh_base::rich_editor::extensions::history::redo,
        );
        let applied = self.session.run(&command);
        if applied {
            self.refresh_dirty();
        }
        applied
    }

/// 把 `text` 当作 Markdown，替换 `from..to`；空范围即插入。
    pub fn replace_selection(&mut self, from: usize, to: usize, text: &str) -> Result<(), String> {
        let text = &crate::math_nodes::normalize_latex_delimiters(text);
        let fragment = MarkdownFormat::default()
            .parse_fragment(&self.schema, text)
            .map_err(|e| format!("Markdown 解析失败：{e}"))?;
        let slice = Slice::max_open(fragment, true);
        let state = self.session.state();
        let max = state.doc().content().size();
        let from = from.min(max);
        let to = to.min(max).max(from);
        let mut tr = state.tr();
        tr.set_selection(TextSelection::create(state.doc(), from, Some(to)));
        tr.replace_selection(slice);
        if let Err(error) = self.session.dispatch(tr) {
            // 行内选区遇到块级内容时，退回纯文本替换，保住用户选中的位置。
            let state = self.session.state();
            let mut tr = state.tr();
            tr.set_selection(TextSelection::create(state.doc(), from, Some(to)));
            self.session
                .dispatch(tr)
                .map_err(|e| format!("替换失败：{e}"))?;
            if !self.session.paste_text(text) {
                return Err(format!("替换失败：{error}"));
            }
        }
        self.dirty = true;
        Ok(())
    }

    /// 光标前最近 `max_chars` 个字符，给续写做上下文。
    pub fn text_before(&self, pos: usize, max_chars: usize) -> String {
        let state = self.session.state();
        let doc = state.doc();
        let pos = pos.min(doc.content().size());
        let text = doc.text_between(0, pos, Some("\n"), Some("\n"));
        let count = text.chars().count();
        if count <= max_chars {
            return text;
        }
        text.chars().skip(count - max_chars).collect()
    }

    pub fn goto(&self, pos: usize) {
        let state = self.session.state();
        let max = state.doc().content().size();
        let pos = pos.min(max);
        let mut tr = state.tr();
        tr.set_selection(nsh_base::rich_editor::state::TextSelection::create(
            state.doc(),
            pos,
            None,
        ));
        let _ = self.session.dispatch(tr);
        self.session.focus();
    }
}

fn empty_state(schema: &Schema, plugins_defs: &[Plugin]) -> EditorState {
    let parsed = MarkdownFormat::default()
        .parse(schema, "")
        .expect("empty Markdown");
    let mut plugins = markdown(Default::default());
    plugins.extend(plugins_defs.iter().cloned());
    EditorState::create(
        EditorStateConfig::new(schema.clone())
            .doc(parsed)
            .plugins(plugins),
    )
    .expect("empty editor state")
}

/// 解码磁盘字节：合法 UTF-8 直接采用，否则用 chardetng 猜测（中文常见 GBK）。
fn decode_bytes(bytes: &[u8]) -> (&'static encoding_rs::Encoding, String) {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return (
            encoding_rs::UTF_8,
            text.strip_prefix('\u{feff}').unwrap_or(text).to_string(),
        );
    }
    let mut detector = chardetng::EncodingDetector::new();
    detector.feed(bytes, true);
    let encoding = detector.guess(None, true);
    let (text, _, _) = encoding.decode(bytes);
    (encoding, text.into_owned())
}

fn encode_text(
    text: &str,
    encoding: &'static encoding_rs::Encoding,
) -> Result<Vec<u8>, String> {
    if encoding.name() == "UTF-8" {
        return Ok(text.as_bytes().to_vec());
    }
    let (bytes, _, had_errors) = encoding.encode(text);
    if had_errors {
        return Err(format!("文档包含无法用 {} 保存的字符", encoding.name()));
    }
    Ok(bytes.into_owned())
}

fn strip_bom(text: &str) -> String {
    text.strip_prefix('\u{feff}').unwrap_or(text).to_string()
}

/// 拆出开头的 YAML front matter；返回（含上下 `---` 的原文，正文）。
pub fn split_front_matter(text: &str) -> (String, String) {
    let Some(first_end) = text.find('\n') else {
        return (String::new(), text.to_string());
    };
    if text[..first_end].trim() != "---" {
        return (String::new(), text.to_string());
    }
    let mut offset = first_end + 1;
    for line in text[offset..].split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']).trim();
        offset += line.len();
        if content == "---" || content == "..." {
            let fm = text[..offset].trim_end_matches('\n').to_string();
            return (fm, text[offset..].to_string());
        }
    }
    (String::new(), text.to_string())
}

/// 重写 Markdown 图片目标；`f` 返回 `None` 时保留原样。
fn rewrite_image_paths(text: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(mid) = rest.find("](") else {
            out.push_str(rest);
            return out;
        };
        let inner_start = mid + 2;
        let Some(close_rel) = rest[inner_start..].find(')') else {
            out.push_str(rest);
            return out;
        };
        let close = inner_start + close_rel;
        let inner = &rest[inner_start..close];
        let (src, suffix) = parse_image_destination(inner);
        out.push_str(&rest[..inner_start]);
        match f(src) {
            Some(new_src) => {
                if new_src.chars().any(char::is_whitespace) {
                    out.push('<');
                    out.push_str(&new_src);
                    out.push('>');
                } else {
                    out.push_str(&new_src);
                }
                out.push_str(suffix);
            }
            None => out.push_str(inner),
        }
        out.push(')');
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

fn parse_image_destination(inner: &str) -> (&str, &str) {
    let start = inner.len() - inner.trim_start().len();
    let trimmed = &inner[start..];
    if let Some(rest) = trimmed.strip_prefix('<')
        && let Some(end) = rest.find('>')
    {
        return (&rest[..end], &rest[end + 1..]);
    }
    let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    (&trimmed[..end], &trimmed[end..])
}

fn absolutize_image_paths(text: &str, base: Option<&Path>) -> String {
    let Some(base) = base else {
        return text.to_string();
    };
    rewrite_image_paths(text, |src| {
        let src = src.trim();
        if src.is_empty()
            || src.starts_with('/')
            || src.starts_with('#')
            || src.contains("://")
            || src.starts_with("data:")
            || src.starts_with("file:")
        {
            return None;
        }
        let path = base.join(src);
        path.is_file().then(|| path.to_string_lossy().into_owned())
    })
}

fn relativize_image_paths(text: &str, base: &Path) -> String {
    let base_string = base.to_string_lossy();
    rewrite_image_paths(text, |src| {
        let path = Path::new(src);
        if !path.is_absolute() {
            return None;
        }
        let rel = path.strip_prefix(base_string.as_ref()).ok()?;
        let rel = rel.to_string_lossy().replace('\\', "/");
        (!rel.is_empty()).then_some(rel)
    })
}

fn count_words(text: &str) -> usize {
    let mut words = 0;
    let mut in_latin = false;
    for c in text.chars() {
        if is_cjk(c) {
            words += 1;
            in_latin = false;
        } else if c.is_alphanumeric() || c == '\'' || c == '-' {
            if !in_latin {
                words += 1;
                in_latin = true;
            }
        } else {
            in_latin = false;
        }
    }
    words
}

fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

/// 原子写：同目录临时文件 + fsync + rename，避免半截文件。
fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "document.md".into());
    let tmp = dir.join(format!(".{name}.solomd-tmp-{}", std::process::id()));
    let result = (|| {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if let Ok(meta) = fs::metadata(path) {
            let _ = fs::set_permissions(&tmp, meta.permissions());
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("solomd-{}-{name}.md", std::process::id()))
    }

    #[test]
    fn front_matter_round_trips() {
        let text = "---\ntitle: 测试\ntags:\n  - a\n---\n\n# 标题\n\n正文\n";
        let (fm, body) = split_front_matter(text);
        assert!(fm.starts_with("---\ntitle: 测试"));
        assert!(body.starts_with("\n# 标题"));
        let doc = Document::new();
        assert_eq!(doc.front_matter, "");
        assert!(doc.session.state().doc().child_count() == 1);
    }

    #[test]
    fn table_is_configured_full_width() {
        let doc = Document::new();
        let table = doc.schema.node_type("table").expect("table node");
        assert_eq!(
            table
                .spec()
                .extra
                .get("fullWidth")
                .and_then(serde_json::Value::as_bool),
            Some(true)
        );
        assert_eq!(
            table
                .spec()
                .extra
                .get("resizable")
                .and_then(serde_json::Value::as_bool),
            Some(true)
        );
    }

    #[test]
    fn format_markdown_normalizes_source_mode() {
        let mut doc = Document::new();
        doc.apply_text(None, "# 标题\n\n正文\n".into()).unwrap();
        doc.set_source("# 标题\n\n\n\n正文\n".into());
        let changed = doc.format_markdown().unwrap();
        assert!(changed);
        let out = doc.current_markdown().unwrap();
        assert!(!out.contains("\n\n\n\n"));
        assert!(out.contains("# 标题"));
    }

    #[test]
    fn set_node_attr_updates_math_tex() {
        let mut doc = Document::new();
        doc.apply_text(None, "$$\nx^2\n$$\n".into()).unwrap();
        doc.set_node_attr(0, "tex", serde_json::json!("x^3"))
            .unwrap();
        let saved = doc.current_markdown().unwrap();
        assert!(saved.contains("x^3"));
    }

    #[test]
    fn switching_line_endings_rewrites_saved_text() {
        let path = temp_path("eol-switch");
        fs::write(&path, "a\nb\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert_eq!(doc.eol(), Eol::Lf);
        doc.set_eol(Eol::Crlf);
        assert!(doc.dirty);
        doc.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "a\r\nb\r\n");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn gbk_file_is_detected_and_saved_back_in_gbk() {
        let path = temp_path("gbk");
        let (bytes, _, _) = encoding_rs::GBK.encode("# 中文标题\n正文\n");
        fs::write(&path, &bytes).unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert_eq!(doc.encoding_name(), "GBK");
        doc.replace_plain(0, 0, "新增").ok();
        doc.save().unwrap();
        let saved = fs::read(&path).unwrap();
        let (text, _, _) = encoding_rs::GBK.decode(&saved);
        assert!(text.contains("中文标题"));
        assert!(!saved.is_empty() && std::str::from_utf8(&saved).is_err());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn windows_line_endings_are_kept() {
        assert_eq!(Eol::detect("a\r\nb\r\n"), Eol::Crlf);
        assert_eq!(Eol::detect("a\nb\n"), Eol::Lf);
        assert_eq!(Eol::Crlf.normalize("a\nb\n"), "a\r\nb\r\n");
    }

    #[test]
    fn stats_count_chinese_and_latin() {
        assert_eq!(count_words("你好 world"), 3);
        assert_eq!(count_words("hello-world"), 1);
    }

    #[test]
    fn open_save_round_trip_preserves_front_matter_and_crlf() {
        let source = temp_path("source");
        let target = temp_path("target");
        let text = "---\r\ntitle: 测试\r\n---\r\n\r\n# 标题\r\n\r\n- [ ] 任务\r\n- [x] 完成\r\n\r\n| A | B |\r\n| --- | --- |\r\n| 1 | 2 |\r\n\r\n```rust\r\nfn main() {}\r\n```\r\n";
        fs::write(&source, text).unwrap();
        let mut doc = Document::open(&source).unwrap();
        let saved = doc.current_markdown().unwrap();
        assert!(saved.starts_with("---\r\ntitle: 测试\r\n---\r\n"));
        assert!(saved.contains("- [ ] 任务"));
        assert!(saved.contains("| A | B |"));
        assert!(saved.contains("```rust"));
        assert!(saved.contains("\r\n"));
        doc.save_as(&target).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), saved);
        let _ = fs::remove_file(&source);
        let _ = fs::remove_file(&target);
    }

    #[test]
    fn image_paths_round_trip_and_render_absolute() {
        let dir = std::env::temp_dir().join(format!("solomd-img-{}", std::process::id()));
        fs::create_dir_all(dir.join("images")).unwrap();
        let image = dir.join("images").join("a b.png");
        fs::write(&image, b"png").unwrap();
        let path = dir.join("doc.md");
        fs::write(&path, "![图](<images/a b.png>)\n").unwrap();

        let doc = Document::open(&path).unwrap();
        let json = doc.session.state().doc().to_json().to_string();
        assert!(json.contains(&image.to_string_lossy().to_string()));
        let saved = doc.current_markdown().unwrap();
        assert!(saved.contains("![图](<images/a b.png>)"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_selection_inserts_markdown_blocks() {
        let mut doc = Document::new();
        doc.replace_selection(1, 1, "# 你好\n\n世界").unwrap();
        let saved = doc.current_markdown().unwrap();
        assert!(saved.contains("# 你好"));
        assert!(saved.contains("世界"));
    }

    #[test]
    fn save_refuses_to_overwrite_an_external_change() {
        let dir = std::env::temp_dir().join(format!("solomd-stamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("doc.md");
        std::fs::write(&path, "# 原\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.replace_selection(1, 1, "本地").unwrap();
        std::fs::write(&path, "# 外部修改\n").unwrap();
        assert!(doc.disk_changed());
        assert!(doc.save().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# 外部修改\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_overwrite_replaces_external_content_on_request() {
        let dir = std::env::temp_dir().join(format!("solomd-over-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("doc.md");
        std::fs::write(&path, "# 原\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.replace_selection(1, 1, "本地").unwrap();
        std::fs::write(&path, "# 外部修改\n").unwrap();
        assert!(doc.save_overwrite().is_ok());
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("本地"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn footnotes_round_trip() {
        let mut doc = Document::new();
        doc.apply_text(None, "Text[^1]\n\n[^1]: note\n".into())
            .unwrap();
        let saved = doc.current_markdown().unwrap();
        assert!(saved.contains("[^1]: note"), "{saved:?}");
    }

    #[test]
    fn inserts_a_gfm_table() {
        let mut doc = Document::new();
        doc.insert_table().unwrap();
        let saved = doc.current_markdown().unwrap();
        assert!(saved.contains("| 列 1 |"));
        assert!(saved.contains("| --- |"));
    }

    #[test]
    fn table_commands_are_registered() {
        let mut doc = Document::new();
        doc.insert_table().unwrap();
        for name in [
            "addRowBefore",
            "addRowAfter",
            "deleteRow",
            "addColumnBefore",
            "addColumnAfter",
            "deleteColumn",
            "deleteTable",
            "toggleHeaderRow",
            "mergeCells",
            "splitCell",
        ] {
            assert!(doc.run_command(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn latex_math_delimiters_and_escapes_survive_save() {
        let mut doc = Document::new();
        doc.apply_text(
            None,
            "行内 \\(x^2\\) 与 \\(\\frac{a}{b}\\) 和 $a_1*b$\n\n\\[\n\\sum_{i=1}^n i\n\\]\n"
                .into(),
        )
        .unwrap();
        let json = doc.session.state().doc().to_json().to_string();
        assert!(json.contains("mathInline"), "{json}");
        assert!(json.contains("mathBlock"), "{json}");
        let saved = doc.current_markdown().unwrap();
        assert!(saved.contains("\\(x^2\\)"), "{saved}");
        assert!(saved.contains("\\(\\frac{a}{b}\\)"), "{saved}");
        assert!(saved.contains("$a_1*b$"), "{saved}");
        assert!(
            saved.contains("\\[\n\\sum_{i=1}^n i\n\\]"),
            "display delimiters not restored: {saved}"
        );
    }

    #[test]
    fn moves_table_rows_and_columns() {
        let mut doc = Document::new();
        doc.apply_text(
            None,
            "| h1 | h2 |\n| --- | --- |\n| a | b |\n| c | d |\n".into(),
        )
        .unwrap();
        assert!(
            doc.run_command_args(
                "moveTableRow",
                serde_json::json!({ "table": 0, "from": 2, "to": 1 }),
            )
            .unwrap()
        );
        let saved = doc.current_markdown().unwrap();
        let a = saved.find("| a | b |").unwrap();
        let c = saved.find("| c | d |").unwrap();
        assert!(c < a, "row order was not swapped: {saved}");
        assert!(
            doc.run_command_args(
                "moveTableColumn",
                serde_json::json!({ "table": 0, "from": 1, "to": 0 }),
            )
            .unwrap()
        );
        let saved = doc.current_markdown().unwrap();
        let first_line = saved.lines().next().unwrap_or("");
        assert!(
            first_line.contains("h2") && first_line.find("h2") < first_line.find("h1"),
            "column order was not swapped: {saved}"
        );
    }

    #[test]
    fn inserts_a_toc_block() {
        let mut doc = Document::new();
        doc.insert_toc().unwrap();
        assert!(doc.current_markdown().unwrap().contains("[toc]"));
    }

    #[test]
    fn repairs_cjk_emphasis_next_to_brackets() {
        let mut doc = Document::new();
        doc.apply_text(None, "这是**（重点）**内容\n".into())
            .unwrap();
        assert_eq!(doc.repair_cjk_emphasis().unwrap(), 1);
        let saved = doc.current_markdown().unwrap();
        assert!(saved.contains("（**重点**）"));
        assert!(!saved.contains("**（重点）**"));
    }
}
