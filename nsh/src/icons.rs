//! 工具栏图标：24×24 线性图标，描边取元素的文字色（`currentColor`），
//! 随主题明暗切换。
//!
//! 只放界面里重复出现的形状；单次使用的图形直接写在调用处会更好读时不要放进来。

use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;

/// 一个图标形状。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// 侧栏开关。
    PanelLeft,
    /// 最近文件。
    Clock,
    /// 打开文件。
    FolderOpen,
    /// 保存。
    Save,
    /// 专注模式。
    Focus,
    /// 打字机模式。
    Typewriter,
    /// 查找。
    Search,
    /// AI 写作。
    Sparkles,
    /// 源码模式。
    Code,
    /// 新建。
    Plus,
    /// 关闭。
    Close,
    /// 收起 / 返回。
    ChevronLeft,
    /// 无序列表。
    ListBullet,
    /// 有序列表。
    ListOrdered,
    /// 任务列表。
    ListTask,
    /// 引用块。
    Quote,
    /// 分隔线。
    Rule,
    /// 表格。
    Table,
    /// 图片。
    Image,
    /// 代码块。
    CodeBlock,
    /// 加粗。
    Bold,
    /// 斜体。
    Italic,
    /// 删除线。
    Strike,
    /// 阅读模式。
    Book,
    /// 复制为富文本。
    Copy,
    /// 分屏预览。
    Columns,
}

/// 图标的内联 SVG 源码；描边 1.75，圆头圆角，与文字一样粗细的观感。
fn markup(icon: Icon) -> &'static str {
    match icon {
        Icon::PanelLeft => {
            r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/>"#
        }
        Icon::Clock => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#,
        Icon::FolderOpen => {
            r#"<path d="m6 14 1.45-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.55 6a2 2 0 0 1-1.94 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/>"#
        }
        Icon::Save => {
            r#"<path d="M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7"/><path d="M7 3v4a1 1 0 0 0 1 1h7"/>"#
        }
        Icon::Focus => {
            r#"<path d="M8 3H5a2 2 0 0 0-2 2v3"/><path d="M16 3h3a2 2 0 0 1 2 2v3"/><path d="M21 16v3a2 2 0 0 1-2 2h-3"/><path d="M8 21H5a2 2 0 0 1-2-2v-3"/>"#
        }
        Icon::Typewriter => {
            r#"<path d="M4 6h16"/><path d="M7 12h10"/><path d="M5 18h14"/>"#
        }
        Icon::Search => r#"<circle cx="11" cy="11" r="7.5"/><path d="m20.5 20.5-4.2-4.2"/>"#,
        Icon::Sparkles => {
            r#"<path d="M12 3.5 13.7 8.3 18.5 10 13.7 11.7 12 16.5 10.3 11.7 5.5 10 10.3 8.3z"/><path d="M18.5 16.5 19.2 18.3 21 19 19.2 19.7 18.5 21.5 17.8 19.7 16 19 17.8 18.3z"/>"#
        }
        Icon::Code => r#"<path d="m9 6-6 6 6 6"/><path d="m15 6 6 6-6 6"/>"#,
        Icon::Plus => r#"<path d="M12 5v14"/><path d="M5 12h14"/>"#,
        Icon::Close => r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#,
        Icon::ChevronLeft => r#"<path d="m15 18-6-6 6-6"/>"#,
        Icon::ListBullet => {
            r#"<path d="M8 6h13"/><path d="M8 12h13"/><path d="M8 18h13"/><path d="M3.5 6h.01"/><path d="M3.5 12h.01"/><path d="M3.5 18h.01"/>"#
        }
        Icon::ListOrdered => {
            r#"<path d="M10 6h11"/><path d="M10 12h11"/><path d="M10 18h11"/><path d="M4 6h1v4"/><path d="M4 10h2"/><path d="M6 18H4c0-1 2-2 2-3s-1-1.5-2-1"/>"#
        }
        Icon::ListTask => {
            r#"<path d="m3 17 2 2 4-4"/><path d="m3 7 2 2 4-4"/><path d="M13 6h8"/><path d="M13 12h8"/><path d="M13 18h8"/>"#
        }
        Icon::Quote => {
            r#"<path d="M5 5v14"/><path d="M10 8h10"/><path d="M10 13h10"/><path d="M10 18h6"/>"#
        }
        Icon::Rule => r#"<path d="M5 12h14"/>"#,
        Icon::Table => {
            r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/><path d="M3 15h18"/><path d="M12 3v18"/>"#
        }
        Icon::Image => {
            r#"<rect width="18" height="18" x="3" y="3" rx="2"/><circle cx="9" cy="9" r="1.8"/><path d="m21 15-4.5-4.5L7 20"/>"#
        }
        Icon::CodeBlock => {
            r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="m10 9-2 3 2 3"/><path d="m14 9 2 3-2 3"/>"#
        }
        Icon::Bold => {
            r#"<path d="M6 12h9a4 4 0 0 1 0 8H7a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h7a4 4 0 0 1 0 8"/>"#
        }
        Icon::Italic => {
            r#"<path d="M19 4h-9"/><path d="M14 20H5"/><path d="m15 4-6 16"/>"#
        }
        Icon::Strike => {
            r#"<path d="M16 4H9a3 3 0 0 0-2.83 4"/><path d="M14 12a4 4 0 0 1 0 8H6"/><path d="M4 12h16"/>"#
        }
        Icon::Book => {
            r#"<path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>"#
        }
        Icon::Copy => {
            r#"<rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#
        }
        Icon::Columns => {
            r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M12 3v18"/>"#
        }
    }
}

/// `size` 见方的图标。颜色继承元素的文字色。
pub fn icon(icon: Icon, size: f32) -> impl IntoElement {
    let document = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
        markup(icon)
    );
    svg(ImageSrc::svg_markup(&document))
        .w(px(size))
        .h(px(size))
        .flex_shrink(0.0)
}
