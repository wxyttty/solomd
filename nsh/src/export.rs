//! 导出：Markdown → 带主题的独立 HTML；HTML → PDF（pandoc + typst）。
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
    let body =
        markdown::to_html_with_options(strip_front_matter(markdown), &markdown::Options::gfm())
            .unwrap_or_else(|error| format!("<pre>Markdown 解析失败：{error}</pre>"));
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

/// 找 pandoc；没有时返回 `None`。
pub fn pandoc_path() -> Option<PathBuf> {
    for candidate in [
        "/opt/homebrew/bin/pandoc",
        "/usr/local/bin/pandoc",
        "/usr/bin/pandoc",
    ] {
        if Path::new(candidate).is_file() {
            return Some(PathBuf::from(candidate));
        }
    }
    which("pandoc")
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Markdown 文件 → 目标格式。PDF 优先 pandoc + typst（中文已验证），
/// docx / epub / latex 由 pandoc 直接写。
pub fn export_document(
    markdown_path: &Path,
    target_path: &Path,
    format: &str,
) -> Result<(), String> {
    let pandoc = pandoc_path()
        .ok_or_else(|| "未找到 pandoc。安装后可用：brew install pandoc typst".to_string())?;
    let resource = markdown_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut command = Command::new(&pandoc);
    command
        .arg(markdown_path)
        .arg("-o")
        .arg(target_path)
        .arg("--resource-path")
        .arg(&resource)
        .arg("--standalone");
    if format == "pdf" {
        if which("typst").is_some() {
            command.arg("--pdf-engine=typst");
        }
    } else {
        command.arg("-t").arg(format);
    }
    let output = command
        .output()
        .map_err(|e| format!("启动 pandoc 失败：{e}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "pandoc 导出失败：{}",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

pub fn export_pdf(markdown_path: &Path, pdf_path: &Path) -> Result<(), String> {
    export_document(markdown_path, pdf_path, "pdf")
}

#[cfg(test)]
pub fn export_docx(markdown_path: &Path, docx_path: &Path) -> Result<(), String> {
    export_document(markdown_path, docx_path, "docx")
}

#[cfg(test)]
pub fn export_epub(markdown_path: &Path, epub_path: &Path) -> Result<(), String> {
    export_document(markdown_path, epub_path, "epub")
}

#[cfg(test)]
pub fn export_latex(markdown_path: &Path, latex_path: &Path) -> Result<(), String> {
    export_document(markdown_path, latex_path, "latex")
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
    fn docx_and_epub_export_when_pandoc_exists() {
        if pandoc_path().is_none() {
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

        let latex = dir.join("doc.tex");
        export_latex(&md, &latex).unwrap();
        assert!(
            std::fs::read_to_string(&latex)
                .unwrap()
                .contains("中文正文")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_export_when_pandoc_exists() {
        if pandoc_path().is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("solomd-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let md = dir.join("doc.md");
        let pdf = dir.join("doc.pdf");
        std::fs::write(&md, "# 标题\n\n中文正文。\n").unwrap();
        export_pdf(&md, &pdf).unwrap();
        let bytes = std::fs::read(&pdf).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
