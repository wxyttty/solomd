//! 导出：Markdown → 带主题的独立 HTML；PDF/Word/ePub/Typst 交给 weavon 或 pandoc。
//!
//! 导出读的是磁盘上的 Markdown（含未保存编辑时由调用方先写临时文件），
//! 因此导出结果与文件内容一致，不依赖编辑器内部结构。

use base64::Engine;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 把 Markdown 转成独立 HTML：内联样式、代码高亮、表格、任务列表。
#[cfg(test)]
pub fn markdown_to_html(markdown: &str, title: &str, dark: bool) -> String {
    markdown_to_html_with_base(markdown, title, dark, None)
}

pub fn markdown_to_html_with_base(
    markdown: &str,
    title: &str,
    dark: bool,
    base: Option<&Path>,
) -> String {
    let markdown = crate::math_nodes::normalize_latex_delimiters(strip_front_matter(markdown));
    let (markdown, math) = extract_math(&markdown);
    let body = markdown::to_html_with_options(&markdown, &markdown::Options::gfm())
        .unwrap_or_else(|error| format!("<pre>Markdown 解析失败：{error}</pre>"));
    let body = apply_mathml(&body, &math);
    let (bg, fg, muted, border, code_bg, accent) = if dark {
        (
            "#1b1916", "#e9e3d8", "#a79e91", "#3a342d", "#24211d", "#e08a5f",
        )
    } else {
        (
            "#fbfaf7", "#25231f", "#857d72", "#e5ded3", "#f1ece4", "#b85f38",
        )
    };
    let escaped = escape_html(title);
    let html = format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{escaped}</title>
<style>
:root {{
  --bg: {bg}; --fg: {fg}; --muted: {muted}; --border: {border};
  --code-bg: {code_bg}; --accent: {accent};
}}
* {{ box-sizing: border-box; }}
body {{
  margin: 0; padding: 48px 24px 96px;
  background: var(--bg); color: var(--fg);
  font: 16px/1.75 ui-sans-serif, -apple-system, "PingFang SC", "Hiragino Sans GB", sans-serif;
}}
main {{ max-width: 760px; margin: 0 auto; }}
h1, h2, h3, h4, h5, h6 {{ line-height: 1.3; margin: 1.6em 0 0.6em; }}
h1 {{ font-size: 2em; }} h2 {{ font-size: 1.5em; }} h3 {{ font-size: 1.25em; }}
p, ul, ol, blockquote, table, pre {{ margin: 0.9em 0; }}
a {{ color: var(--accent); }}
blockquote {{ margin-left: 0; padding-left: 1em; border-left: 3px solid var(--border); color: var(--muted); }}
.math-block {{ margin: 1.1em 0; text-align: center; overflow-x: auto; }}
.math-block math {{ font-size: 1.05em; }}
code {{ background: var(--code-bg); padding: 0.15em 0.35em; border-radius: 4px; font-size: 0.9em; }}
pre {{ background: var(--code-bg); padding: 16px; border-radius: 8px; overflow-x: auto; }}
pre code {{ background: none; padding: 0; }}
table {{ border-collapse: collapse; width: 100%; }}
th, td {{ border: 1px solid var(--border); padding: 8px 12px; text-align: left; }}
th {{ background: var(--code-bg); }}
img {{ max-width: 100%; height: auto; border-radius: 6px; }}
hr {{ border: none; border-top: 1px solid var(--border); margin: 2em 0; }}
input[type="checkbox"] {{ margin-right: 0.5em; }}
</style>
</head>
<body>
<main>
{body}
</main>
</body>
</html>
"#
    );
    embed_images(&html, base)
}

/// 去掉 YAML front matter：HTML 正文不显示元数据。
/// 从 Markdown 正文抽出 `$...$` / `$$...$$`（跳过代码块与行内代码），换成
/// 纯 ASCII 占位符，转成 HTML 后再替换为 MathML。
fn extract_math(input: &str) -> (String, Vec<(String, String, bool)>) {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut math: Vec<(String, String, bool)> = Vec::new();
    let mut i = 0usize;
    let mut in_fence = false;
    let mut fence_char = 0u8;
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
        if !in_fence && !in_inline_code && bytes[i] == b'$' {
            let line_end = input[i..].find('\n').map_or(bytes.len(), |off| i + off);
            if bytes.get(i + 1) == Some(&b'$') {
                if let Some(rel) = input[i + 2..].find("$$") {
                    let inner = input[i + 2..i + 2 + rel].trim();
                    if !inner.is_empty() {
                        let token = format!("SOLOMDHTMLMATH{}X", math.len());
                        out.push_str(&token);
                        math.push((token, inner.to_string(), true));
                        i = i + 2 + rel + 2;
                        continue;
                    }
                }
            } else {
                let mut j = i + 1;
                let mut end = None;
                while j < line_end {
                    if bytes[j] == b'\\' {
                        j += 2;
                        continue;
                    }
                    if bytes[j] == b'$' {
                        end = Some(j);
                        break;
                    }
                    j += 1;
                }
                if let Some(end) = end {
                    let inner = &input[i + 1..end];
                    if !inner.is_empty() && inner.trim() == inner {
                        let token = format!("SOLOMDHTMLMATH{}X", math.len());
                        out.push_str(&token);
                        math.push((token, inner.to_string(), false));
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    (out, math)
}

/// 一段 Markdown（无 front matter）转 HTML 片段；数学公式走同一套 MathML。
pub fn fragment_html(markdown: &str) -> String {
    let markdown = crate::math_nodes::normalize_latex_delimiters(markdown);
    let (markdown, math) = extract_math(&markdown);
    let body =
        markdown::to_html_with_options(&markdown, &markdown::Options::gfm()).unwrap_or_default();
    apply_mathml(&body, &math)
}

fn apply_mathml(html: &str, math: &[(String, String, bool)]) -> String {
    let mut out = html.to_string();
    for (token, latex, display) in math {
        let mathml = crate::mathml::latex_to_mathml(latex, *display);
        if *display {
            let block = format!("<div class=\"math-block\">{mathml}</div>");
            let wrapped = format!("<p>{token}</p>");
            if out.contains(&wrapped) {
                out = out.replace(&wrapped, &block);
                continue;
            }
        }
        out = out.replace(token, &mathml);
    }
    out
}

fn strip_front_matter(markdown: &str) -> &str {
    let normalized = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let Some(rest) = normalized
        .strip_prefix("---\n")
        .or_else(|| normalized.strip_prefix("---\r\n"))
    else {
        return normalized;
    };
    match rest.find("\n---") {
        Some(end) => {
            let after = &rest[end + 4..];
            after.strip_prefix("\r\n").unwrap_or(after)
        }
        None => normalized,
    }
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// 写 HTML 到 `path`；`base` 用来把本地图片嵌成 data URI，导出的 HTML 可单独复制。
pub fn write_html(
    path: &Path,
    markdown: &str,
    title: &str,
    dark: bool,
    base: Option<&Path>,
) -> Result<(), String> {
    let html = markdown_to_html_with_base(markdown, title, dark, base);
    std::fs::write(path, html).map_err(|e| format!("写入 {} 失败：{e}", path.display()))
}

fn embed_images(html: &str, base: Option<&Path>) -> String {
    let Some(base) = base else {
        return html.to_string();
    };
    let Ok(pattern) = regex::Regex::new(r#"src="([^"]+)""#) else {
        return html.to_string();
    };
    pattern
        .replace_all(html, |captures: &regex::Captures| {
            let src = &captures[1];
            if src.starts_with("http://")
                || src.starts_with("https://")
                || src.starts_with("data:")
                || src.starts_with('#')
            {
                return captures[0].to_string();
            }
            let decoded = percent_decode(src);
            let path = if Path::new(&decoded).is_absolute() {
                PathBuf::from(&decoded)
            } else {
                base.join(&decoded)
            };
            let Ok(bytes) = std::fs::read(&path) else {
                return captures[0].to_string();
            };
            let mime = mime_for_extension(path.extension().and_then(|e| e.to_str()).unwrap_or(""));
            format!(
                "src=\"data:{mime};base64,{}\"",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            )
        })
        .into_owned()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn mime_for_extension(extension: &str) -> &'static str {
    match extension.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        _ => "application/octet-stream",
    }
}

/// 转换器：weavon 优先，缺省回退 pandoc。
///
/// weavon 0.3 自称 pandoc 3.14 的替代品，参数面兼容；差异在 PDF：
/// 不指定引擎时用内置引擎，缺中文字体时把汉字画成 `?`，只有
/// `--pdf-engine=typst` 才走 typst 的原生字体回退。
#[derive(Clone, PartialEq, Eq, Debug)]
enum Converter {
    Weavon(PathBuf),
    Pandoc(PathBuf),
}

impl Converter {
    fn program(&self) -> &Path {
        match self {
            Converter::Weavon(path) | Converter::Pandoc(path) => path,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Converter::Weavon(_) => "weavon",
            Converter::Pandoc(_) => "pandoc",
        }
    }
}

fn converter() -> Option<Converter> {
    locate("weavon")
        .map(Converter::Weavon)
        .or_else(|| locate("pandoc").map(Converter::Pandoc))
}

/// 先在 Homebrew 的固定位置找，再沿 PATH 找。
fn locate(name: &str) -> Option<PathBuf> {
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let candidate = Path::new(dir).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    which(name)
}

/// 转换器的工作目录：导出目标所在的目录。
///
/// 转换器在自己的当前目录里写临时文件。Finder 启动的 app，进程 cwd 是
/// 只读的 `/`，PDF 转换会以 `/: Read-only file system` 失败；目标目录
/// 必然可写，切过去就没有这个问题。
fn work_dir_for(target_path: &Path) -> PathBuf {
    target_path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir)
}

/// `--pdf-engine` 的参数值，用绝对路径。
///
/// 从 Finder 启动的 app 只继承 launchd 的精简 PATH，里面没有 Homebrew
/// 目录；转换器按名字找不到 typst，会把它当成没装。
fn pdf_engine_arg() -> Option<String> {
    let typst = locate("typst")?;
    Some(format!("--pdf-engine={}", typst.display()))
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Markdown 文件 → 目标格式。
///
/// PDF 显式走 typst：weavon 的内置引擎缺 CJK 字体，pandoc 也不带字体。
/// 两边的转换器都不带字体，所以没有 typst 时直接报错，不交出一份汉字
/// 变成 `?` 的 PDF。
pub fn export_document(
    markdown_path: &Path,
    target_path: &Path,
    format: &str,
) -> Result<(), String> {
    let converter = converter().ok_or_else(|| {
        "未找到 weavon 或 pandoc。安装其一后可用：brew install weavon".to_string()
    })?;
    let resource = markdown_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let work_dir = work_dir_for(target_path);
    let mut command = Command::new(converter.program());
    command
        .current_dir(&work_dir)
        .arg(markdown_path)
        .arg("-o")
        .arg(target_path)
        .arg("--resource-path")
        .arg(&resource)
        .arg("--standalone");
    if format == "pdf" {
        let Some(engine) = pdf_engine_arg() else {
            return Err("PDF 导出需要 typst。安装后可用：brew install typst".to_string());
        };
        command.arg(engine);
    } else {
        command.arg("-t").arg(format);
    }
    let output = command
        .output()
        .map_err(|e| format!("启动 {} 失败：{e}", converter.name()))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "{} 导出失败：{}",
        converter.name(),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

/// 导出排版模板。每个模板给 PDF 一套版心、字体与行距，正文由 weavon
/// 从 Markdown 生成 Typst 源码，再套上模板的 preamble 交给 typst 编译。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Template {
    /// 阅读稿：宋体正文、1.6 行距、A4 纵向，适合长时间阅读。
    #[default]
    Reading,
    /// 打印稿：五号字、紧凑行距、段首缩进，接近 Word 论文观感。
    Print,
    /// 手稿：大字号、双倍行距、宽边距，便于批注与校改。
    Manuscript,
}

impl Template {
    pub fn label(self) -> &'static str {
        match self {
            Template::Reading => "阅读稿",
            Template::Print => "打印稿",
            Template::Manuscript => "手稿",
        }
    }

    /// 菜单里的一行说明，写清版心差异而不是形容词。
    pub fn detail(self) -> &'static str {
        match self {
            Template::Reading => "A4 · 宋体 11pt · 行距 1.6 · 页边距 22/25mm",
            Template::Print => "A4 · 宋体 10.5pt · 行距 1.4 · 段首缩进 2 字",
            Template::Manuscript => "A4 · 宋体 13pt · 行距 2.0 · 页边距 30/30mm",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Template::Reading => "reading",
            Template::Print => "print",
            Template::Manuscript => "manuscript",
        }
    }

    pub fn from_key(key: &str) -> Template {
        match key {
            "print" => Template::Print,
            "manuscript" => Template::Manuscript,
            _ => Template::Reading,
        }
    }

    fn font_size(self) -> &'static str {
        match self {
            Template::Reading => "11pt",
            Template::Print => "10.5pt",
            Template::Manuscript => "13pt",
        }
    }

    fn line_stretch(self) -> &'static str {
        match self {
            Template::Reading => "1.6",
            Template::Print => "1.4",
            Template::Manuscript => "2.0",
        }
    }

    fn margin(self) -> &'static str {
        match self {
            Template::Reading => "(x: 22mm, y: 25mm)",
            Template::Print => "(x: 20mm, y: 22mm)",
            Template::Manuscript => "(x: 30mm, y: 30mm)",
        }
    }

    /// 传给转换器的 -V 变量。转换器自带的模板已经处理字体、行距、代码
    /// 高亮与表格样式，这里只调版式参数，不再自己拼 preamble。
    fn variables(self) -> Vec<&'static str> {
        vec![
            "-V",
            self.font_size(),
            "-V",
            self.line_stretch(),
            "-V",
            "mainfont=Songti SC",
            "-V",
            "codefont=Menlo",
            "-V",
            "lang=zh",
        ]
    }

    /// 追加在转换器模板之后、正文之前的版式覆盖。
    ///
    /// 转换器的 margin 变量会被写成不可用的值，A4 与标题编号也只能在这里
    /// 覆盖；正文本身仍由转换器生成，语法高亮才能保住。
    fn overrides(self) -> String {
        let indent = if self == Template::Print {
            "#set par(first-line-indent: (amount: 2em, all: true))\n"
        } else {
            ""
        };
        let margin = self.margin();
        let mut out = String::new();
        out.push_str(&format!("#set page(paper: \"a4\", margin: {margin})\n"));
        out.push_str("#set heading(numbering: \"1.1\")\n");
        out.push_str("#set par(justify: true, spacing: 1.1em)\n");
        out.push_str(indent);
        out.push_str("#show heading: it => block(above: 1.5em, below: 0.7em)[#it]\n");
        out.push_str("#show raw.where(block: true): it => block(\n");
        out.push_str("  width: 100%, inset: 8pt, radius: 3pt, fill: luma(245), stroke: 0.5pt + luma(215),\n");
        out.push_str(")[#set text(size: 9pt); #it]\n");
        out.push_str("#show table: set text(size: 9.5pt)\n");
        out.push_str("#show figure: set block(breakable: false)\n");
        out
    }
}

/// 把版式覆盖插进转换器的输出：模板参数行结束之后、正文开始之前。
///
/// 转换器的输出是 `#show: doc => conf(` 加上若干参数行，再是 `)`，然后
/// 正文。覆盖必须放在 conf(...) 之后，否则会被模板重新 set 回去；也必须
/// 放在第一个标题之前，否则只对后半篇生效。
fn insert_overrides(rendered: &str, overrides: &str) -> String {
    let body_start = rendered.find("\n= ").map(|at| at + 1);
    let Some(body_start) = body_start else {
        return format!("{rendered}\n{overrides}");
    };
    format!(
        "{}\n{}\n{}",
        rendered[..body_start].trim_end(),
        overrides.trim_end(),
        &rendered[body_start..]
    )
}

/// 把一个 Markdown 文件按模板排版成 PDF。
///
/// 转换器带 --standalone 输出完整 Typst 文档，它自带模板已经处理了语法
/// 高亮（Skylighting 定义、颜色主题）、表格样式和参考文献。本应用只在
/// 模板参数行之后、正文之前插入一段版式覆盖（页边距、标题编号、行距），
/// 因此高亮与表格排版保留，版心由模板决定。
///
/// 转换器的 margin 变量会被写成不可用的值，A4 也只能在这里覆盖。
pub fn export_pdf_with(
    markdown_path: &Path,
    pdf_path: &Path,
    template: Template,
) -> Result<(), String> {
    let converter = converter().ok_or_else(|| {
        "未找到 weavon 或 pandoc。安装其一后可用：brew install weavon".to_string()
    })?;
    let typst = locate("typst")
        .ok_or_else(|| "PDF 导出需要 typst。安装后可用：brew install typst".to_string())?;
    let work_dir = work_dir_for(pdf_path);
    let stem = pdf_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "solomd-export".into());
    let body_typ = work_dir.join(format!("{stem}.body.typ"));
    let full_typ = work_dir.join(format!("{stem}.solomd.typ"));
    let resource = markdown_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    let result = (|| {
        let output = Command::new(converter.program())
            .current_dir(&work_dir)
            .arg(markdown_path)
            .arg("-o")
            .arg(&body_typ)
            .arg("--resource-path")
            .arg(&resource)
            .arg("-t")
            .arg("typst")
            .arg("--standalone")
            // 用 tango 主题：weavon 的 default 主题会退回纯文本，没有 token 颜色。
            .arg("--syntax-highlighting=tango")
            .args(template.variables())
            .output()
            .map_err(|e| format!("启动 {} 失败：{e}", converter.name()))?;
        if !output.status.success() {
            return Err(format!(
                "{} 导出失败：{}",
                converter.name(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let rendered = std::fs::read_to_string(&body_typ)
            .map_err(|e| format!("读取 Typst 正文失败：{e}"))?;
        let source = insert_overrides(&rendered, &template.overrides());
        std::fs::write(&full_typ, source).map_err(|e| format!("写入 Typst 文件失败：{e}"))?;
        let output = Command::new(&typst)
            .current_dir(&work_dir)
            .arg("compile")
            .arg(&full_typ)
            .arg(pdf_path)
            .output()
            .map_err(|e| format!("启动 typst 失败：{e}"))?;
        if !output.status.success() {
            return Err(format!(
                "typst 排版失败：{}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&body_typ);
    let _ = std::fs::remove_file(&full_typ);
    result
}

#[cfg(test)]
pub fn export_docx(markdown_path: &Path, docx_path: &Path) -> Result<(), String> {
    export_document(markdown_path, docx_path, "docx")
}

#[cfg(test)]
pub fn export_epub(markdown_path: &Path, epub_path: &Path) -> Result<(), String> {
    export_document(markdown_path, epub_path, "epub")
}

/// 导出 Typst 源码：weavon 直接产出可被 `typst compile` 接受的 .typ。
#[cfg(test)]
pub fn export_typst(markdown_path: &Path, typst_path: &Path) -> Result<(), String> {
    export_document(markdown_path, typst_path, "typst")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_has_theme_and_content() {
        let html = markdown_to_html("# 标题\n\n**粗体** 与 `代码`\n", "测试", false);
        assert!(html.contains("<h1>标题</h1>"));
        assert!(html.contains("<strong>粗体</strong>"));
        assert!(html.contains("<code>代码</code>"));
        assert!(html.contains("--bg: #fbfaf7"));
        assert!(html.contains("<title>测试</title>"));
    }

    #[test]
    fn html_embeds_local_images() {
        let dir = std::env::temp_dir().join(format!("solomd-emb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("img.png"), b"png-bytes").unwrap();
        let html = markdown_to_html_with_base("![图](img.png)\n", "t", false, Some(&dir));
        assert!(html.contains("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn front_matter_is_not_rendered() {
        let html = markdown_to_html("---\ntitle: 元数据\n---\n\n# 正文\n", "t", false);
        assert!(html.contains("<h1>正文</h1>"));
        assert!(!html.contains("元数据"));
    }

    #[test]
    fn dark_theme_switches_colors() {
        let html = markdown_to_html("x", "t", true);
        assert!(html.contains("--bg: #1b1916"));
    }

    #[test]
    fn title_is_escaped() {
        let html = markdown_to_html("x", "<script>", false);
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<title><script>"));
    }

    #[test]
    fn gfm_tables_and_tasks_render() {
        let html = markdown_to_html(
            "| A | B |\n| --- | --- |\n| 1 | 2 |\n\n- [x] 完成\n",
            "t",
            false,
        );
        assert!(html.contains("<table>"));
        assert!(html.contains("type=\"checkbox\""));
    }

    #[test]
    fn html_math_uses_offline_mathml() {
        let html = markdown_to_html(
            "行内 $\\frac{a}{b}$ 与 \\(x^2\\)\n\n$$\\sum_{i=1}^n i$$\n\n~~~\n$not math$\n~~~\n",
            "t",
            false,
        );
        assert!(html.contains("<mfrac>"), "{html}");
        assert!(html.contains("<msup>"), "{html}");
        assert!(html.contains("display=\"block\""), "{html}");
        assert!(html.contains("∑"), "{html}");
        assert!(html.contains("$not math$"), "code block should stay literal: {html}");
        assert!(!html.contains("SOLOMDHTMLMATH"), "{html}");
    }

    #[test]
    fn formulas_survive_typst_and_docx_export() {
        if converter().is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("solomd-math-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let md = dir.join("doc.md");
        std::fs::write(
            &md,
            "行内 $a_1*b$ 与\n\n$$\\frac{1}{2}$$\n\n$$\\sum_{i=1}^n i$$\n",
        )
        .unwrap();
        let typ = dir.join("doc.typ");
        if export_typst(&md, &typ).is_ok() {
            let source = std::fs::read_to_string(&typ).unwrap();
            assert!(source.contains("a_1"), "formula lost escapes: {source}");
            assert!(!source.contains("a\\_1"), "formula was escaped: {source}");
        }
        let docx = dir.join("doc.docx");
        if export_docx(&md, &docx).is_ok() {
            if let Ok(output) = std::process::Command::new("unzip")
                .args(["-p"])
                .arg(&docx)
                .arg("word/document.xml")
                .output()
                && output.status.success()
            {
                let xml = String::from_utf8_lossy(&output.stdout);
                assert!(xml.contains("oMath"), "docx has no OMML math: {xml:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn docx_and_epub_export_when_a_converter_exists() {
        if converter().is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("solomd-docx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let md = dir.join("doc.md");
        std::fs::write(&md, "# 标题\n\n中文正文。\n").unwrap();
        let docx = dir.join("doc.docx");
        export_docx(&md, &docx).unwrap();
        assert!(std::fs::read(&docx).unwrap().starts_with(b"PK"));

        let epub = dir.join("doc.epub");
        export_epub(&md, &epub).unwrap();
        assert!(std::fs::read(&epub).unwrap().starts_with(b"PK"));

        let typst = dir.join("doc.typ");
        export_typst(&md, &typst).unwrap();
        assert!(
            std::fs::read_to_string(&typst)
                .unwrap()
                .contains("中文正文")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn work_dir_is_the_target_directory() {
        assert_eq!(
            work_dir_for(Path::new("/tmp/doc.pdf")),
            PathBuf::from("/tmp")
        );
        // 只有文件名时退到临时目录，绝不留下空路径。
        assert_eq!(work_dir_for(Path::new("doc.pdf")), std::env::temp_dir());
    }

    #[test]
    fn pdf_engine_arg_is_an_absolute_path() {
        let Some(engine) = pdf_engine_arg() else {
            return;
        };
        let path = engine.trim_start_matches("--pdf-engine=");
        assert!(
            Path::new(path).is_absolute(),
            "engine must be absolute for a GUI launch: {engine}"
        );
    }

    /// 三个模板都必须能产出 PDF；不同模板的页边距不同，产物字节数也不同。
    #[test]
    fn every_template_renders() {
        if converter().is_none() || locate("typst").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("solomd-tpl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let md = dir.join("doc.md");
        std::fs::write(
            &md,
            "# 标题\n\n正文段落，包含**加粗**与 `代码`。\n\n## 二级\n\n- 一\n- 二\n",
        )
        .unwrap();
        let mut sizes = Vec::new();
        for template in [Template::Reading, Template::Print, Template::Manuscript] {
            let pdf = dir.join(format!("{}.pdf", template.key()));
            export_pdf_with(&md, &pdf, template).unwrap();
            let bytes = std::fs::read(&pdf).unwrap();
            assert!(bytes.starts_with(b"%PDF"), "{}", template.key());
            sizes.push((template.key(), bytes.len()));
        }
        // 手稿的页边距最大、字号最大，页面占用与阅读稿不同。
        assert!(
            sizes[0].1 != sizes[2].1,
            "templates must differ in layout: {sizes:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn template_keys_round_trip() {
        for template in [Template::Reading, Template::Print, Template::Manuscript] {
            assert_eq!(Template::from_key(template.key()), template);
        }
        assert_eq!(Template::from_key("unknown"), Template::Reading);
    }

    #[test]
    fn pdf_export_when_a_converter_exists() {
        if converter().is_none() || locate("typst").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("solomd-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let md = dir.join("doc.md");
        let pdf = dir.join("doc.pdf");
        std::fs::write(&md, "# 标题\n\n中文正文。\n").unwrap();
        export_pdf_with(&md, &pdf, Template::Reading).unwrap();
        let bytes = std::fs::read(&pdf).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
