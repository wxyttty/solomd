//! SoloMD：单文件极速 Markdown 编辑器。
//!
//! 第一版只保留 Typora 式主链路：打开一个 .md、所见即所得编辑、保存、
//! 最近文件、大纲与字数。AI 写作能力在后续模块接入。

mod ai;
mod ai_review;
mod callout;
mod code_block;
mod document;
mod draft;
mod export;
mod fold;
mod footnote;
mod highlight;
mod icons;
mod image_view;
mod math_nodes;
mod rich_autopair;
mod rich_fold;
mod math_render;
mod mathml;
mod mermaid;
pub mod settings;
mod toc;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use ai::{Action, AiEvent, AiRequest};
use icons::{Icon, icon};
use document::{Document, OutlineItem, Stats};
use nsh_base::button;
use nsh_base::editor::{EditorClasses, editor};
use nsh_base::input;
use nsh_base::{MarkdownOptions, MenuButtonItem, TextViewClasses, menu_button, text_view};
use nsh_base::rich_editor::view::{
    PartStyles, RichEditorChange, RichEditorClasses, RichEditorPastedFiles, RichEditorSelection,
    RichEditorStyles, RichEditorTableMenu, rich_editor,
};
use nsh_base::theme;
use nsh_core::desktop::{MenuRole, TitleBarOptions, TitleBarStyle, WindowAttributes};
use nsh_core::element::desktop::{
    MenuItem, current_window, popup_menu_at, set_application_menu, title_bar,
};
use nsh_core::element::set_color_scheme;
use nsh_core::element::{Interactive, next_open_files, on_key, on_key_with};
use nsh_core::keymap::{OverFocused, When};
use nsh_core::file_dialog::{FileDialog, FileFilter};
use nsh_core::platform::Appearance;
use nsh_core::prelude::*;
use settings::Settings;

#[nsh_core::element::native_module("solomd/native")]
fn native(_registry: &mut nsh_core::element::Registry) {}

static INITIAL_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
static ACTIVATION_SCHEDULED: OnceLock<()> = OnceLock::new();
/// 只在进程内第一次激活时把窗口居中，避免启动期间的重复激活覆盖用户摆好的位置。
static ACTIVATION_CENTERED: OnceLock<()> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AiState {
    Idle,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarKind {
    Outline,
    Recent,
}

struct TabState {
    /// 非活动标签持有自己的 Document；活动标签的 Document 在 App 的 `doc` 里。
    doc: Option<Document>,
    /// 懒加载标签的路径：首次切换过去时才打开，启动不为每个会话标签解析 Markdown。
    path: Option<PathBuf>,
    /// 切换标签时保留外层滚动位置。
    scroll: f32,
    /// 切换标签时保留源码模式。
    source: bool,
    /// 切换标签时保留源码与预览分屏。
    split: bool,
}

impl TabState {
    fn new(doc: Option<Document>, path: Option<PathBuf>) -> Self {
        Self {
            doc,
            path,
            scroll: 0.0,
            source: false,
            split: false,
        }
    }
}

#[derive(Clone, PartialEq)]
struct TabView {
    label: String,
    dirty: bool,
}

/// 命令面板的一项：标签、快捷键提示、检索关键词与执行动作。
struct PaletteCommand {
    label: &'static str,
    shortcut: &'static str,
    keywords: &'static str,
    run: Rc<dyn Fn()>,
}

/// 设置中心的可选项：显示名、选中判断与执行动作。
struct SettingChoice {
    label: &'static str,
    active: Rc<dyn Fn() -> bool>,
    run: Rc<dyn Fn()>,
}

/// 设置中心的一行：分组、名称、检索关键词与一组互斥选项。
struct SettingRow {
    section: &'static str,
    label: &'static str,
    keywords: &'static str,
    choices: Vec<SettingChoice>,
}

/// 导航历史上的一个位置：跨标签、跨源码/富文本。
#[derive(Clone, Debug)]
struct HistoryEntry {
    tab: usize,
    path: Option<PathBuf>,
    pos: usize,
    source: bool,
    line: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct SelectionInfo {
    from: usize,
    to: usize,
    empty: bool,
    text: String,
}

/// `main` 在挂载根组件前写入启动参数（Finder 打开或命令行路径）。
pub fn set_initial_path(path: Option<PathBuf>) {
    let _ = INITIAL_PATH.set(path);
}

#[component]
pub fn App() -> impl IntoElement {
    let settings = Rc::new(RefCell::new(Settings::load()));
    set_color_scheme(match settings.borrow().appearance.as_str() {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        _ => Appearance::System,
    });
    if settings.borrow().theme == "custom" {
        if let Some(json) = settings.borrow().theme_json.as_deref() {
            apply_theme_json(json);
        } else {
            apply_theme("cobalt");
        }
    } else {
        apply_theme(&settings.borrow().theme);
    }
    crate::math_nodes::set_base_size(settings.borrow().font_size);
    let initial = INITIAL_PATH.get().cloned().flatten();
    let persist_session = !running_tests();
    let session_enabled =
        persist_session && initial.is_none() && !settings.borrow().session.is_empty();
    let mut startup_paths: Vec<PathBuf> = match &initial {
        Some(path) => vec![path.clone()],
        None if session_enabled => settings
            .borrow()
            .session
            .iter()
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .collect(),
        None => Vec::new(),
    };
    let session_active = if initial.is_some() {
        0
    } else {
        settings
            .borrow()
            .session_active
            .min(startup_paths.len().saturating_sub(1))
    };
    let mut initial_error = None;
    // 只解析活动标签，其余标签在切换时打开：会话恢复的启动时间不随标签数线性增长。
    let mut slots: Vec<Option<Document>> = startup_paths.iter().map(|_| None).collect();
    let active_index = session_active.min(slots.len().saturating_sub(1));
    if let Some(path) = startup_paths.get(active_index) {
        match Document::open(path) {
            Ok(doc) => slots[active_index] = Some(doc),
            Err(error) if initial.is_some() => initial_error = Some(error),
            Err(_) => {}
        }
    }
    if slots.is_empty() {
        slots.push(None);
    }
    // 崩溃恢复草稿：有草稿的标签用草稿内容变脏恢复，未命名草稿单独成标签。
    let mut recovered = 0usize;
    let mut untitled_draft: Option<Document> = None;
    for draft in crate::draft::load() {
        let target = draft
            .path
            .as_deref()
            .map(PathBuf::from)
            .filter(|path| path.is_file());
        let Ok(restored) = Document::restore_draft(target.clone(), draft.text) else {
            continue;
        };
        match target {
            Some(path) => {
                if let Some(index) = startup_paths.iter().position(|p| p == &path) {
                    slots[index] = Some(restored);
                } else {
                    startup_paths.push(path);
                    slots.push(Some(restored));
                }
            }
            None if untitled_draft.is_none() => untitled_draft = Some(restored),
            None => {}
        }
        recovered += 1;
    }
    let initial_doc = if startup_paths.is_empty()
        && let Some(draft) = untitled_draft.take()
    {
        draft
    } else {
        slots
            .get_mut(active_index)
            .and_then(Option::take)
            .unwrap_or_else(Document::new)
    };
    if initial.is_some()
        && initial_error.is_none()
        && let Some(path) = &initial
    {
        settings.borrow_mut().touch_recent(path);
        settings.borrow().save();
    }

    let start_page = initial_doc.path.is_none();
    let doc = Rc::new(RefCell::new(initial_doc));
    let doc_path = signal(doc.borrow().path.clone());
    let last_path = signal(doc.borrow().path.clone());
    let last_mtime = signal(doc.borrow().path.as_deref().and_then(modified_at));
    let dirty = signal(doc.borrow().dirty);
    let line_ending = signal(doc.borrow().eol());
    let encoding = signal(doc.borrow().encoding_name());
    let outline = signal(doc.borrow().outline());
    let stats = signal(doc.borrow().word_stats());
    // 字数统计要扫全文：连续输入时合并成一次，避免每个按键都全量扫描。
    let stats_token = Rc::new(Cell::new(0u64));
    let recent = signal(settings.borrow().recent.clone());
    // 启动页显示最近/大纲；打开有路径的文档后自动收起，仍可用「最近」按钮展开。
    let sidebar = signal(start_page);
    let sidebar_kind = signal(SidebarKind::Recent);
    let focus_mode = signal(settings.borrow().focus_mode);
    let typewriter = signal(settings.borrow().typewriter);
    let editor_scroll = element_ref();
    let source_editor = component_ref::<nsh_base::Editor>();
    let scroll_offset = signal(0.0f32);
    let scroll_viewport = signal(680.0f32);
    let scroll_content = signal(0.0f32);
    let message = signal(initial_error);
    if recovered > 0 {
        message.set(Some(format!(
            "已从崩溃草稿恢复 {recovered} 个标签；保存或关闭后草稿清除"
        )));
    }
    let export_running = signal(false);
    let revision = signal(0u64);
    let width = signal(settings.borrow().reading_width);
    let font_size = signal(settings.borrow().font_size);
    let line_height = signal(settings.borrow().line_height);
    let theme_name = signal(settings.borrow().theme.clone());
    let appearance_mode = signal(settings.borrow().appearance.clone());
    let source_mode = signal(false);
    let source_text = signal(SharedString::default());
    let split_view = signal(false);
    let preview_rev = signal(0u64);
    let preview_error = signal(None::<String>);
    let preview_doc = Rc::new(RefCell::new(Document::new()));
    let rebuild_preview: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let preview_doc = preview_doc.clone();
        move || {
            let path = doc.borrow().path.clone();
            let text = source_text.get_untracked().to_string();
            match Document::preview(path, text) {
                Ok(next) => {
                    *preview_doc.borrow_mut() = next;
                    preview_error.set(None);
                }
                Err(error) => preview_error.set(Some(error)),
            }
            preview_rev.update(|rev| *rev += 1);
        }
    });
    let selection = signal(SelectionInfo {
        empty: true,
        ..SelectionInfo::default()
    });
    let current_heading = signal(None::<usize>);
    let update_heading: Rc<dyn Fn()> = Rc::new({
        let outline = outline;
        let selection = selection;
        let current_heading = current_heading;
        move || {
            let caret = selection.get_untracked().from;
            let items = outline.get_untracked();
            let found = items.iter().rposition(|item| item.pos <= caret);
            // 光标停在第一个标题之前时算作第一节，否则刚打开文档时大纲全灭。
            current_heading.set(found.or_else(|| (!items.is_empty()).then_some(0)));
        }
    });
    let find_open = signal(false);
    let find_query = signal(String::new());
    let find_replace = signal(String::new());
    let find_case = signal(false);
    let find_regex = signal(false);
    let find_whole = signal(false);
    // 选区范围：按下「选区」时从编辑器选区抓一次，正文一改就失效。
    let find_scope = signal(None::<(usize, usize)>);
    let find_scope_on = signal(false);
    let find_error = signal(None::<String>);
    let find_matches = signal(Vec::<(usize, usize)>::new());
    let find_active = signal(0usize);
    let external_conflict = signal(false);
    let cursor_line = signal(1usize);
    let cursor_column = signal(1usize);
    let quick_open = signal(false);
    let shortcuts_open = signal(false);
    let command_open = signal(false);
    let command_query = signal(String::new());
    let settings_open = signal(false);
    let settings_query = signal(String::new());
    let quick_query = signal(String::new());
    let quick_results = signal(Vec::<String>::new());
    let lightbox = signal(None::<String>);
    let math_edit = signal(None::<crate::math_nodes::MathEditTarget>);
    let math_draft = signal(String::new());
    let mermaid_view = signal(None::<String>);
    let mermaid_zoom = signal(1.0f32);
    crate::image_view::install(lightbox);
    crate::math_nodes::install_editor(math_edit, math_draft);
    crate::mermaid::install_viewer(mermaid_view);
    // PDF 排版模板：随设置持久化，导出与打印预览共用同一个值。
    let template = signal(crate::export::Template::from_key(&settings.borrow().pdf_template));
    let ai_open = signal(false);
    let ai_settings_open = signal(false);
    let ai_state = signal(AiState::Idle);
    let ai_result = signal(String::new());
    let ai_error = signal(None::<String>);
    let ai_action = signal(None::<Action>);
    let ai_gen = signal(0u64);
    let ai_provider = signal(settings.borrow().ai.provider.clone());
    let ai_base_url = signal(settings.borrow().ai.base_url.clone());
    let ai_model = signal(settings.borrow().ai.model.clone());
    let ai_key = signal(String::new());
    let ai_key_saved = signal(false);
    let ai_settings_error = signal(None::<String>);
    let ai_review = signal(false);
    let ai_target_from = signal(0usize);
    let ai_target_to = signal(0usize);
    let ai_original = signal(String::new());
    let ai_owner = nsh_core::element::Owner::current();

    let ai_busy: Rc<dyn Fn() -> bool> =
        Rc::new(move || ai_state.get_untracked() == AiState::Running || ai_review.get_untracked());

    let initial_tab_path = doc.borrow().path.clone();
    let initial_tab_dirty = doc.borrow().dirty;
    let mut initial_tabs: Vec<TabState> = startup_paths
        .drain(..)
        .zip(slots)
        .map(|(path, doc)| TabState::new(doc, Some(path)))
        .collect();
    if initial_tabs.is_empty() {
        initial_tabs.push(TabState::new(None, None));
    }
    if let Some(draft) = untitled_draft.take() {
        initial_tabs.push(TabState::new(Some(draft), None));
    }
    let tabs = Rc::new(RefCell::new(initial_tabs));
    let active_tab = signal(active_index);
    let tab_generation = signal(0u64);
    let initial_views = tabs
        .borrow()
        .iter()
        .enumerate()
        .map(|(index, tab)| {
            let (path, dirty) = if index == active_index {
                (initial_tab_path.clone(), initial_tab_dirty)
            } else {
                match &tab.doc {
                    Some(doc) => (doc.path.clone(), doc.dirty),
                    None => (tab.path.clone(), false),
                }
            };
            TabView {
                label: tab_label(path.as_deref()),
                dirty,
            }
        })
        .collect::<Vec<_>>();
    let tab_views = signal(initial_views);

    let refresh: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let update_heading = update_heading.clone();
        let stats_token = stats_token.clone();
        move || {
            {
                let doc = doc.borrow();
                doc_path.set(doc.path.clone());
                dirty.set(doc.dirty);
                line_ending.set(doc.eol());
                encoding.set(doc.encoding_name());
                // 大纲只服务侧栏；收起时不扫全文，切模式才不至于等一次遍历。
                if sidebar.get_untracked() {
                    outline.set(doc.outline());
                }
                update_heading();
            }
            let token = stats_token.get() + 1;
            stats_token.set(token);
            let doc = doc.clone();
            let stats_token = stats_token.clone();
            set_timeout(Duration::from_millis(200), move || {
                if stats_token.get() != token {
                    return;
                }
                stats.set(doc.borrow().word_stats());
            });
        }
    });

    let refresh_tab_views: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let tabs = tabs.clone();
        let settings = settings.clone();
        move || {
            let active = active_tab.get_untracked();
            let current = doc.borrow();
            let views = tabs
                .borrow()
                .iter()
                .enumerate()
                .map(|(index, tab)| {
                    let (path, dirty) = if index == active {
                        (current.path.clone(), current.dirty)
                    } else {
                        match &tab.doc {
                            Some(doc) => (doc.path.clone(), doc.dirty),
                            None => (tab.path.clone(), false),
                        }
                    };
                    TabView {
                        label: tab_label(path.as_deref()),
                        dirty,
                    }
                })
                .collect();
            tab_views.set(views);
            if persist_session {
                let mut paths = Vec::new();
                let mut active_pos = 0;
                for (index, tab) in tabs.borrow().iter().enumerate() {
                    let path = if index == active {
                        current.path.clone()
                    } else {
                        tab.doc
                            .as_ref()
                            .and_then(|doc| doc.path.clone())
                            .or_else(|| tab.path.clone())
                    };
                    if let Some(path) = path {
                        if index == active {
                            active_pos = paths.len();
                        }
                        paths.push(path.to_string_lossy().to_string());
                    }
                }
                let mut settings = settings.borrow_mut();
                settings.session = paths;
                settings.session_active = active_pos;
                settings.save();
            }
        }
    });

    refresh_tab_views();

    let store_active: Rc<dyn Fn()> = refresh_tab_views.clone();

    let load_tab: Rc<dyn Fn(usize)> = Rc::new({
        let doc = doc.clone();
        let tabs = tabs.clone();
        let refresh = refresh.clone();
        let refresh_tab_views = refresh_tab_views.clone();
        let rebuild_preview = rebuild_preview.clone();
        let ai_busy = ai_busy.clone();
        move |index: usize| {
            if index == active_tab.get_untracked() {
                return;
            }
            if ai_busy() {
                message.set(Some("先完成或取消当前 AI 请求".into()));
                return;
            }
            let old = active_tab.get_untracked();
            if let Some(tab) = tabs.borrow_mut().get_mut(old) {
                tab.scroll = scroll_offset.get_untracked();
                tab.source = source_mode.get_untracked();
                tab.split = split_view.get_untracked();
            }
            let (target, target_scroll, target_source, target_split) = {
                let mut list = tabs.borrow_mut();
                let Some(tab) = list.get_mut(index) else {
                    return;
                };
                let target = match tab.doc.take() {
                    Some(doc) => doc,
                    None => {
                        let Some(path) = tab.path.clone() else {
                            return;
                        };
                        match Document::open(&path) {
                            Ok(doc) => doc,
                            Err(error) => {
                                message.set(Some(error));
                                return;
                            }
                        }
                    }
                };
                (target, tab.scroll, tab.source, tab.split)
            };
            let current = std::mem::replace(&mut *doc.borrow_mut(), target);
            if let Some(tab) = tabs.borrow_mut().get_mut(old) {
                tab.doc = Some(current);
            }
            active_tab.set(index);
            tab_generation.update(|generation| *generation += 1);
            if doc.borrow().path.is_none() {
                sidebar.set(true);
                sidebar_kind.set(SidebarKind::Recent);
                sidebar_kind.set(SidebarKind::Recent);
            } else {
                sidebar.set(false);
            }
            source_mode.set(target_source);
            split_view.set(target_split);
            if target_source {
                source_text.set(doc.borrow().current_markdown().unwrap_or_default().into());
            } else {
                source_text.set(SharedString::default());
            }
            if target_source && target_split {
                rebuild_preview();
            }
            scroll_offset.set(target_scroll);
            find_open.set(false);
            find_matches.set(Vec::new());
            find_active.set(0);
            cursor_line.set(1);
            cursor_column.set(1);
            external_conflict.set(false);
            ai_review.set(false);
            revision.update(|revision| *revision += 1);
            refresh();
            refresh_tab_views();
            doc.borrow().session.focus();
            // 等新编辑器完成布局后再恢复外层滚动位置。
            set_timeout(Duration::from_millis(80), move || {
                editor_scroll.scroll_to(point(px(0.0), px(target_scroll.max(0.0))), false);
            });
        }
    });

    let switch_tab: Rc<dyn Fn(usize)> = Rc::new({
        let load_tab = load_tab.clone();
        move |index: usize| load_tab(index)
    });

    let close_active_tab: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let tabs = tabs.clone();
        let refresh = refresh.clone();
        let refresh_tab_views = refresh_tab_views.clone();
        let rebuild_preview = rebuild_preview.clone();
        let ai_busy = ai_busy.clone();
        move || {
            if ai_busy() {
                message.set(Some("先完成或取消当前 AI 请求".into()));
                return;
            }
            if source_mode.get_untracked()
                && let Err(error) = doc.borrow_mut().end_source()
            {
                message.set(Some(error));
                return;
            }
            if doc.borrow().dirty {
                if doc.borrow().path.is_none() {
                    message.set(Some("未命名标签页还有未保存内容，请先保存".into()));
                    return;
                }
                if let Err(error) = doc.borrow_mut().save() {
                    if doc.borrow().disk_changed() {
                        external_conflict.set(true);
                    }
                    message.set(Some(error));
                    return;
                }
            }
            let index = active_tab.get_untracked();
            tabs.borrow_mut().remove(index);
            let mut next_scroll = 0.0;
            let mut next_source = false;
            let mut next_split = false;
            if tabs.borrow().is_empty() {
                *doc.borrow_mut() = Document::new();
                tabs.borrow_mut().push(TabState::new(None, None));
                active_tab.set(0);
                sidebar.set(true);
            } else {
                let next = index.min(tabs.borrow().len() - 1);
                let (target, scroll, source, split) = {
                    let mut list = tabs.borrow_mut();
                    let tab = list.get_mut(next).expect("inactive tab");
                    let target = match tab.doc.take() {
                        Some(doc) => doc,
                        None => tab
                            .path
                            .as_deref()
                            .and_then(|path| Document::open(path).ok())
                            .unwrap_or_else(Document::new),
                    };
                    (target, tab.scroll, tab.source, tab.split)
                };
                *doc.borrow_mut() = target;
                active_tab.set(next);
                next_scroll = scroll;
                next_source = source;
                next_split = split;
                if doc.borrow().path.is_none() {
                    sidebar.set(true);
                    sidebar_kind.set(SidebarKind::Recent);
                } else {
                    sidebar.set(false);
                }
            }
            tab_generation.update(|generation| *generation += 1);
            source_mode.set(next_source);
            split_view.set(next_split);
            if next_source {
                source_text.set(doc.borrow().current_markdown().unwrap_or_default().into());
            } else {
                source_text.set(SharedString::default());
            }
            if next_source && next_split {
                rebuild_preview();
            }
            scroll_offset.set(next_scroll);
            find_open.set(false);
            find_matches.set(Vec::new());
            find_active.set(0);
            cursor_line.set(1);
            cursor_column.set(1);
            external_conflict.set(false);
            ai_review.set(false);
            revision.update(|revision| *revision += 1);
            refresh();
            refresh_tab_views();
            set_timeout(Duration::from_millis(80), move || {
                editor_scroll.scroll_to(point(px(0.0), px(next_scroll.max(0.0))), false);
            });
        }
    });

    let close_tab: Rc<dyn Fn(usize)> = Rc::new({
        let tabs = tabs.clone();
        let close_active_tab = close_active_tab.clone();
        let refresh_tab_views = refresh_tab_views.clone();
        move |index: usize| {
            if index == active_tab.get_untracked() {
                close_active_tab();
                return;
            }
            let mut list = tabs.borrow_mut();
            let Some(tab) = list.get_mut(index) else {
                return;
            };
            if let Some(doc) = tab.doc.as_mut()
                && doc.dirty
            {
                if doc.path.is_none() {
                    message.set(Some("未命名标签页还有未保存内容，请先保存".into()));
                    return;
                }
                if let Err(error) = doc.save() {
                    message.set(Some(error));
                    return;
                }
            }
            list.remove(index);
            drop(list);
            if index < active_tab.get_untracked() {
                active_tab.update(|active| *active -= 1);
            }
            refresh_tab_views();
        }
    });

    let open_doc: Rc<dyn Fn(PathBuf)> = Rc::new({
        let doc = doc.clone();
        let settings = settings.clone();
        let refresh = refresh.clone();
        let tabs = tabs.clone();
        let store_active = store_active.clone();
        let load_tab = load_tab.clone();
        let switch_tab = switch_tab.clone();
        let refresh_tab_views = refresh_tab_views.clone();
        let ai_busy = ai_busy.clone();
        move |path: PathBuf| {
            if ai_busy() {
                message.set(Some("先完成或取消当前 AI 请求".into()));
                return;
            }
            if doc
                .borrow()
                .path
                .as_deref()
                .is_some_and(|open| same_file(open, &path))
            {
                doc.borrow().session.focus();
                return;
            }
            if let Some(index) = tabs.borrow().iter().position(|tab| {
                tab.doc
                    .as_ref()
                    .and_then(|doc| doc.path.as_deref())
                    .or(tab.path.as_deref())
                    .is_some_and(|open| same_file(open, &path))
            }) {
                switch_tab(index);
                return;
            }
            let opened = match Document::open(&path) {
                Ok(doc) => doc,
                Err(error) => {
                    message.set(Some(error));
                    return;
                }
            };
            store_active();
            // 启动时空的「未命名」标签直接换成打开的文件，不留一个空标签。
            let reuse_empty = doc.borrow().path.is_none()
                && !doc.borrow().dirty
                && doc.borrow().word_stats().words == 0;
            if reuse_empty {
                *doc.borrow_mut() = opened;
                tab_generation.update(|generation| *generation += 1);
                scroll_offset.set(0.0);
                find_open.set(false);
                find_matches.set(Vec::new());
                find_active.set(0);
                cursor_line.set(1);
                cursor_column.set(1);
                external_conflict.set(false);
                ai_review.set(false);
                refresh();
                refresh_tab_views();
                settings.borrow_mut().touch_recent(&path);
                settings.borrow().save();
                recent.set(settings.borrow().recent.clone());
                message.set(None);
                doc.borrow().session.focus();
                return;
            }
            let index = tabs.borrow().len();
            tabs.borrow_mut()
                .push(TabState::new(Some(opened), Some(path.clone())));
            refresh_tab_views();
            settings.borrow_mut().touch_recent(&path);
            settings.borrow().save();
            recent.set(settings.borrow().recent.clone());
            message.set(None);
            load_tab(index);
        }
    });

    let reload_now: Rc<dyn Fn(PathBuf)> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        let refresh_tab_views = refresh_tab_views.clone();
        let ai_busy = ai_busy.clone();
        move |path: PathBuf| {
            if ai_busy() {
                message.set(Some("先完成或取消当前 AI 请求".into()));
                return;
            }
            let result = doc.borrow_mut().open_path(&path);
            match result {
                Ok(()) => {
                    source_mode.set(false);
                    split_view.set(false);
                    source_text.set(SharedString::default());
                    find_open.set(false);
                    find_matches.set(Vec::new());
                    find_active.set(0);
                    external_conflict.set(false);
                    message.set(Some("已重新载入".into()));
                    revision.update(|r| *r += 1);
                    refresh();
                    refresh_tab_views();
                }
                Err(error) => message.set(Some(error)),
            }
        }
    });

    let reload_doc: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let reload_now = reload_now.clone();
        let ai_busy = ai_busy.clone();
        move || {
            if ai_busy() {
                message.set(Some("先完成或取消当前 AI 请求".into()));
                return;
            }
            let Some(path) = doc.borrow().path.clone() else {
                message.set(Some("当前没有可重新载入的文件".into()));
                return;
            };
            if !doc.borrow().dirty {
                reload_now(path);
                return;
            }
            let reload_now = reload_now.clone();
            spawn(async move {
                let options = nsh_base::AlertDialogOptions {
                    title: Some("重新载入".into()),
                    description: Some("磁盘内容会替换当前文档，未保存修改将丢失。".into()),
                    actions: vec![
                        nsh_base::AlertDialogAction {
                            label: "取消".into(),
                            role: nsh_base::AlertDialogRole::Cancel,
                            id: "cancel".into(),
                        },
                        nsh_base::AlertDialogAction {
                            label: "重新载入".into(),
                            role: nsh_base::AlertDialogRole::Destructive,
                            id: "reload".into(),
                        },
                    ],
                    ..nsh_base::AlertDialogOptions::default()
                };
                if let Ok(result) = nsh_base::AlertDialog::show(options).await
                    && result.action.as_deref() == Some("reload")
                {
                    reload_now(path);
                }
            });
        }
    });

    let open_dialog: Rc<dyn Fn()> = Rc::new({
        let open_doc = open_doc.clone();
        move || {
            let picked = FileDialog::new()
                .filter(FileFilter::new(
                    "Markdown",
                    ["md", "markdown", "mdown", "mkd"],
                ))
                .open_file();
            let open_doc = open_doc.clone();
            let message = message;
            spawn(async move {
                match picked.await {
                    Ok(Some(path)) => open_doc(path),
                    Ok(None) => {}
                    Err(error) => message.set(Some(format!("打开对话框失败：{error}"))),
                }
            });
        }
    });

    let save_to: Rc<dyn Fn(PathBuf)> = Rc::new({
        let doc = doc.clone();
        let settings = settings.clone();
        let refresh = refresh.clone();
        let store_active = store_active.clone();
        move |path: PathBuf| {
            let result = doc.borrow_mut().save_as(&path);
            match result {
                Ok(()) => {
                    settings.borrow_mut().touch_recent(&path);
                    settings.borrow().save();
                    recent.set(settings.borrow().recent.clone());
                    sidebar.set(false);
                    external_conflict.set(false);
                    message.set(None);
                    refresh();
                }
                Err(e) => message.set(Some(e)),
            }
        }
    });

    let save_as_dialog: Rc<dyn Fn()> = Rc::new({
        let save_to = save_to.clone();
        move || {
            let suggested = doc_path
                .get_untracked()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                .unwrap_or_else(|| "未命名.md".into());
            let picked = FileDialog::new()
                .file_name(suggested)
                .filter(FileFilter::new("Markdown", ["md", "markdown"]))
                .save_file();
            let save_to = save_to.clone();
            let message = message;
            spawn(async move {
                match picked.await {
                    Ok(Some(path)) => save_to(path),
                    Ok(None) => {}
                    Err(error) => message.set(Some(format!("保存对话框失败：{error}"))),
                }
            });
        }
    });

    let export_html: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            if export_running.get() {
                return;
            }
            let (markdown, stem, base_dir) = {
                let doc = doc.borrow();
                let markdown = match doc.current_markdown() {
                    Ok(markdown) => markdown,
                    Err(error) => {
                        message.set(Some(error));
                        return;
                    }
                };
                let stem = doc
                    .path
                    .as_ref()
                    .and_then(|path| path.file_stem())
                    .map(|stem| stem.to_string_lossy().to_string())
                    .unwrap_or_else(|| "未命名".into());
                let base_dir = doc
                    .path
                    .as_ref()
                    .and_then(|path| path.parent())
                    .map(Path::to_path_buf);
                (markdown, stem, base_dir)
            };
            let picked = FileDialog::new()
                .file_name(format!("{stem}.html"))
                .filter(FileFilter::new("HTML", ["html"]))
                .save_file();
            let message = message;
            spawn(async move {
                let path = match picked.await {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(error) => {
                        message.set(Some(format!("保存对话框失败：{error}")));
                        return;
                    }
                };
                export_running.set(true);
                message.set(Some("正在导出 HTML…".into()));
                let dark = nsh_core::element::dark();
                let target = path.clone();
                let title = stem.clone();
                let result = nsh_core::element::blocking(move || {
                    crate::export::write_html(&target, &markdown, &title, dark, base_dir.as_deref())
                })
                .await
                .map_err(|error| format!("导出任务失败：{error}"))
                .and_then(|result| result);
                export_running.set(false);
                match result {
                    Ok(()) => message.set(Some(format!("已导出 HTML：{}", path.display()))),
                    Err(error) => message.set(Some(error)),
                }
            });
        }
    });

    // PDF 用哪个模板排版由菜单里的「排版模板」决定，导出与打印预览共用。
    let export_pdf: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            if export_running.get() {
                return;
            }
            let (markdown, source_path) = {
                let doc = doc.borrow();
                let markdown = match doc.current_markdown() {
                    Ok(markdown) => markdown,
                    Err(error) => {
                        message.set(Some(error));
                        return;
                    }
                };
                (markdown, doc.path.clone())
            };
            let Some(source_path) = source_path else {
                message.set(Some("先保存文档，再导出 PDF".into()));
                return;
            };
            let stem = source_path
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_else(|| "未命名".into());
            let chosen = template.get();
            let picked = FileDialog::new()
                .file_name(format!("{stem}.pdf"))
                .filter(FileFilter::new("PDF", ["pdf"]))
                .save_file();
            let message = message;
            spawn(async move {
                let path = match picked.await {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(error) => {
                        message.set(Some(format!("保存对话框失败：{error}")));
                        return;
                    }
                };
                export_running.set(true);
                message.set(Some(format!("正在按「{}」排版…", chosen.label())));
                let target = path.clone();
                let result = nsh_core::element::blocking(move || {
                    let dir = source_path.parent().unwrap_or_else(|| Path::new("."));
                    let temp = dir.join(format!(".solomd-export-{}.md", std::process::id()));
                    if let Err(error) = std::fs::write(&temp, markdown) {
                        return Err(format!("写入临时文件失败：{error}"));
                    }
                    let result = crate::export::export_pdf_with(&temp, &target, chosen);
                    let _ = std::fs::remove_file(&temp);
                    result
                })
                .await
                .map_err(|error| format!("导出任务失败：{error}"))
                .and_then(|result| result);
                export_running.set(false);
                match result {
                    Ok(()) => message.set(Some(format!("已导出 PDF：{}", path.display()))),
                    Err(error) => message.set(Some(error)),
                }
            });
        }
    });

    let export_docx = file_export(doc.clone(), message, export_running, "docx", "docx", "Word");
    let export_epub = file_export(doc.clone(), message, export_running, "epub", "epub", "ePub");
    let export_typst = file_export(
        doc.clone(),
        message,
        export_running,
        "typst",
        "typ",
        "Typst",
    );

    let print_preview = print_preview(doc.clone(), message, export_running, template);

    let save: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        let save_as_dialog = save_as_dialog.clone();
        let store_active = store_active.clone();
        move || {
            let path = doc.borrow().path.clone();
            match path {
                Some(_) => {
                    let result = doc.borrow_mut().save();
                    match result {
                        Ok(_) => {
                            external_conflict.set(false);
                            message.set(None);
                            refresh();
                            store_active();
                        }
                        Err(error) => {
                            if !doc.borrow().disk_changed() {
                                message.set(Some(error));
                                return;
                            }
                            external_conflict.set(true);
                            message.set(Some(error));
                            let doc = doc.clone();
                            let save_as_dialog = save_as_dialog.clone();
                            let refresh = refresh.clone();
                            spawn(async move {
                                let options = nsh_base::AlertDialogOptions {
                                    title: Some("文件已在磁盘修改".into()),
                                    description: Some(
                                        "覆盖会丢失外部修改；另存为会保留两边内容。".into(),
                                    ),
                                    actions: vec![
                                        nsh_base::AlertDialogAction {
                                            label: "取消".into(),
                                            role: nsh_base::AlertDialogRole::Cancel,
                                            id: "cancel".into(),
                                        },
                                        nsh_base::AlertDialogAction {
                                            label: "另存为…".into(),
                                            role: nsh_base::AlertDialogRole::Default,
                                            id: "save_as".into(),
                                        },
                                        nsh_base::AlertDialogAction {
                                            label: "覆盖".into(),
                                            role: nsh_base::AlertDialogRole::Destructive,
                                            id: "overwrite".into(),
                                        },
                                    ],
                                    ..nsh_base::AlertDialogOptions::default()
                                };
                                match nsh_base::AlertDialog::show(options).await {
                                    Ok(result) => match result.action.as_deref() {
                                        Some("save_as") => save_as_dialog(),
                                        Some("overwrite") => {
                                            match doc.borrow_mut().save_overwrite() {
                                                Ok(_) => {
                                                    external_conflict.set(false);
                                                    message.set(None);
                                                    refresh();
                                                }
                                                Err(error) => message.set(Some(error)),
                                            }
                                        }
                                        _ => {}
                                    },
                                    Err(error) => {
                                        message.set(Some(format!("打开冲突对话框失败：{error:?}")))
                                    }
                                }
                            });
                        }
                    }
                }
                None => save_as_dialog(),
            }
        }
    });

    let new_doc: Rc<dyn Fn()> = Rc::new({
        let tabs = tabs.clone();
        let store_active = store_active.clone();
        let load_tab = load_tab.clone();
        let refresh_tab_views = refresh_tab_views.clone();
        let ai_busy = ai_busy.clone();
        move || {
            if ai_busy() {
                message.set(Some("先完成或取消当前 AI 请求".into()));
                return;
            }
            store_active();
            let index = tabs.borrow().len();
            tabs.borrow_mut()
                .push(TabState::new(Some(Document::new()), None));
            refresh_tab_views();
            load_tab(index);
        }
    });

    let paste_plain: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move || {
            let doc = doc.clone();
            let refresh = refresh.clone();
            spawn(async move {
                let text = clipboard_text().await;
                if text.is_empty() {
                    return;
                }
                let text = crate::math_nodes::normalize_latex_delimiters(&text);
                if doc.borrow().session.paste_text(&text) {
                    doc.borrow_mut().dirty = true;
                    refresh();
                } else {
                    message.set(Some("粘贴失败".into()));
                }
            });
        }
    });

    let repair_cjk: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move || {
            let result = doc.borrow_mut().repair_cjk_emphasis();
            match result {
                Ok(0) => message.set(Some("没有需要修复的中文加粗".into())),
                Ok(count) => {
                    refresh();
                    message.set(Some(format!("已修复 {count} 处中文加粗")));
                }
                Err(error) => message.set(Some(error)),
            }
        }
    });

    let insert_toc: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move || {
            let result = doc.borrow_mut().insert_toc();
            match result {
                Ok(()) => {
                    refresh();
                    doc.borrow().session.focus();
                }
                Err(error) => message.set(Some(error)),
            }
        }
    });

    let insert_table: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move || {
            let result = doc.borrow_mut().insert_table();
            match result {
                Ok(()) => {
                    refresh();
                    doc.borrow().session.focus();
                }
                Err(error) => message.set(Some(error)),
            }
        }
    });

    let insert_image: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move || {
            let picked = FileDialog::new()
                .filter(FileFilter::new(
                    "图片",
                    [
                        "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "heic", "avif",
                    ],
                ))
                .open_file();
            let doc = doc.clone();
            let refresh = refresh.clone();
            let message = message;
            spawn(async move {
                match picked.await {
                    Ok(Some(path)) => insert_images(&doc, &refresh, &message, vec![path]),
                    Ok(None) => {}
                    Err(error) => message.set(Some(format!("打开对话框失败：{error}"))),
                }
            });
        }
    });

    let format: Rc<dyn Fn(&'static str, serde_json::Value)> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move |name, args| {
            let result = doc.borrow_mut().run_command_args(name, args);
            match result {
                Ok(true) => {
                    refresh();
                    doc.borrow().session.focus();
                }
                Ok(false) => message.set(Some("当前光标位置不能执行这个格式".into())),
                Err(error) => message.set(Some(error)),
            }
        }
    });

    let table_row_before = table_command(doc.clone(), message, refresh.clone(), "addRowBefore");
    let table_row_after = table_command(doc.clone(), message, refresh.clone(), "addRowAfter");
    let table_delete_row = table_command(doc.clone(), message, refresh.clone(), "deleteRow");
    let table_column_before =
        table_command(doc.clone(), message, refresh.clone(), "addColumnBefore");
    let table_column_after = table_command(doc.clone(), message, refresh.clone(), "addColumnAfter");
    let table_delete_column = table_command(doc.clone(), message, refresh.clone(), "deleteColumn");
    let table_header = table_command(doc.clone(), message, refresh.clone(), "toggleHeaderRow");
    let table_merge = table_command(doc.clone(), message, refresh.clone(), "mergeCells");
    let table_split = table_command(doc.clone(), message, refresh.clone(), "splitCell");
    let table_delete = table_command(doc.clone(), message, refresh.clone(), "deleteTable");

    let table_menu: Rc<dyn Fn(&RichEditorTableMenu)> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        let table_row_before = table_row_before.clone();
        let table_row_after = table_row_after.clone();
        let table_delete_row = table_delete_row.clone();
        let table_column_before = table_column_before.clone();
        let table_column_after = table_column_after.clone();
        let table_delete_column = table_delete_column.clone();
        let table_header = table_header.clone();
        let table_merge = table_merge.clone();
        let table_split = table_split.clone();
        let table_delete = table_delete.clone();
        move |menu: &RichEditorTableMenu| {
            let mut items = Vec::new();
            if menu.row.is_some() {
                items.push(MenuItem::new("上方插入行").on_select({
                    let run = table_row_before.clone();
                    move || run()
                }));
                items.push(MenuItem::new("下方插入行").on_select({
                    let run = table_row_after.clone();
                    move || run()
                }));
                items.push(MenuItem::new("删除行").on_select({
                    let run = table_delete_row.clone();
                    move || run()
                }));
                // 行重排：NSH 的 moveTableRow 按整行搬移，带撤销。
                let row = menu.row.unwrap_or(0);
                let table = menu.table;
                let move_row = |to: i64, edge: &'static str| {
                    let doc = doc.clone();
                    let refresh = refresh.clone();
                    let message = message;
                    Rc::new(move || {
                        let target = i64::from(row) + to;
                        if target < 0 {
                            message.set(Some(edge.into()));
                            return;
                        }
                        let args = serde_json::json!({
                            "table": table,
                            "from": row,
                            "to": target,
                        });
                        match doc.borrow_mut().run_command_args("moveTableRow", args) {
                            Ok(true) => refresh(),
                            Ok(false) => message.set(Some(edge.into())),
                            Err(error) => message.set(Some(error)),
                        }
                    }) as Rc<dyn Fn()>
                };
                items.push(MenuItem::new("上移行").on_select({
                    let run = move_row(-1, "已经在第一行了");
                    move || run()
                }));
                items.push(MenuItem::new("下移行").on_select({
                    let run = move_row(1, "已经在最后一行了");
                    move || run()
                }));
            }
            if menu.column.is_some() {
                if !items.is_empty() {
                    items.push(MenuItem::separator());
                }
                items.push(MenuItem::new("左侧插入列").on_select({
                    let run = table_column_before.clone();
                    move || run()
                }));
                items.push(MenuItem::new("右侧插入列").on_select({
                    let run = table_column_after.clone();
                    move || run()
                }));
                items.push(MenuItem::new("删除列").on_select({
                    let run = table_delete_column.clone();
                    move || run()
                }));
                let column = menu.column.unwrap_or(0);
                let table = menu.table;
                let move_column = |to: i64, edge: &'static str| {
                    let doc = doc.clone();
                    let refresh = refresh.clone();
                    let message = message;
                    Rc::new(move || {
                        let target = i64::from(column) + to;
                        if target < 0 {
                            message.set(Some(edge.into()));
                            return;
                        }
                        let args = serde_json::json!({
                            "table": table,
                            "from": column,
                            "to": target,
                        });
                        match doc.borrow_mut().run_command_args("moveTableColumn", args) {
                            Ok(true) => refresh(),
                            Ok(false) => message.set(Some(edge.into())),
                            Err(error) => message.set(Some(error)),
                        }
                    }) as Rc<dyn Fn()>
                };
                items.push(MenuItem::new("左移列").on_select({
                    let run = move_column(-1, "已经在第一列了");
                    move || run()
                }));
                items.push(MenuItem::new("右移列").on_select({
                    let run = move_column(1, "已经在最后一列了");
                    move || run()
                }));
            }
            if !items.is_empty() {
                items.push(MenuItem::separator());
            }
            items.push(MenuItem::new("切换表头行").on_select({
                let run = table_header.clone();
                move || run()
            }));
            items.push(MenuItem::new("合并单元格").on_select({
                let run = table_merge.clone();
                move || run()
            }));
            items.push(MenuItem::new("拆分单元格").on_select({
                let run = table_split.clone();
                move || run()
            }));
            items.push(MenuItem::new("删除表格").on_select({
                let run = table_delete.clone();
                move || run()
            }));
            std::mem::drop(popup_menu_at(items, menu.bounds.origin));
        }
    });

    let toggle_sidebar: Rc<dyn Fn(SidebarKind)> = Rc::new({
        let settings = settings.clone();
        let doc = doc.clone();
        move |kind| {
            let next = !(sidebar.get() && sidebar_kind.get() == kind);
            sidebar.set(next);
            sidebar_kind.set(kind);
            settings.borrow_mut().show_sidebar = next;
            settings.borrow().save();
            // refresh 只在侧栏打开时算大纲；打开侧栏这一下必须补算，
            // 否则看到的是上次编辑留下的大纲。
            if next {
                outline.set(doc.borrow().outline());
            }
        }
    });

    let set_appearance: Rc<dyn Fn(Appearance)> = Rc::new({
        let settings = settings.clone();
        move |appearance: Appearance| {
            set_color_scheme(appearance);
            let name = match appearance {
                Appearance::Light => "light",
                Appearance::Dark => "dark",
                Appearance::System => "system",
            };
            appearance_mode.set(name.to_string());
            settings.borrow_mut().appearance = name.to_string();
            settings.borrow().save();
        }
    });

    let set_width: Rc<dyn Fn(f32)> = Rc::new({
        let settings = settings.clone();
        move |value: f32| {
            width.set(value);
            settings.borrow_mut().reading_width = value;
            settings.borrow().save();
        }
    });

    let set_font_size: Rc<dyn Fn(f32)> = Rc::new({
        let settings = settings.clone();
        move |value: f32| {
            font_size.set(value);
            crate::math_nodes::set_base_size(value);
            settings.borrow_mut().font_size = value;
            settings.borrow().save();
        }
    });

    let set_line_height: Rc<dyn Fn(f32)> = Rc::new({
        let settings = settings.clone();
        move |value: f32| {
            line_height.set(value);
            settings.borrow_mut().line_height = value;
            settings.borrow().save();
        }
    });

    let set_template: Rc<dyn Fn(crate::export::Template)> = Rc::new({
        let settings = settings.clone();
        move |value: crate::export::Template| {
            template.set(value);
            settings.borrow_mut().pdf_template = value.key().to_string();
            settings.borrow().save();
        }
    });

    let set_theme: Rc<dyn Fn(String)> = Rc::new({
        let settings = settings.clone();
        move |name: String| {
            if apply_theme(&name) {
                theme_name.set(name.clone());
                let mut settings = settings.borrow_mut();
                settings.theme = name;
                settings.theme_version = 2;
                settings.save();
            }
        }
    });

    let import_theme: Rc<dyn Fn()> = Rc::new({
        let settings = settings.clone();
        move || {
            let picked = FileDialog::new()
                .filter(FileFilter::new("主题 JSON", ["json"]))
                .open_file();
            let settings = settings.clone();
            spawn(async move {
                let path = match picked.await {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(error) => {
                        message.set(Some(format!("打开对话框失败：{error}")));
                        return;
                    }
                };
                let Ok(json) = fs::read_to_string(&path) else {
                    message.set(Some("读取主题文件失败".into()));
                    return;
                };
                match nsh_base::tokens_of(Some(&json)) {
                    Ok(tokens) => {
                        nsh_core::element::set_tokens(tokens);
                        settings.borrow_mut().theme = "custom".into();
                        settings.borrow_mut().theme_version = 2;
                        settings.borrow_mut().theme_json = Some(json);
                        settings.borrow().save();
                        message.set(Some("已导入配色".into()));
                    }
                    Err(error) => message.set(Some(format!("配色格式错误：{error}"))),
                }
            });
        }
    });

    let toggle_focus: Rc<dyn Fn()> = Rc::new({
        let settings = settings.clone();
        move || {
            let next = !focus_mode.get();
            focus_mode.set(next);
            settings.borrow_mut().focus_mode = next;
            settings.borrow().save();
        }
    });

    let toggle_typewriter: Rc<dyn Fn()> = Rc::new({
        let settings = settings.clone();
        move || {
            let next = !typewriter.get();
            typewriter.set(next);
            settings.borrow_mut().typewriter = next;
            settings.borrow().save();
        }
    });

    // 斜杠菜单：空段落输入 `/` 时浮在光标下方，选一项执行块命令。
    let slash_open = signal(false);
    let slash_query = signal(String::new());
    let slash_x = signal(0.0f32);
    let slash_y = signal(0.0f32);
    let slash_from = signal(0usize);
    let slash_head = signal(0usize);
    let close_slash: Rc<dyn Fn()> = Rc::new(move || {
        slash_open.set(false);
        slash_query.set(String::new());
    });

    let reading = signal(false);
    let toggle_reading: Rc<dyn Fn()> = Rc::new({
        move || {
            let next = !reading.get();
            if next && source_mode.get_untracked() {
                message.set(Some("先切回富文本，再进入阅读模式".into()));
                return;
            }
            reading.set(next);
            if next {
                find_open.set(false);
                focus_mode.set(false);
            }
            message.set(Some(
                if next {
                    "阅读模式：已锁定编辑（⌘⇧Y 退出）"
                } else {
                    "已退出阅读模式"
                }
                .into(),
            ));
            if !next {
                message.set(None);
            }
        }
    });

    let toggle_source: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        let ai_busy = ai_busy.clone();
        move || {
            if ai_busy() {
                message.set(Some("先完成或取消当前 AI 请求".into()));
                return;
            }
            if reading.get_untracked() {
                return;
            }
            find_open.set(false);
            slash_open.set(false);
            if source_mode.get() {
                let result = doc.borrow_mut().end_source();
                match result {
                    Ok(()) => {
                        source_mode.set(false);
                        split_view.set(false);
                        message.set(None);
                        refresh();
                        doc.borrow().session.focus();
                    }
                    Err(e) => message.set(Some(e)),
                }
            } else {
                let result = doc.borrow_mut().begin_source();
                match result {
                    Ok(text) => {
                        source_text.set(text.into());
                        source_mode.set(true);
                        split_view.set(false);
                        message.set(None);
                    }
                    Err(e) => message.set(Some(e)),
                }
            }
        }
    });

    let toggle_split: Rc<dyn Fn()> = Rc::new({
        let rebuild_preview = rebuild_preview.clone();
        let toggle_source = toggle_source.clone();
        move || {
            if reading.get_untracked() {
                return;
            }
            if !source_mode.get_untracked() {
                toggle_source();
                if !source_mode.get_untracked() {
                    return;
                }
            }
            let next = !split_view.get_untracked();
            if next {
                rebuild_preview();
                split_view.set(true);
                message.set(None);
            } else {
                split_view.set(false);
            }
        }
    });

    let set_encoding: Rc<dyn Fn(&'static encoding_rs::Encoding)> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move |chosen| {
            doc.borrow_mut().set_encoding(chosen);
            encoding.set(chosen.name());
            message.set(Some(format!("保存编码已切换为 {}", chosen.name())));
            refresh();
        }
    });
    let set_line_ending: Rc<dyn Fn(crate::document::Eol)> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move |eol| {
            {
                let mut current = doc.borrow_mut();
                current.set_eol(eol);
                if source_mode.get_untracked() {
                    source_text.set(current.current_markdown().unwrap_or_default().into());
                }
            }
            line_ending.set(eol);
            message.set(Some(format!("行尾符已切换为 {}", eol.label())));
            refresh();
        }
    });
    let toggle_eol: Rc<dyn Fn()> = Rc::new({
        let set_line_ending = set_line_ending.clone();
        move || {
            let next = match line_ending.get_untracked() {
                crate::document::Eol::Lf => crate::document::Eol::Crlf,
                crate::document::Eol::Crlf => crate::document::Eol::Lf,
            };
            set_line_ending(next);
        }
    });

    let open_ai: Rc<dyn Fn()> = Rc::new({
        let settings = settings.clone();
        move || {
            ai_key_saved.set(!settings.borrow().ai.api_key.trim().is_empty());
            ai_settings_open.set(false);
            ai_settings_error.set(None);
            ai_open.set(true);
        }
    });

    let open_ai_settings: Rc<dyn Fn()> = Rc::new({
        let settings = settings.clone();
        move || {
            let settings = settings.borrow();
            ai_provider.set(settings.ai.provider.clone());
            ai_base_url.set(settings.ai.base_url.clone());
            ai_model.set(settings.ai.model.clone());
            ai_key.set(String::new());
            ai_key_saved.set(!settings.ai.api_key.trim().is_empty());
            drop(settings);
            ai_settings_error.set(None);
            ai_settings_open.set(true);
        }
    });

    let apply_preview: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move || {
            let text = ai_result.get();
            if text.trim().is_empty() {
                return;
            }
            let action = ai_action.get_untracked().unwrap_or(Action::Polish);
            let from = ai_target_from.get_untracked();
            let to = ai_target_to.get_untracked();
            let (from, to) = if action == Action::Continue {
                (to, to)
            } else {
                (from, to)
            };
            let original = ai_original.get_untracked();
            let result =
                doc.borrow_mut()
                    .insert_ai_review(from, to, &original, &text, action.label());
            match result {
                Ok(()) => {
                    ai_review.set(true);
                    ai_open.set(false);
                    ai_state.set(AiState::Done);
                    refresh();
                }
                Err(error) => {
                    ai_error.set(Some(error));
                    ai_state.set(AiState::Failed);
                }
            }
        }
    });

    let start_ai: Rc<dyn Fn(Action)> = Rc::new({
        let doc = doc.clone();
        let settings = settings.clone();
        let apply_preview = apply_preview.clone();
        let ai_busy = ai_busy.clone();
        move |action: Action| {
            if ai_busy() {
                message.set(Some("先处理当前 AI 结果".into()));
                return;
            }
            let sel = selection.get();
            let text = if action == Action::Continue {
                let pos = if sel.empty { sel.from } else { sel.to };
                let context = doc.borrow().text_before(pos, 4000);
                if context.trim().is_empty() {
                    ai_error.set(Some("光标前还没有内容".into()));
                    ai_state.set(AiState::Failed);
                    return;
                }
                context
            } else if !sel.empty && !sel.text.trim().is_empty() {
                sel.text.clone()
            } else {
                ai_error.set(Some("先选中一段文字".into()));
                ai_state.set(AiState::Failed);
                return;
            };
            ai_target_from.set(sel.from);
            ai_target_to.set(sel.to);
            ai_original.set(sel.text.clone());
            let config = settings.borrow().ai.clone();
            if config.api_key.trim().is_empty() {
                ai_error.set(Some(format!(
                    "先填写 {} 的 API key；点「设置」配置。",
                    config.provider
                )));
                ai_state.set(AiState::Failed);
                ai_key_saved.set(false);
                ai_open.set(true);
                return;
            }
            ai_result.set(String::new());
            ai_error.set(None);
            ai_action.set(Some(action));
            ai_state.set(AiState::Running);
            ai_open.set(true);
            ai_settings_open.set(false);
            ai_gen.update(|g| *g += 1);
            let generation = ai_gen.get_untracked();
            let rx = ai::start(
                config,
                AiRequest {
                    action,
                    selection: text,
                },
            );
            let apply_preview = apply_preview.clone();
            ai_owner.run(|| {
                spawn(async move {
                    loop {
                        if ai_gen.get_untracked() != generation {
                            break;
                        }
                        match rx.try_recv() {
                            Ok(AiEvent::Delta(delta)) => {
                                ai_result.update(|result| result.push_str(&delta))
                            }
                            Ok(AiEvent::Done) => {
                                ai_state.set(AiState::Done);
                                apply_preview();
                                break;
                            }
                            Ok(AiEvent::Failed(error)) => {
                                ai_error.set(Some(error));
                                ai_state.set(AiState::Failed);
                                break;
                            }
                            Err(TryRecvError::Empty) => timer(Duration::from_millis(30)).await,
                            Err(TryRecvError::Disconnected) => {
                                if ai_state.get_untracked() == AiState::Running {
                                    ai_error.set(Some("AI 连接中断".into()));
                                    ai_state.set(AiState::Failed);
                                }
                                break;
                            }
                        }
                    }
                });
            });
        }
    });

    let apply_ai: Rc<dyn Fn()> = apply_preview.clone();

    let accept_review: Rc<dyn Fn(usize, String)> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move |pos, result| {
            let outcome = doc.borrow_mut().replace_selection(pos, pos + 1, &result);
            match outcome {
                Ok(()) => {
                    ai_review.set(false);
                    ai_state.set(AiState::Idle);
                    ai_result.set(String::new());
                    refresh();
                    doc.borrow().session.focus();
                }
                Err(error) => message.set(Some(error)),
            }
        }
    });

    let reject_review: Rc<dyn Fn(usize, String)> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move |pos, original| {
            // 先撤销插入复核块的事务，保留原选中内容的格式；撤销不可用时退回纯文本。
            let reverted = if doc.borrow_mut().undo() {
                Ok(())
            } else {
                doc.borrow_mut().replace_plain(pos, pos + 1, &original)
            };
            match reverted {
                Ok(()) => {
                    ai_review.set(false);
                    ai_state.set(AiState::Idle);
                    ai_result.set(String::new());
                    refresh();
                    doc.borrow().session.focus();
                }
                Err(error) => message.set(Some(error)),
            }
        }
    });

    let continue_review: Rc<dyn Fn(usize, String)> = Rc::new({
        let reject = reject_review.clone();
        let open_ai = open_ai.clone();
        move |pos, original| {
            reject(pos, original);
            open_ai();
        }
    });

    crate::ai_review::install(crate::ai_review::Handlers {
        accept: accept_review,
        reject: reject_review,
        continue_: continue_review,
    });

    let copy_ai: Rc<dyn Fn()> = Rc::new({
        move || {
            let text = ai_result.get();
            if !text.is_empty() {
                spawn(async move {
                    let _ = set_clipboard_text(text).await;
                });
            }
        }
    });

    let stop_ai: Rc<dyn Fn()> = Rc::new({
        move || {
            ai_gen.update(|g| *g += 1);
            ai_state.set(AiState::Idle);
        }
    });

    let close_ai: Rc<dyn Fn()> = Rc::new({
        move || {
            ai_open.set(false);
            ai_settings_open.set(false);
            ai_state.set(AiState::Idle);
        }
    });

    let save_ai_settings: Rc<dyn Fn()> = Rc::new({
        let settings = settings.clone();
        move || {
            let provider = ai_provider.get_untracked();
            let base_url = ai_base_url
                .get_untracked()
                .trim_end_matches('/')
                .to_string();
            let model = ai_model.get_untracked();
            let key = ai_key.get_untracked();
            let mut settings = settings.borrow_mut();
            settings.ai.provider = provider.clone();
            settings.ai.base_url = base_url;
            settings.ai.model = model;
            if !key.trim().is_empty() {
                settings.ai.api_key = key.trim().to_string();
                ai_key.set(String::new());
            }
            if settings.ai.api_key.trim().is_empty() {
                ai_settings_error.set(Some("API key 不能为空。".into()));
                return;
            }
            settings.save();
            ai_key_saved.set(!settings.ai.api_key.trim().is_empty());
            drop(settings);
            ai_settings_error.set(None);
            ai_settings_open.set(false);
        }
    });

    let undo: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            doc.borrow_mut().undo();
        }
    });
    let redo: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            doc.borrow_mut().redo();
        }
    });
    let select_all: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            let command = nsh_base::rich_editor::commands::command(
                nsh_base::rich_editor::commands::base::select_all,
            );
            doc.borrow().session.run(&command);
        }
    });

    // 标题栏：隐藏系统标题栏，保留红绿灯；文件名 + 状态 + 操作。
    let mut attributes = WindowAttributes::default();
    let mut title_bar_options = TitleBarOptions::default();
    title_bar_options.style = TitleBarStyle::Hidden;
    title_bar_options.height = Some(px(44.0));
    attributes.title_bar = Some(title_bar_options);
    attributes.close_on_press = Some(false);
    current_window().set(attributes);

    if ACTIVATION_SCHEDULED.set(()).is_ok() {
        // 启动后把应用带到前台；打包启动较慢时窗口可能还没创建，重复几次。
        for delay in [300, 900, 1800, 3000] {
            set_timeout(Duration::from_millis(delay), activate_app);
        }
    }

    // 关窗时保存所有标签页；未命名且有改动则留在窗口。
    {
        let doc = doc.clone();
        let tabs = tabs.clone();
        let window = current_window();
        let ai_busy = ai_busy.clone();
        window.on_close_press(move |_| {
            if ai_busy() {
                message.set(Some("先完成或取消当前 AI 请求".into()));
                return;
            }
            if source_mode.get_untracked()
                && let Err(error) = doc.borrow_mut().end_source()
            {
                message.set(Some(error));
                return;
            }
            if doc.borrow().dirty {
                if doc.borrow().path.is_none() {
                    message.set(Some("未命名标签页还有未保存内容，请先保存".into()));
                    return;
                }
                if let Err(error) = doc.borrow_mut().save() {
                    message.set(Some(error));
                    return;
                }
            }
            for tab in tabs.borrow_mut().iter_mut() {
                let Some(tab_doc) = tab.doc.as_mut() else {
                    continue;
                };
                if !tab_doc.dirty {
                    continue;
                }
                if tab_doc.path.is_none() {
                    message.set(Some("未命名标签页还有未保存内容，请先保存".into()));
                    return;
                }
                if let Err(error) = tab_doc.save() {
                    message.set(Some(error));
                    return;
                }
            }
            nsh_core::element::desktop::quit();
        });
    }

    // 匹配与高亮都由 RichEditor 的 search 插件负责，这里只把条件写进
    // 编辑器状态，再把结果读回查找条。
    let recompute_find: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            if source_mode.get_untracked() {
                return;
            }
            let (matches, active, error) = {
                let mut doc = doc.borrow_mut();
                let error = doc.set_search(&document::SearchSpec {
                    query: &find_query.get_untracked(),
                    case_sensitive: find_case.get_untracked(),
                    regex: find_regex.get_untracked(),
                    whole_word: find_whole.get_untracked(),
                    replace: &find_replace.get_untracked(),
                    range: find_scope.get_untracked(),
                });
                let (matches, active) = doc.search_snapshot();
                (matches, active, error)
            };
            find_error.set(error);
            find_matches.set(matches);
            find_active.set(active);
        }
    });

    let history_back: Rc<RefCell<Vec<HistoryEntry>>> = Rc::new(RefCell::new(Vec::new()));
    let history_forward: Rc<RefCell<Vec<HistoryEntry>>> = Rc::new(RefCell::new(Vec::new()));
    let current_entry: Rc<dyn Fn() -> HistoryEntry> = Rc::new({
        let doc = doc.clone();
        move || {
            let current = doc.borrow();
            let pos = current.session.state().selection().from();
            HistoryEntry {
                tab: active_tab.get_untracked(),
                path: current.path.clone(),
                pos,
                source: source_mode.get_untracked(),
                line: cursor_line.get_untracked().saturating_sub(1),
            }
        }
    });
    let record_history: Rc<dyn Fn()> = Rc::new({
        let current_entry = current_entry.clone();
        let history_back = history_back.clone();
        let history_forward = history_forward.clone();
        move || {
            let entry = current_entry();
            let same = history_back
                .borrow()
                .last()
                .is_some_and(|last| {
                    last.tab == entry.tab
                        && last.path == entry.path
                        && last.pos == entry.pos
                        && last.source == entry.source
                        && last.line == entry.line
                });
            if !same {
                history_back.borrow_mut().push(entry);
            }
            history_forward.borrow_mut().clear();
        }
    });
    let apply_entry: Rc<dyn Fn(HistoryEntry)> = Rc::new({
        let doc = doc.clone();
        let tabs = tabs.clone();
        let load_tab = load_tab.clone();
        let toggle_source = toggle_source.clone();
        let ai_busy = ai_busy.clone();
        move |entry: HistoryEntry| {
            if ai_busy() {
                message.set(Some("先完成或取消当前 AI 请求".into()));
                return;
            }
            let target = {
                let list = tabs.borrow();
                let by_path = entry.path.as_ref().and_then(|path| {
                    list.iter().position(|tab| {
                        tab.path.as_ref() == Some(path)
                            || tab
                                .doc
                                .as_ref()
                                .is_some_and(|doc| doc.path.as_ref() == Some(path))
                    })
                });
                by_path.unwrap_or_else(|| entry.tab.min(list.len().saturating_sub(1)))
            };
            if target != active_tab.get_untracked() {
                load_tab(target);
            }
            if entry.source != source_mode.get_untracked() {
                toggle_source();
            }
            if source_mode.get_untracked() {
                let line = entry.line as u32;
                set_timeout(Duration::from_millis(40), move || {
                    if let Some(api) = source_editor.api::<nsh_base::EditorApi>() {
                        api.go_to_line(line);
                    }
                });
            } else {
                doc.borrow().goto(entry.pos);
            }
            message.set(None);
        }
    });
    let history_go_back: Rc<dyn Fn()> = Rc::new({
        let history_back = history_back.clone();
        let history_forward = history_forward.clone();
        let current_entry = current_entry.clone();
        let apply_entry = apply_entry.clone();
        move || {
            let entry = { history_back.borrow_mut().pop() };
            let Some(entry) = entry else {
                message.set(Some("没有可后退的导航历史".into()));
                return;
            };
            history_forward.borrow_mut().push(current_entry());
            apply_entry(entry);
        }
    });
    let history_go_forward: Rc<dyn Fn()> = Rc::new({
        let history_back = history_back.clone();
        let history_forward = history_forward.clone();
        let current_entry = current_entry.clone();
        let apply_entry = apply_entry.clone();
        move || {
            let entry = { history_forward.borrow_mut().pop() };
            let Some(entry) = entry else {
                message.set(Some("没有可前进的导航历史".into()));
                return;
            };
            history_back.borrow_mut().push(current_entry());
            apply_entry(entry);
        }
    });
    let navigate: Rc<dyn Fn(usize)> = Rc::new({
        let doc = doc.clone();
        let record_history = record_history.clone();
        move |pos: usize| {
            record_history();
            doc.borrow().goto(pos);
        }
    });
    crate::toc::install_jump(navigate.clone());

    let goto_find: Rc<dyn Fn(i64)> = Rc::new({
        let doc = doc.clone();
        let record_history = record_history.clone();
        move |delta: i64| {
            if source_mode.get_untracked() {
                if delta != 0 {
                    record_history();
                }
                if let Some(api) = source_editor.api::<nsh_base::EditorApi>() {
                    let command = if delta < 0 {
                        nsh_base::EditorCommand::FindPrevious
                    } else {
                        nsh_base::EditorCommand::FindNext
                    };
                    api.run(command);
                }
                return;
            }
            if find_matches.get_untracked().is_empty() {
                return;
            }
            if delta != 0 {
                record_history();
            }
            // delta 为 0 表示回到当前匹配（打开查找条、改条件后），
            // 非 0 才真正前后跳，跳转命令由 search 插件实现。
            if delta == 0 {
                let index = find_active.get_untracked();
                doc.borrow_mut().select_search_match(index);
            } else {
                let command = if delta < 0 { "findPrev" } else { "findNext" };
                if let Err(error) = doc.borrow_mut().run_command(command) {
                    message.set(Some(error));
                    return;
                }
            }
            let (matches, active) = doc.borrow().search_snapshot();
            find_matches.set(matches);
            find_active.set(active);
        }
    });

    let replace_current: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let recompute = recompute_find.clone();
        move || {
            if source_mode.get_untracked() {
                if let Some(api) = source_editor.api::<nsh_base::EditorApi>() {
                    api.replace(find_replace.get_untracked());
                }
                return;
            }
            let query = find_query.get_untracked();
            let text = find_replace.get_untracked();
            let result = {
                let mut doc = doc.borrow_mut();
                doc.set_search(&document::SearchSpec {
                    query: &query,
                    case_sensitive: find_case.get_untracked(),
                    regex: find_regex.get_untracked(),
                    whole_word: find_whole.get_untracked(),
                    replace: &text,
                    range: find_scope.get_untracked(),
                });
                doc.run_command("replaceNext")
            };
            match result {
                Ok(_) => recompute(),
                Err(error) => message.set(Some(error)),
            }
        }
    });

    let replace_all: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let recompute = recompute_find.clone();
        move || {
            if source_mode.get_untracked() {
                if let Some(api) = source_editor.api::<nsh_base::EditorApi>() {
                    api.replace_all(find_replace.get_untracked());
                }
                return;
            }
            let query = find_query.get_untracked();
            let text = find_replace.get_untracked();
            let result = {
                let mut doc = doc.borrow_mut();
                doc.set_search(&document::SearchSpec {
                    query: &query,
                    case_sensitive: find_case.get_untracked(),
                    regex: find_regex.get_untracked(),
                    whole_word: find_whole.get_untracked(),
                    replace: &text,
                    range: find_scope.get_untracked(),
                });
                doc.run_command("replaceAll")
            };
            match result {
                Ok(_) => recompute(),
                Err(error) => message.set(Some(error)),
            }
        }
    });

    let open_find: Rc<dyn Fn()> = Rc::new({
        let recompute = recompute_find.clone();
        let goto = goto_find.clone();
        move || {
            find_open.set(true);
            if source_mode.get_untracked() {
                if !find_query.get_untracked().is_empty() {
                    goto(1);
                }
                return;
            }
            recompute();
            if !find_matches.get_untracked().is_empty() {
                goto(0);
            }
        }
    });

    let toggle_find_case: Rc<dyn Fn()> = Rc::new({
        let recompute = recompute_find.clone();
        let goto = goto_find.clone();
        move || {
            let next = !find_case.get_untracked();
            find_case.set(next);
            find_active.set(0);
            if !source_mode.get_untracked() {
                recompute();
            }
            goto(0);
        }
    });

    let toggle_find_regex: Rc<dyn Fn()> = Rc::new({
        let recompute = recompute_find.clone();
        let goto = goto_find.clone();
        move || {
            find_regex.set(!find_regex.get_untracked());
            find_active.set(0);
            if !source_mode.get_untracked() {
                recompute();
            }
            goto(0);
        }
    });

    let toggle_find_whole: Rc<dyn Fn()> = Rc::new({
        let recompute = recompute_find.clone();
        let goto = goto_find.clone();
        move || {
            find_whole.set(!find_whole.get_untracked());
            find_active.set(0);
            if !source_mode.get_untracked() {
                recompute();
            }
            goto(0);
        }
    });

    // 选区范围只抓一次：正文一改，范围在 on_change 里清掉。
    let toggle_find_scope: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let recompute = recompute_find.clone();
        let goto = goto_find.clone();
        move || {
            if find_scope.get_untracked().is_some() {
                find_scope.set(None);
                find_scope_on.set(false);
            } else {
                if source_mode.get_untracked() {
                    message.set(Some("选区范围只用于富文本模式".into()));
                    return;
                }
                let state = doc.borrow().session.state();
                let selection = state.selection();
                if selection.empty() {
                    message.set(Some("先选中一段文字，再按「选区」".into()));
                    return;
                }
                find_scope.set(Some((selection.from(), selection.to())));
                find_scope_on.set(true);
            }
            find_active.set(0);
            if !source_mode.get_untracked() {
                recompute();
            }
            goto(0);
        }
    });

    let close_find: Rc<dyn Fn()> = Rc::new(move || find_open.set(false));

    // 复制为富文本：选区按 Markdown 序列化再转 HTML 片段，与纯文本一起放剪贴板。
    let copy_rich: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            if source_mode.get_untracked() {
                message.set(Some("复制为富文本只在富文本模式可用".into()));
                return;
            }
            let selection = doc.borrow().selection_html();
            match selection {
                Some((text, html)) => {
                    let mut item = ClipboardItem::default();
                    item.text = text;
                    item.html = Some(html);
                    drop(set_clipboard_item(item));
                }
                None => message.set(Some("先选中一段文字".into())),
            }
        }
    });

    let copy_markdown: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            if source_mode.get_untracked() {
                message.set(Some("复制为 Markdown 只在富文本模式可用".into()));
                return;
            }
            match doc.borrow().selection_markdown() {
                Some(markdown) => {
                    spawn(async move {
                        let _ = nsh_core::element::set_clipboard_text(markdown).await;
                    });
                    message.set(Some("已复制为 Markdown".into()));
                }
                None => message.set(Some("先选中一段文字".into())),
            }
        }
    });
    let format_document: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        move || {
            match doc.borrow_mut().format_markdown() {
                Ok(true) => {
                    if source_mode.get_untracked() {
                        source_text.set(
                            doc.borrow().current_markdown().unwrap_or_default().into(),
                        );
                    }
                    message.set(Some("已格式化文档".into()));
                    refresh();
                }
                Ok(false) => message.set(Some("文档已是规范格式".into())),
                Err(error) => message.set(Some(error)),
            }
        }
    });
    let toggle_fold: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            if source_mode.get_untracked() || reading.get_untracked() {
                message.set(Some("折叠只在富文本编辑模式可用".into()));
                return;
            }
            if !doc.borrow_mut().toggle_fold_at_cursor() {
                message.set(Some("光标不在可折叠的标题或 Callout 上".into()));
            }
        }
    });

    let recompute_quick: Rc<dyn Fn()> = Rc::new({
        move || {
            let query = quick_query.get_untracked().to_lowercase();
            let results = recent
                .get_untracked()
                .into_iter()
                .filter(|path| query.is_empty() || path.to_lowercase().contains(&query))
                .take(8)
                .collect();
            quick_results.set(results);
        }
    });

    let open_quick: Rc<dyn Fn()> = Rc::new({
        let recompute = recompute_quick.clone();
        move || {
            quick_query.set(String::new());
            recompute();
            quick_open.set(true);
        }
    });

    let close_quick: Rc<dyn Fn()> = Rc::new(move || quick_open.set(false));
    let toggle_shortcuts: Rc<dyn Fn()> = Rc::new(move || {
        shortcuts_open.set(!shortcuts_open.get_untracked());
    });
    let open_commands: Rc<dyn Fn()> = Rc::new(move || {
        quick_open.set(false);
        shortcuts_open.set(false);
        command_query.set(String::new());
        command_open.set(true);
    });
    let close_commands: Rc<dyn Fn()> = Rc::new(move || {
        command_open.set(false);
        command_query.set(String::new());
    });
    let open_settings: Rc<dyn Fn()> = Rc::new(move || {
        quick_open.set(false);
        shortcuts_open.set(false);
        command_open.set(false);
        settings_query.set(String::new());
        settings_open.set(true);
    });
    let close_settings: Rc<dyn Fn()> = Rc::new(move || {
        settings_open.set(false);
        settings_query.set(String::new());
    });

    // 命令面板目录：只收现有菜单、快捷键和状态栏已能做的动作。
    let commands: Rc<Vec<PaletteCommand>> = Rc::new(vec![
        PaletteCommand { label: "新建标签页", shortcut: "⌘T", keywords: "file new tab", run: new_doc.clone() },
        PaletteCommand { label: "打开…", shortcut: "⌘O", keywords: "file open", run: open_dialog.clone() },
        PaletteCommand { label: "保存", shortcut: "⌘S", keywords: "file save", run: save.clone() },
        PaletteCommand { label: "另存为…", shortcut: "⇧⌘S", keywords: "file save as", run: save_as_dialog.clone() },
        PaletteCommand { label: "重新载入", shortcut: "⇧⌘R", keywords: "file reload", run: reload_doc.clone() },
        PaletteCommand { label: "关闭标签页", shortcut: "⌘W", keywords: "file close tab", run: close_active_tab.clone() },
        PaletteCommand { label: "导出 HTML…", shortcut: "", keywords: "export html", run: export_html.clone() },
        PaletteCommand { label: "导出 PDF…", shortcut: "", keywords: "export pdf", run: export_pdf.clone() },
        PaletteCommand { label: "导出 Word…", shortcut: "", keywords: "export docx word", run: export_docx.clone() },
        PaletteCommand { label: "导出 ePub…", shortcut: "", keywords: "export epub", run: export_epub.clone() },
        PaletteCommand { label: "导出 Typst…", shortcut: "", keywords: "export typst", run: export_typst.clone() },
        PaletteCommand { label: "打印预览…", shortcut: "", keywords: "print preview", run: print_preview.clone() },
        PaletteCommand { label: "查找与替换", shortcut: "⌘F", keywords: "find replace search", run: open_find.clone() },
        PaletteCommand { label: "撤销", shortcut: "⌘Z", keywords: "edit undo", run: undo.clone() },
        PaletteCommand { label: "重做", shortcut: "⇧⌘Z", keywords: "edit redo", run: redo.clone() },
        PaletteCommand { label: "全选", shortcut: "⌘A", keywords: "edit select all", run: select_all.clone() },
        PaletteCommand { label: "粘贴为纯文本", shortcut: "⇧⌘V", keywords: "edit paste plain", run: paste_plain.clone() },
        PaletteCommand { label: "复制为富文本", shortcut: "⇧⌘K", keywords: "edit copy rich", run: copy_rich.clone() },
        PaletteCommand { label: "复制为 Markdown", shortcut: "⌥⌘C", keywords: "edit copy markdown", run: copy_markdown.clone() },
        PaletteCommand { label: "格式化文档", shortcut: "⌥⌘L", keywords: "format document markdown", run: format_document.clone() },
        PaletteCommand { label: "折叠/展开当前标题", shortcut: "⌥⌘F", keywords: "fold heading callout", run: toggle_fold.clone() },
        PaletteCommand { label: "后退", shortcut: "⌥←", keywords: "back history navigation", run: history_go_back.clone() },
        PaletteCommand { label: "前进", shortcut: "⌥→", keywords: "forward history navigation", run: history_go_forward.clone() },
        PaletteCommand { label: "修复中文加粗", shortcut: "", keywords: "edit repair cjk bold", run: repair_cjk.clone() },
        PaletteCommand { label: "插入图片…", shortcut: "", keywords: "insert image", run: insert_image.clone() },
        PaletteCommand { label: "插入表格", shortcut: "", keywords: "insert table", run: insert_table.clone() },
        PaletteCommand { label: "插入目录", shortcut: "", keywords: "insert toc", run: insert_toc.clone() },
        PaletteCommand { label: "切换源码模式", shortcut: "⌘/", keywords: "view source markdown", run: toggle_source.clone() },
        PaletteCommand { label: "分屏预览", shortcut: "", keywords: "view split preview", run: toggle_split.clone() },
        PaletteCommand { label: "阅读模式", shortcut: "⌘⇧Y", keywords: "view reading", run: toggle_reading.clone() },
        PaletteCommand { label: "专注模式", shortcut: "⇧⌘F", keywords: "view focus", run: toggle_focus.clone() },
        PaletteCommand { label: "打字机模式", shortcut: "⇧⌘T", keywords: "view typewriter", run: toggle_typewriter.clone() },
        PaletteCommand { label: "大纲", shortcut: "⇧⌘1", keywords: "view outline sidebar", run: Rc::new({ let f = toggle_sidebar.clone(); move || f(SidebarKind::Outline) }) },
        PaletteCommand { label: "最近文件", shortcut: "⇧⌘2", keywords: "view recent sidebar", run: Rc::new({ let f = toggle_sidebar.clone(); move || f(SidebarKind::Recent) }) },
        PaletteCommand { label: "快速打开", shortcut: "⌘P", keywords: "view quick open recent", run: open_quick.clone() },
        PaletteCommand { label: "切换行尾符（LF ↔ CRLF）", shortcut: "", keywords: "eol crlf lf line ending", run: toggle_eol.clone() },
        PaletteCommand { label: "编码：UTF-8", shortcut: "", keywords: "encoding utf8", run: Rc::new({ let f = set_encoding.clone(); move || f(encoding_rs::UTF_8) }) },
        PaletteCommand { label: "编码：GBK", shortcut: "", keywords: "encoding gbk chinese", run: Rc::new({ let f = set_encoding.clone(); move || f(encoding_rs::GBK) }) },
        PaletteCommand { label: "AI 写作", shortcut: "⇧⌘A", keywords: "ai writing", run: open_ai.clone() },
        PaletteCommand { label: "AI 设置…", shortcut: "", keywords: "ai settings", run: open_ai_settings.clone() },
        PaletteCommand { label: "外观：跟随系统", shortcut: "", keywords: "appearance auto system", run: Rc::new({ let f = set_appearance.clone(); move || f(Appearance::System) }) },
        PaletteCommand { label: "外观：浅色", shortcut: "", keywords: "appearance light", run: Rc::new({ let f = set_appearance.clone(); move || f(Appearance::Light) }) },
        PaletteCommand { label: "外观：深色", shortcut: "", keywords: "appearance dark", run: Rc::new({ let f = set_appearance.clone(); move || f(Appearance::Dark) }) },
        PaletteCommand { label: "配色：钴蓝", shortcut: "", keywords: "theme cobalt blue gmark", run: Rc::new({ let f = set_theme.clone(); move || f("cobalt".into()) }) },
        PaletteCommand { label: "配色：暖纸", shortcut: "", keywords: "theme warm", run: Rc::new({ let f = set_theme.clone(); move || f("warm".into()) }) },
        PaletteCommand { label: "配色：石墨", shortcut: "", keywords: "theme graphite", run: Rc::new({ let f = set_theme.clone(); move || f("graphite".into()) }) },
        PaletteCommand { label: "配色：青瓷", shortcut: "", keywords: "theme celadon", run: Rc::new({ let f = set_theme.clone(); move || f("celadon".into()) }) },
        PaletteCommand { label: "配色：玫瑰松", shortcut: "", keywords: "theme rose pine", run: Rc::new({ let f = set_theme.clone(); move || f("rose-pine".into()) }) },
        PaletteCommand { label: "配色：北欧", shortcut: "", keywords: "theme nord", run: Rc::new({ let f = set_theme.clone(); move || f("nord".into()) }) },
        PaletteCommand { label: "快捷键速查", shortcut: "⇧⌘/", keywords: "help shortcuts", run: toggle_shortcuts.clone() },
        PaletteCommand { label: "设置…", shortcut: "", keywords: "settings preferences", run: open_settings.clone() },
    ]);

    // 设置中心目录：分组列出外观、排版、文档、编辑、导出与 AI。
    let settings_rows: Rc<Vec<SettingRow>> = Rc::new(vec![
        SettingRow {
            section: "外观",
            label: "外观",
            keywords: "appearance theme system light dark",
            choices: vec![
                SettingChoice {
                    label: "跟随系统",
                    active: Rc::new(move || appearance_mode.get() == "system"),
                    run: Rc::new({ let f = set_appearance.clone(); move || f(Appearance::System) }),
                },
                SettingChoice {
                    label: "浅色",
                    active: Rc::new(move || appearance_mode.get() == "light"),
                    run: Rc::new({ let f = set_appearance.clone(); move || f(Appearance::Light) }),
                },
                SettingChoice {
                    label: "深色",
                    active: Rc::new(move || appearance_mode.get() == "dark"),
                    run: Rc::new({ let f = set_appearance.clone(); move || f(Appearance::Dark) }),
                },
            ],
        },
        SettingRow {
            section: "外观",
            label: "配色",
            keywords: "theme palette warm graphite celadon rose nord",
            choices: vec![
                SettingChoice {
                    label: "钴蓝",
                    active: Rc::new(move || theme_name.get() == "cobalt"),
                    run: Rc::new({ let f = set_theme.clone(); move || f("cobalt".into()) }),
                },
                SettingChoice {
                    label: "暖纸",
                    active: Rc::new(move || theme_name.get() == "warm"),
                    run: Rc::new({ let f = set_theme.clone(); move || f("warm".into()) }),
                },
                SettingChoice {
                    label: "石墨",
                    active: Rc::new(move || theme_name.get() == "graphite"),
                    run: Rc::new({ let f = set_theme.clone(); move || f("graphite".into()) }),
                },
                SettingChoice {
                    label: "青瓷",
                    active: Rc::new(move || theme_name.get() == "celadon"),
                    run: Rc::new({ let f = set_theme.clone(); move || f("celadon".into()) }),
                },
                SettingChoice {
                    label: "玫瑰松",
                    active: Rc::new(move || theme_name.get() == "rose-pine"),
                    run: Rc::new({ let f = set_theme.clone(); move || f("rose-pine".into()) }),
                },
                SettingChoice {
                    label: "北欧",
                    active: Rc::new(move || theme_name.get() == "nord"),
                    run: Rc::new({ let f = set_theme.clone(); move || f("nord".into()) }),
                },
            ],
        },
        SettingRow {
            section: "外观",
            label: "导入配色",
            keywords: "import theme json",
            choices: vec![SettingChoice {
                label: "选择 JSON…",
                active: Rc::new(|| false),
                run: import_theme.clone(),
            }],
        },
        SettingRow {
            section: "排版",
            label: "阅读宽度",
            keywords: "width reading layout",
            choices: vec![
                SettingChoice {
                    label: "窄 620",
                    active: Rc::new(move || (width.get() - 620.0).abs() < 0.5),
                    run: Rc::new({ let f = set_width.clone(); move || f(620.0) }),
                },
                SettingChoice {
                    label: "标准 760",
                    active: Rc::new(move || (width.get() - 760.0).abs() < 0.5),
                    run: Rc::new({ let f = set_width.clone(); move || f(760.0) }),
                },
                SettingChoice {
                    label: "宽 920",
                    active: Rc::new(move || (width.get() - 920.0).abs() < 0.5),
                    run: Rc::new({ let f = set_width.clone(); move || f(920.0) }),
                },
            ],
        },
        SettingRow {
            section: "排版",
            label: "字号",
            keywords: "font size text",
            choices: vec![
                SettingChoice {
                    label: "小 14",
                    active: Rc::new(move || (font_size.get() - 14.0).abs() < 0.5),
                    run: Rc::new({ let f = set_font_size.clone(); move || f(14.0) }),
                },
                SettingChoice {
                    label: "标准 16",
                    active: Rc::new(move || (font_size.get() - 16.0).abs() < 0.5),
                    run: Rc::new({ let f = set_font_size.clone(); move || f(16.0) }),
                },
                SettingChoice {
                    label: "大 18",
                    active: Rc::new(move || (font_size.get() - 18.0).abs() < 0.5),
                    run: Rc::new({ let f = set_font_size.clone(); move || f(18.0) }),
                },
            ],
        },
        SettingRow {
            section: "排版",
            label: "行距",
            keywords: "line height spacing",
            choices: vec![
                SettingChoice {
                    label: "紧凑 1.5",
                    active: Rc::new(move || (line_height.get() - 1.5).abs() < 0.05),
                    run: Rc::new({ let f = set_line_height.clone(); move || f(1.5) }),
                },
                SettingChoice {
                    label: "标准 1.75",
                    active: Rc::new(move || (line_height.get() - 1.75).abs() < 0.05),
                    run: Rc::new({ let f = set_line_height.clone(); move || f(1.75) }),
                },
                SettingChoice {
                    label: "宽松 2.0",
                    active: Rc::new(move || (line_height.get() - 2.0).abs() < 0.05),
                    run: Rc::new({ let f = set_line_height.clone(); move || f(2.0) }),
                },
            ],
        },
        SettingRow {
            section: "文档",
            label: "行尾符",
            keywords: "eol lf crlf line ending",
            choices: vec![
                SettingChoice {
                    label: "LF",
                    active: Rc::new(move || line_ending.get() == crate::document::Eol::Lf),
                    run: Rc::new({ let f = set_line_ending.clone(); move || f(crate::document::Eol::Lf) }),
                },
                SettingChoice {
                    label: "CRLF",
                    active: Rc::new(move || line_ending.get() == crate::document::Eol::Crlf),
                    run: Rc::new({ let f = set_line_ending.clone(); move || f(crate::document::Eol::Crlf) }),
                },
            ],
        },
        SettingRow {
            section: "文档",
            label: "保存编码",
            keywords: "encoding utf8 gbk chinese",
            choices: vec![
                SettingChoice {
                    label: "UTF-8",
                    active: Rc::new(move || encoding.get() == "UTF-8"),
                    run: Rc::new({ let f = set_encoding.clone(); move || f(encoding_rs::UTF_8) }),
                },
                SettingChoice {
                    label: "GBK",
                    active: Rc::new(move || encoding.get() == "GBK"),
                    run: Rc::new({ let f = set_encoding.clone(); move || f(encoding_rs::GBK) }),
                },
            ],
        },
        SettingRow {
            section: "编辑",
            label: "专注模式",
            keywords: "focus mode view",
            choices: vec![
                SettingChoice {
                    label: "关闭",
                    active: Rc::new(move || !focus_mode.get()),
                    run: Rc::new({ let f = toggle_focus.clone(); move || { if focus_mode.get_untracked() { f(); } } }),
                },
                SettingChoice {
                    label: "开启",
                    active: Rc::new(move || focus_mode.get()),
                    run: Rc::new({ let f = toggle_focus.clone(); move || { if !focus_mode.get_untracked() { f(); } } }),
                },
            ],
        },
        SettingRow {
            section: "编辑",
            label: "打字机模式",
            keywords: "typewriter mode view",
            choices: vec![
                SettingChoice {
                    label: "关闭",
                    active: Rc::new(move || !typewriter.get()),
                    run: Rc::new({ let f = toggle_typewriter.clone(); move || { if typewriter.get_untracked() { f(); } } }),
                },
                SettingChoice {
                    label: "开启",
                    active: Rc::new(move || typewriter.get()),
                    run: Rc::new({ let f = toggle_typewriter.clone(); move || { if !typewriter.get_untracked() { f(); } } }),
                },
            ],
        },
        SettingRow {
            section: "导出",
            label: "PDF 排版模板",
            keywords: "export pdf template reading print manuscript",
            choices: vec![
                SettingChoice {
                    label: "阅读稿",
                    active: Rc::new(move || template.get() == crate::export::Template::Reading),
                    run: Rc::new({ let f = set_template.clone(); move || f(crate::export::Template::Reading) }),
                },
                SettingChoice {
                    label: "打印稿",
                    active: Rc::new(move || template.get() == crate::export::Template::Print),
                    run: Rc::new({ let f = set_template.clone(); move || f(crate::export::Template::Print) }),
                },
                SettingChoice {
                    label: "手稿",
                    active: Rc::new(move || template.get() == crate::export::Template::Manuscript),
                    run: Rc::new({ let f = set_template.clone(); move || f(crate::export::Template::Manuscript) }),
                },
            ],
        },
        SettingRow {
            section: "AI",
            label: "AI 连接",
            keywords: "ai provider api key model",
            choices: vec![SettingChoice {
                label: "打开 AI 设置…",
                active: Rc::new(|| false),
                run: Rc::new({
                    let open = open_ai_settings.clone();
                    let close = close_settings.clone();
                    move || {
                        close();
                        open();
                    }
                }),
            }],
        },
    ]);

    // 文件菜单与快捷键。
    {
        let open_dialog = open_dialog.clone();
        let save = save.clone();
        let save_as_dialog = save_as_dialog.clone();
        let export_html = export_html.clone();
        let export_pdf = export_pdf.clone();
        let export_docx = export_docx.clone();
        let export_epub = export_epub.clone();
        let export_typst = export_typst.clone();
        let print_preview = print_preview.clone();
        let new_doc = new_doc.clone();
        let close_active_tab = close_active_tab.clone();
        let reload_doc = reload_doc.clone();
        let toggle_sidebar = toggle_sidebar.clone();
        let toggle_source = toggle_source.clone();
        let toggle_split = toggle_split.clone();
        let undo = undo.clone();
        let redo = redo.clone();
        let select_all = select_all.clone();
        let set_appearance = set_appearance.clone();
        let set_width = set_width.clone();
        let set_font_size = set_font_size.clone();
        let set_line_height = set_line_height.clone();
        let set_template = set_template.clone();
        let set_theme = set_theme.clone();
        let import_theme = import_theme.clone();
        let toggle_focus = toggle_focus.clone();
        let toggle_typewriter = toggle_typewriter.clone();
        let open_find = open_find.clone();
        let goto_find = goto_find.clone();
        let open_quick = open_quick.clone();
        let open_commands = open_commands.clone();
        let open_settings = open_settings.clone();
        let set_line_ending = set_line_ending.clone();
        let set_encoding = set_encoding.clone();
        let start_ai = start_ai.clone();
        let open_ai = open_ai.clone();
        let open_ai_settings = open_ai_settings.clone();
        let repair_cjk = repair_cjk.clone();
        let copy_markdown = copy_markdown.clone();
        let format_document = format_document.clone();
        let toggle_fold = toggle_fold.clone();
        let history_go_back = history_go_back.clone();
        let history_go_forward = history_go_forward.clone();
        let paste_plain = paste_plain.clone();
        let insert_toc = insert_toc.clone();
        let insert_image = insert_image.clone();
        let insert_table = insert_table.clone();
        let table_row_before = table_row_before.clone();
        let table_row_after = table_row_after.clone();
        let table_delete_row = table_delete_row.clone();
        let table_column_before = table_column_before.clone();
        let table_column_after = table_column_after.clone();
        let table_delete_column = table_delete_column.clone();
        let table_header = table_header.clone();
        let table_merge = table_merge.clone();
        let table_split = table_split.clone();
        let table_delete = table_delete.clone();
        set_application_menu(Some(vec![
            MenuItem::submenu(
                "文件",
                vec![
                    MenuItem::new("新建标签页")
                        .shortcut("mod+n")
                        .on_select(move || new_doc()),
                    MenuItem::new("关闭标签页")
                        .shortcut("mod+w")
                        .on_select(move || close_active_tab()),
                    MenuItem::new("打开…")
                        .shortcut("mod+o")
                        .on_select(move || open_dialog()),
                    MenuItem::new("重新载入")
                        .shortcut("mod+shift+r")
                        .on_select(move || reload_doc()),
                    MenuItem::submenu(
                        "行尾符",
                        vec![
                            MenuItem::new("LF")
                                .checked(line_ending.get() == crate::document::Eol::Lf)
                                .on_select({
                                    let set_line_ending = set_line_ending.clone();
                                    move || set_line_ending(crate::document::Eol::Lf)
                                }),
                            MenuItem::new("CRLF")
                                .checked(line_ending.get() == crate::document::Eol::Crlf)
                                .on_select({
                                    let set_line_ending = set_line_ending.clone();
                                    move || set_line_ending(crate::document::Eol::Crlf)
                                }),
                        ],
                    ),
                    MenuItem::submenu(
                        "文件编码",
                        vec![
                            MenuItem::new("UTF-8")
                                .checked(encoding.get() == "UTF-8")
                                .on_select({
                                    let set_encoding = set_encoding.clone();
                                    move || set_encoding(encoding_rs::UTF_8)
                                }),
                            MenuItem::new("GBK")
                                .checked(encoding.get() == "GBK")
                                .on_select({
                                    let set_encoding = set_encoding.clone();
                                    move || set_encoding(encoding_rs::GBK)
                                }),
                        ],
                    ),
                    MenuItem::separator(),
                    MenuItem::new("保存")
                        .shortcut("mod+s")
                        .on_select(move || save()),
                    MenuItem::new("另存为…")
                        .shortcut("mod+shift+s")
                        .on_select(move || save_as_dialog()),
                    MenuItem::separator(),
                    MenuItem::new("导出 HTML…").on_select(move || export_html()),
                    MenuItem::new("导出 PDF…").on_select(move || export_pdf()),
                    MenuItem::submenu(
                        "PDF 排版模板",
                        vec![
                            MenuItem::new(format!("阅读稿 · {}", crate::export::Template::Reading.detail()))
                                .checked(template.get() == crate::export::Template::Reading)
                                .on_select({
                                    let set_template = set_template.clone();
                                    move || set_template(crate::export::Template::Reading)
                                }),
                            MenuItem::new(format!("打印稿 · {}", crate::export::Template::Print.detail()))
                                .checked(template.get() == crate::export::Template::Print)
                                .on_select({
                                    let set_template = set_template.clone();
                                    move || set_template(crate::export::Template::Print)
                                }),
                            MenuItem::new(format!("手稿 · {}", crate::export::Template::Manuscript.detail()))
                                .checked(template.get() == crate::export::Template::Manuscript)
                                .on_select({
                                    let set_template = set_template.clone();
                                    move || set_template(crate::export::Template::Manuscript)
                                }),
                        ],
                    ),
                    MenuItem::new("导出 Word…").on_select(move || export_docx()),
                    MenuItem::new("导出 ePub…").on_select(move || export_epub()),
                    MenuItem::new("导出 Typst…").on_select(move || export_typst()),
                    MenuItem::new("打印预览…").on_select(move || print_preview()),
                    MenuItem::separator(),
                    MenuItem::role(MenuRole::Quit),
                ],
            ),
            MenuItem::submenu(
                "编辑",
                vec![
                    MenuItem::new("撤销")
                        .shortcut("mod+z")
                        .on_select(move || undo()),
                    MenuItem::new("重做")
                        .shortcut("mod+shift+z")
                        .on_select(move || redo()),
                    MenuItem::separator(),
                    MenuItem::role(MenuRole::Cut),
                    MenuItem::role(MenuRole::Copy),
                    MenuItem::role(MenuRole::Paste),
                    MenuItem::new("粘贴为纯文本")
                        .shortcut("mod+shift+v")
                        .on_select(move || paste_plain()),
                    MenuItem::new("全选")
                        .shortcut("mod+a")
                        .on_select(move || select_all()),
                    MenuItem::new("复制为富文本")
                        .shortcut("mod+shift+k")
                        .on_select({
                            let copy_rich = copy_rich.clone();
                            move || copy_rich()
                        }),
                    MenuItem::new("复制为 Markdown")
                        .shortcut("mod+alt+c")
                        .on_select(move || copy_markdown()),
                    MenuItem::new("格式化文档")
                        .shortcut("mod+alt+l")
                        .on_select(move || format_document()),
                    MenuItem::separator(),
                    MenuItem::new("查找与替换")
                        .shortcut("mod+f")
                        .on_select(move || open_find()),
                    MenuItem::new("查找下一个").shortcut("mod+g").on_select({
                        let goto = goto_find.clone();
                        move || goto(1)
                    }),
                    MenuItem::new("查找上一个")
                        .shortcut("mod+shift+g")
                        .on_select(move || goto_find(-1)),
                    MenuItem::separator(),
                    MenuItem::new("修复中文加粗").on_select(move || repair_cjk()),
                ],
            ),
            MenuItem::submenu(
                "插入",
                vec![
                    MenuItem::new("图片…").on_select(move || insert_image()),
                    MenuItem::new("表格").on_select(move || insert_table()),
                    MenuItem::new("目录").on_select(move || insert_toc()),
                ],
            ),
            MenuItem::submenu(
                "AI",
                vec![
                    MenuItem::new("打开 AI 面板")
                        .shortcut("mod+shift+a")
                        .on_select(move || open_ai()),
                    MenuItem::separator(),
                    MenuItem::new("改写").on_select({
                        let start = start_ai.clone();
                        move || start(Action::Rewrite)
                    }),
                    MenuItem::new("续写").on_select({
                        let start = start_ai.clone();
                        move || start(Action::Continue)
                    }),
                    MenuItem::new("翻译").on_select({
                        let start = start_ai.clone();
                        move || start(Action::Translate)
                    }),
                    MenuItem::new("格式化").on_select({
                        let start = start_ai.clone();
                        move || start(Action::Format)
                    }),
                    MenuItem::new("润色").on_select({
                        let start = start_ai.clone();
                        move || start(Action::Polish)
                    }),
                    MenuItem::separator(),
                    MenuItem::new("AI 设置…").on_select(move || open_ai_settings()),
                ],
            ),
            MenuItem::submenu(
                "查看",
                vec![
                    MenuItem::new("大纲").shortcut("mod+shift+1").on_select({
                        let toggle_sidebar = toggle_sidebar.clone();
                        move || toggle_sidebar(SidebarKind::Outline)
                    }),
                    MenuItem::new("最近文件")
                        .shortcut("mod+shift+2")
                        .on_select({
                            let toggle_sidebar = toggle_sidebar.clone();
                            move || toggle_sidebar(SidebarKind::Recent)
                        }),
                    MenuItem::new("快速打开")
                        .shortcut("mod+p")
                        .on_select(move || open_quick()),
                    MenuItem::new("命令面板…")
                        .shortcut("mod+shift+p")
                        .on_select(move || open_commands()),
                    MenuItem::new("快捷键速查")
                        .shortcut("mod+shift+/")
                        .on_select({
                            let toggle_shortcuts = toggle_shortcuts.clone();
                            move || toggle_shortcuts()
                        }),
                    MenuItem::new("设置…")
                        .shortcut("mod+,")
                        .on_select(move || open_settings()),
                    MenuItem::new("阅读模式")
                        .shortcut("mod+shift+y")
                        .checked(reading.get())
                        .on_select({
                            let toggle_reading = toggle_reading.clone();
                            move || toggle_reading()
                        }),
                    MenuItem::new("源码模式")
                        .shortcut("mod+/")
                        .on_select(move || toggle_source()),
                    MenuItem::new("分屏预览")
                        .shortcut("mod+shift+d")
                        .checked(source_mode.get() && split_view.get())
                        .on_select(move || toggle_split()),
                    MenuItem::new("折叠/展开当前标题")
                        .shortcut("mod+alt+f")
                        .on_select(move || toggle_fold()),
                    MenuItem::new("后退")
                        .shortcut("alt+left")
                        .on_select(move || history_go_back()),
                    MenuItem::new("前进")
                        .shortcut("alt+right")
                        .on_select(move || history_go_forward()),
                    MenuItem::new("专注模式")
                        .shortcut("mod+shift+f")
                        .checked(focus_mode.get())
                        .on_select(move || toggle_focus()),
                    MenuItem::new("打字机模式")
                        .shortcut("mod+shift+t")
                        .checked(typewriter.get())
                        .on_select(move || toggle_typewriter()),
                    MenuItem::separator(),
                    MenuItem::submenu(
                        "阅读宽度",
                        vec![
                            MenuItem::new("窄 · 620").on_select({
                                let set_width = set_width.clone();
                                move || set_width(620.0)
                            }),
                            MenuItem::new("标准 · 760").on_select({
                                let set_width = set_width.clone();
                                move || set_width(760.0)
                            }),
                            MenuItem::new("宽 · 920").on_select({
                                let set_width = set_width.clone();
                                move || set_width(920.0)
                            }),
                        ],
                    ),
                    MenuItem::submenu(
                        "字号",
                        vec![
                            MenuItem::new("小 · 14").on_select({
                                let set_font_size = set_font_size.clone();
                                move || set_font_size(14.0)
                            }),
                            MenuItem::new("标准 · 16").on_select({
                                let set_font_size = set_font_size.clone();
                                move || set_font_size(16.0)
                            }),
                            MenuItem::new("大 · 18").on_select({
                                let set_font_size = set_font_size.clone();
                                move || set_font_size(18.0)
                            }),
                        ],
                    ),
                    MenuItem::submenu(
                        "行距",
                        vec![
                            MenuItem::new("紧凑 · 1.5").on_select({
                                let set_line_height = set_line_height.clone();
                                move || set_line_height(1.5)
                            }),
                            MenuItem::new("标准 · 1.75").on_select({
                                let set_line_height = set_line_height.clone();
                                move || set_line_height(1.75)
                            }),
                            MenuItem::new("宽松 · 2.0").on_select({
                                let set_line_height = set_line_height.clone();
                                move || set_line_height(2.0)
                            }),
                        ],
                    ),
                    MenuItem::submenu(
                        "外观",
                        vec![
                            MenuItem::new("跟随系统").on_select({
                                let set_appearance = set_appearance.clone();
                                move || set_appearance(Appearance::System)
                            }),
                            MenuItem::new("浅色").on_select({
                                let set_appearance = set_appearance.clone();
                                move || set_appearance(Appearance::Light)
                            }),
                            MenuItem::new("深色").on_select({
                                let set_appearance = set_appearance.clone();
                                move || set_appearance(Appearance::Dark)
                            }),
                        ],
                    ),
                    MenuItem::submenu(
                        "配色",
                        vec![
                            MenuItem::new("钴蓝")
                                .checked(theme_name.get() == "cobalt")
                                .on_select({
                                    let set_theme = set_theme.clone();
                                    move || set_theme("cobalt".into())
                                }),
                            MenuItem::new("暖纸")
                                .checked(theme_name.get() == "warm")
                                .on_select({
                                    let set_theme = set_theme.clone();
                                    move || set_theme("warm".into())
                                }),
                            MenuItem::new("石墨")
                                .checked(theme_name.get() == "graphite")
                                .on_select({
                                    let set_theme = set_theme.clone();
                                    move || set_theme("graphite".into())
                                }),
                            MenuItem::new("青瓷")
                                .checked(theme_name.get() == "celadon")
                                .on_select({
                                    let set_theme = set_theme.clone();
                                    move || set_theme("celadon".into())
                                }),
                            MenuItem::new("玫瑰松")
                                .checked(theme_name.get() == "rose-pine")
                                .on_select({
                                    let set_theme = set_theme.clone();
                                    move || set_theme("rose-pine".into())
                                }),
                            MenuItem::new("北欧")
                                .checked(theme_name.get() == "nord")
                                .on_select({
                                    let set_theme = set_theme.clone();
                                    move || set_theme("nord".into())
                                }),
                            MenuItem::separator(),
                            MenuItem::new("导入配色…").on_select(move || import_theme()),
                        ],
                    ),
                    MenuItem::separator(),
                    MenuItem::role(MenuRole::ToggleFullScreen),
                ],
            ),
        ]));
    }

    on_key("mod+o", {
        let open_dialog = open_dialog.clone();
        move |_| open_dialog()
    });
    on_key("mod+s", {
        let save = save.clone();
        move |_| save()
    });
    on_key("mod+n", {
        let new_doc = new_doc.clone();
        move |_| new_doc()
    });
    on_key("mod+t", {
        let new_doc = new_doc.clone();
        move |_| new_doc()
    });
    on_key("mod+z", {
        let undo = undo.clone();
        move |_| undo()
    });
    on_key("mod+shift+z", {
        let redo = redo.clone();
        move |_| redo()
    });
    on_key("mod+w", {
        let close_active_tab = close_active_tab.clone();
        move |_| close_active_tab()
    });
    on_key("mod+shift+1", {
        let toggle_sidebar = toggle_sidebar.clone();
        move |_| toggle_sidebar(SidebarKind::Outline)
    });
    on_key("mod+shift+2", {
        let toggle_sidebar = toggle_sidebar.clone();
        move |_| toggle_sidebar(SidebarKind::Recent)
    });
    on_key("mod+/", {
        let toggle_source = toggle_source.clone();
        move |_| toggle_source()
    });
    on_key_with(
        "mod+shift+y",
        KeyOptions {
            when: When::Always,
            ..KeyOptions::default()
        },
        {
            let toggle_reading = toggle_reading.clone();
            move |_| toggle_reading()
        },
    );
    on_key("mod+shift+/", {
        let toggle_shortcuts = toggle_shortcuts.clone();
        move |_| toggle_shortcuts()
    });

    on_key("escape", {
        let close_find = close_find.clone();
        let close_commands = close_commands.clone();
        let close_settings = close_settings.clone();
        move |_| {
            if math_edit.get_untracked().is_some() {
                math_edit.set(None);
                math_draft.set(String::new());
            } else if mermaid_view.get_untracked().is_some() {
                mermaid_view.set(None);
                mermaid_zoom.set(1.0);
            } else if lightbox.get_untracked().is_some() {
                lightbox.set(None);
            } else if slash_open.get_untracked() {
                close_slash();
            } else if shortcuts_open.get_untracked() {
                shortcuts_open.set(false);
            } else if command_open.get_untracked() {
                close_commands();
            } else if settings_open.get_untracked() {
                close_settings();
            } else if quick_open.get_untracked() {
                quick_open.set(false);
            } else if ai_open.get_untracked() || ai_settings_open.get_untracked() {
                ai_open.set(false);
                ai_settings_open.set(false);
            } else if find_open.get_untracked() {
                close_find();
            }
        }
    });
    on_key("mod+p", {
        let open_quick = open_quick.clone();
        move |_| open_quick()
    });
    on_key("mod+shift+p", {
        let open_commands = open_commands.clone();
        move |_| open_commands()
    });
    on_key("mod+,", {
        let open_settings = open_settings.clone();
        move |_| open_settings()
    });
    on_key("mod+shift+d", {
        let toggle_split = toggle_split.clone();
        move |_| toggle_split()
    });
    on_key_with(
        "mod+alt+l",
        KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        },
        {
            let format_document = format_document.clone();
            move |_| format_document()
        },
    );
    on_key_with(
        "mod+alt+c",
        KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        },
        {
            let copy_markdown = copy_markdown.clone();
            move |_| copy_markdown()
        },
    );
    on_key_with(
        "mod+alt+f",
        KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        },
        {
            let toggle_fold = toggle_fold.clone();
            move |_| toggle_fold()
        },
    );
    on_key_with(
        "alt+left",
        KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        },
        {
            let history_go_back = history_go_back.clone();
            move |_| history_go_back()
        },
    );
    on_key_with(
        "alt+right",
        KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        },
        {
            let history_go_forward = history_go_forward.clone();
            move |_| history_go_forward()
        },
    );
    on_key("mod+shift+v", {
        let paste_plain = paste_plain.clone();
        move |_| paste_plain()
    });
    on_key_with(
        "mod+shift+k",
        KeyOptions {
            when: When::Always,
            ..KeyOptions::default()
        },
        {
            let copy_rich = copy_rich.clone();
            move |_| copy_rich()
        },
    );
    on_key("mod+f", {
        let open_find = open_find.clone();
        move |_| open_find()
    });
    on_key("mod+g", {
        let goto_find = goto_find.clone();
        move |_| goto_find(1)
    });
    on_key("mod+shift+g", {
        let goto_find = goto_find.clone();
        move |_| goto_find(-1)
    });

    // Finder / Open With / 双击 md：应用已启动时继续接收系统投递的文件。
    {
        let open_doc = open_doc.clone();
        spawn(async move {
            loop {
                let files = next_open_files().await;
                if !files.is_empty() {
                    for path in files {
                        open_doc(path);
                    }
                    activate_app();
                }
            }
        });
    }

    // 外部工具修改文件：2 秒轮询 mtime；内容与编辑器一致时视为自己的保存。
    {
        let doc = doc.clone();
        let refresh = refresh.clone();
        set_interval(Duration::from_secs(2), move || {
            crate::draft::checkpoint(&doc.borrow());
            let Some(path) = doc_path.get_untracked() else {
                return;
            };
            if last_path.get_untracked().as_ref() != Some(&path) {
                last_path.set(Some(path.clone()));
                last_mtime.set(modified_at(&path));
                return;
            }
            let current = modified_at(&path);
            if current == last_mtime.get_untracked() {
                return;
            }
            last_mtime.set(current);
            let Ok(disk) = fs::read_to_string(&path) else {
                if !path.exists() {
                    message.set(Some("文件已被删除".into()));
                }
                return;
            };
            let mine = doc.borrow().current_markdown().unwrap_or_default();
            if normalize_for_compare(&disk) == normalize_for_compare(&mine) {
                return;
            }
            if dirty.get_untracked() {
                external_conflict.set(true);
                message.set(Some(
                    "文件已在磁盘更新；当前有未保存修改，保存会覆盖外部内容".into(),
                ));
                return;
            }
            let result = doc.borrow_mut().open_path(&path);
            match result {
                Ok(()) => {
                    external_conflict.set(false);
                    refresh();
                    message.set(Some("文件已在磁盘更新，已重新载入".into()));
                }
                Err(error) => message.set(Some(error)),
            }
        });
    }

    let scroll_caret: Rc<dyn Fn()> = Rc::new({
        let doc = doc.clone();
        move || {
            if source_mode.get_untracked() {
                return;
            }
            let Some(y) = ({
                let doc = doc.borrow();
                let head = doc.session.state().selection().head();
                doc.session
                    .coords_at_pos(head, 0)
                    .map(|bounds| bounds.origin.y.0)
            }) else {
                return;
            };
            let viewport = scroll_viewport.get_untracked().max(200.0);
            let offset = scroll_offset.get_untracked();
            let target = if typewriter.get_untracked() {
                Some(y - viewport * 0.42)
            } else if y < offset + 48.0 {
                Some(y - 48.0)
            } else if y > offset + viewport - 48.0 {
                Some(y - viewport + 48.0)
            } else {
                None
            };
            if let Some(target) = target {
                editor_scroll.scroll_to(point(px(0.0), px(target.max(0.0))), false);
            }
        }
    });

    let scroll_for_change = scroll_caret.clone();
    let on_change: Rc<dyn Fn(&RichEditorChange)> = Rc::new({
        let doc = doc.clone();
        let refresh = refresh.clone();
        let recompute_find = recompute_find.clone();
        move |change: &RichEditorChange| {
            // 斜杠菜单：空段落里输入 / 时打开，继续打字按已输入内容过滤。
            if !reading.get_untracked() && !ai_review.get_untracked() {
                let state = doc.borrow().session.state();
                let selection = state.selection();
                if selection.empty() {
                    let head = selection.head();
                    let mut in_paragraph = false;
                    let mut before = String::new();
                    if let Ok(resolved) = state.doc().resolve(head) {
                        in_paragraph = resolved.parent().ty().name() == "paragraph";
                        let start = resolved.start(resolved.depth);
                        before = state
                            .doc()
                            .text_between(start, head, None, None);
                    }
                    if in_paragraph && before.starts_with('/') && !before.contains('\n') {
                        slash_query.set(before[1..].to_string());
                        slash_from.set(head - before.encode_utf16().count());
                        slash_head.set(head);
                        if !slash_open.get_untracked() {
                            if let Some(bounds) = doc
                                .borrow()
                                .session
                                .coords_at_pos(head, 0)
                            {
                                let scroll = scroll_offset.get_untracked();
                                slash_x.set(bounds.origin.x.0);
                                slash_y.set((bounds.origin.y.0 - scroll + bounds.size.height.0).max(0.0));
                            }
                            slash_open.set(true);
                        }
                    } else if slash_open.get_untracked() {
                        slash_open.set(false);
                    }
                } else if slash_open.get_untracked() {
                    slash_open.set(false);
                }
            }
            let _ = change;
            // 撤销/重做也走这里。是否脏要按磁盘内容比对，无条件置脏
            // 会让撤销回已保存状态后仍显示未保存标记。
            doc.borrow_mut().refresh_dirty();
            dirty.set(doc.borrow().dirty);
            revision.update(|r| *r += 1);
            let seq = revision.get_untracked();
            {
                let scroll_caret = scroll_for_change.clone();
                set_timeout(Duration::from_millis(16), move || scroll_caret());
            }
            // 统计/大纲/查找都扫全文；120ms 防抖，避免每次按键都 O(n)。
            {
                let refresh = refresh.clone();
                let recompute_find = recompute_find.clone();
                set_timeout(Duration::from_millis(120), move || {
                    if revision.get_untracked() != seq {
                        return;
                    }
                    refresh();
                    if find_open.get_untracked() {
                        // 正文一改，之前选定的范围偏移就不再可靠；重新框选。
                        if find_scope.get_untracked().is_some() {
                            find_scope.set(None);
                            find_scope_on.set(false);
                        }
                        recompute_find();
                    }
                });
            }
            let doc = doc.clone();
            set_timeout(Duration::from_millis(800), move || {
                if revision.get_untracked() != seq
                    || external_conflict.get_untracked()
                    || ai_review.get_untracked()
                {
                    return;
                }
                let mut doc = doc.borrow_mut();
                if doc.path.is_some() {
                    match doc.save() {
                        Ok(_) => dirty.set(false),
                        Err(e) => {
                            if doc.disk_changed() {
                                external_conflict.set(true);
                            }
                            message.set(Some(e));
                        }
                    }
                }
            });
        }
    });

    let on_source_change: Rc<dyn Fn(&SharedString)> = Rc::new({
        let doc = doc.clone();
        let rebuild_preview = rebuild_preview.clone();
        move |value: &SharedString| {
            doc.borrow_mut().set_source(value.to_string());
            dirty.set(true);
            revision.update(|r| *r += 1);
            if split_view.get_untracked() {
                let preview_seq = revision.get_untracked();
                let rebuild_preview = rebuild_preview.clone();
                set_timeout(Duration::from_millis(180), move || {
                    if revision.get_untracked() != preview_seq
                        || !split_view.get_untracked()
                    {
                        return;
                    }
                    rebuild_preview();
                });
            }
            let seq = revision.get_untracked();
            let doc = doc.clone();
            set_timeout(Duration::from_millis(800), move || {
                if revision.get_untracked() != seq
                    || external_conflict.get_untracked()
                    || ai_review.get_untracked()
                {
                    return;
                }
                let mut doc = doc.borrow_mut();
                if doc.path.is_some() {
                    match doc.save() {
                        Ok(_) => dirty.set(false),
                        Err(e) => {
                            if doc.disk_changed() {
                                external_conflict.set(true);
                            }
                            message.set(Some(e));
                        }
                    }
                }
            });
        }
    });

    view()
        .relative()
        .size_full()
        .relative()
        .flex_col()
        .on_file_drop({
            let open_doc = open_doc.clone();
            move |event: &FileDropEvent| {
                for uri in &event.uris {
                    let Some(path) = file_uri_to_path(uri) else {
                        continue;
                    };
                    let is_markdown =
                        path.extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| {
                                matches!(
                                    ext.to_ascii_lowercase().as_str(),
                                    "md" | "markdown" | "mdown" | "mkd"
                                )
                            });
                    if is_markdown {
                        open_doc(path);
                    }
                }
            }
        })
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(
            view()
                .h(px(44.0))
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .window_drag(true)
                .pl(move || title_bar().left + px(14.0))
                .pr(px(10.0))
                .border_b(px(1.0))
                .border_color(move || theme().border)
                .child(
                    text(move || {
                        let name = doc_path
                            .get()
                            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                            .unwrap_or_else(|| "未命名".into());
                        if dirty.get() {
                            format!("• {name}")
                        } else {
                            name
                        }
                    })
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || theme().foreground)
                    .text_overflow(nsh_core::EllipsizeMode::Middle)
                    .flex_1(),
                )
                .child(icon_toggle(
                    Icon::PanelLeft,
                    "大纲",
                    "大纲 ⌘⇧1",
                    move || sidebar.get() && sidebar_kind.get() == SidebarKind::Outline,
                    {
                        let toggle_sidebar = toggle_sidebar.clone();
                        move || toggle_sidebar(SidebarKind::Outline)
                    },
                ))
                .child(icon_toggle(
                    Icon::Clock,
                    "最近",
                    "最近文件 ⌘⇧2",
                    move || sidebar.get() && sidebar_kind.get() == SidebarKind::Recent,
                    {
                        let toggle_sidebar = toggle_sidebar.clone();
                        move || toggle_sidebar(SidebarKind::Recent)
                    },
                ))
                .child(bar_divider())
                .child(icon_button(Icon::FolderOpen, "打开", "打开 ⌘O", {
                    let open_dialog = open_dialog.clone();
                    move || open_dialog()
                }))
                .child(icon_button(Icon::Save, "保存", "保存 ⌘S", {
                    let save = save.clone();
                    move || save()
                }))
                .child(bar_divider())
                .child(icon_toggle(
                    Icon::Focus,
                    "专注",
                    "专注模式",
                    move || focus_mode.get(),
                    {
                        let toggle_focus = toggle_focus.clone();
                        move || toggle_focus()
                    },
                ))
                .child(icon_toggle(
                    Icon::Typewriter,
                    "打字机",
                    "打字机模式 ⌘⇧T",
                    move || typewriter.get(),
                    {
                        let toggle_typewriter = toggle_typewriter.clone();
                        move || toggle_typewriter()
                    },
                ))
                .child(bar_divider())
                .child(icon_button(Icon::Search, "查找", "查找 ⌘F", {
                    let open_find = open_find.clone();
                    move || open_find()
                }))
                .child(icon_button(Icon::Sparkles, "AI", "AI 写作 ⇧⌘A", {
                    let open_ai = open_ai.clone();
                    move || open_ai()
                }))
                .child(icon_toggle(
                    Icon::Book,
                    "阅读",
                    "阅读模式 ⌘⇧Y",
                    move || reading.get(),
                    {
                        let toggle_reading = toggle_reading.clone();
                        move || toggle_reading()
                    },
                ))
                .child(dynamic({
                    let toggle_source = toggle_source.clone();
                    move || {
                        let (label, hint): (&'static str, &'static str) = if source_mode.get() {
                            ("富文本", "切回富文本 ⌘/")
                        } else {
                            ("源码", "源码模式 ⌘/")
                        };
                        let toggle = toggle_source.clone();
                        icon_toggle(Icon::Code, label, hint, move || source_mode.get(), move || {
                            toggle()
                        })
                        .into_element()
                    }
                }))
                .child(dynamic({
                    let toggle_split = toggle_split.clone();
                    move || {
                        if !source_mode.get() {
                            return view().into_element();
                        }
                        let toggle = toggle_split.clone();
                        icon_toggle(
                            Icon::Columns,
                            "分屏",
                            "源码与预览并排 ⇧⌘D",
                            move || split_view.get(),
                            move || toggle(),
                        )
                        .into_element()
                    }
                })),
        )
        .child(dynamic({
            let switch_tab = switch_tab.clone();
            let close_tab = close_tab.clone();
            let new_doc = new_doc.clone();
            move || {
                let views = tab_views.get();
                let active = active_tab.get();
                let rows = views
                    .into_iter()
                    .enumerate()
                    .map(|(index, tab)| {
                        let switch = switch_tab.clone();
                        let close = close_tab.clone();
                        let label = tab.label.clone();
                        let stored_dirty = tab.dirty;
                        let is_active = active == index;
                        view()
                            .h(px(28.0))
                            .pl(px(10.0))
                            .pr(px(4.0))
                            .flex_row()
                            .items_center()
                            .gap(px(2.0))
                            .rounded(px(7.0))
                            .border(px(1.0))
                            .border_color(move || {
                                if is_active {
                                    theme().border
                                } else {
                                    theme().background.opacity(0.0)
                                }
                            })
                            .bg(move || {
                                if is_active {
                                    theme().card
                                } else {
                                    theme().background.opacity(0.0)
                                }
                            })
                            .hover(|style| style.bg(move || theme().card.opacity(0.6)))
                            .child(
                                view()
                                    .flex_1()
                                    .test_id(if index == 0 { "tab-0" } else { "tab-other" })
                                    .role(AccessibilityRole::Tab)
                                    .accessibility_state(move || AccessibilityState {
                                        selected: is_active,
                                        ..AccessibilityState::default()
                                    })
                                    .on_press(move || switch(index))
                                    .child(dynamic(move || {
                                        let is_dirty = if active_tab.get() == index {
                                            dirty.get()
                                        } else {
                                            stored_dirty
                                        };
                                        text(format!(
                                            "{}{}",
                                            if is_dirty { "• " } else { "" },
                                            label
                                        ))
                                        .text_size(px(12.0))
                                        .font_weight(if is_active {
                                            FontWeight::MEDIUM
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(move || {
                                            if is_active {
                                                theme().foreground
                                            } else {
                                                theme().muted_foreground
                                            }
                                        })
                                        .into_element()
                                    })),
                            )
                            .child(
                                button()
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(5.0))
                                    .items_center()
                                    .justify_center()
                                    .test_id(if index == 0 {
                                        "tab-close-0"
                                    } else {
                                        "tab-close-other"
                                    })
                                    .accessibility_label("关闭标签页")
                                    .hover(|style| style.bg(move || theme().border))
                                    .focus_visible(|style| style.bg(move || theme().border))
                                    .on_press(move || close(index))
                                    .child(icon(Icon::Close, 12.0)),
                            )
                            .into_element()
                    })
                    .collect::<Vec<_>>();
                view()
                    .h(px(34.0))
                    .w_full()
                    .px(px(8.0))
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .border_b(px(1.0))
                    .border_color(move || theme().border)
                    .child(
                        scroll()
                            .horizontal()
                            .flex_1()
                            .child(view().h_full().flex_row().items_center().children(rows)),
                    )
                    .child(icon_button(Icon::Plus, "+", "新建标签页 ⌘T", {
                        let new_doc = new_doc.clone();
                        move || new_doc()
                    }))
                    .into_element()
            }
        }))
        .child(dynamic({
            let format = format.clone();
            let insert_image = insert_image.clone();
            let insert_table = insert_table.clone();
            move || {
                let has_document = doc_path.get().is_some() || stats.get().words > 0;
                if focus_mode.get() || source_mode.get() || reading.get() || !has_document {
                    return view().into_element();
                }
                format_rail(
                    format.clone(),
                    insert_image.clone(),
                    insert_table.clone(),
                )
                .into_element()
            }
        }))
        .child(
            view()
                .flex_1()
                .flex_row()
                .overflow_hidden()
                .child(dynamic({
                    let open_doc = open_doc.clone();
                    let doc = doc.clone();
                    let close_sidebar: Rc<dyn Fn()> = Rc::new(move || sidebar.set(false));
                    move || {
                        if sidebar.get() {
                            sidebar_view(
                                sidebar_kind.get(),
                                outline,
                                recent,
                                doc_path,
                                current_heading,
                                open_doc.clone(),
                                doc.clone(),
                                navigate.clone(),
                                close_sidebar.clone(),
                            )
                            .into_element()
                        } else {
                            view().into_element()
                        }
                    }
                }))
                .child(
                    view()
                        .flex_1()
                        .h_full()
                        .flex_col()
                        .relative()
                        .overflow_hidden()
                        // 阅读进度：顶部 2px 细线，随滚动偏移按内容比例伸长。
                        .child(
                            view()
                                .absolute()
                                .top(px(0.0))
                                .left(px(0.0))
                                .right(px(0.0))
                                .h(px(2.0))
                                .child(
                                    view().h_full().w(move || {
                                        let content = scroll_content.get();
                                        let viewport = scroll_viewport.get();
                                        let max = (content - viewport).max(1.0);
                                        relative((scroll_offset.get() / max).clamp(0.0, 1.0))
                                    }).bg(move || theme().primary),
                                ),
                        )
                        .child({
                            let start_open = open_dialog.clone();
                            dynamic({
                            let open_dialog = start_open;
                            move || {
                                if doc_path.get().is_some()
                                    || stats.get().words > 0
                                    || source_mode.get()
                                {
                                    return view().into_element();
                                }
                                let open = open_dialog.clone();
                                view()
                                    .w_full()
                                    .items_center()
                                    .pt(px(64.0))
                                    .pb(px(4.0))
                                    .test_id("start-page")
                                    .child(
                                        text("SoloMD")
                                            .text_size(px(28.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text("直接在下方开始写，或打开一篇 Markdown")
                                            .mt(px(8.0))
                                            .text_size(px(13.0))
                                            .text_color(move || theme().muted_foreground),
                                    )
                                    .child(
                                        view()
                                            .mt(px(20.0))
                                            .flex_row()
                                            .gap(px(8.0))
                                            .child(primary_button("打开 Markdown", move || open())),
                                    )
                                    .into_element()
                            }
                            })
                        })
                        .child(dynamic({
                            let recompute = recompute_find.clone();
                            let goto = goto_find.clone();
                            let replace_current = replace_current.clone();
                            let replace_all = replace_all.clone();
                            let toggle_case = toggle_find_case.clone();
                            let toggle_regex = toggle_find_regex.clone();
                            let toggle_whole = toggle_find_whole.clone();
                            let toggle_scope = toggle_find_scope.clone();
                            let close = close_find.clone();
                            move || {
                                if find_open.get() {
                                    find_bar(
                                        find_query,
                                        find_replace,
                                        find_case,
                                        find_regex,
                                        find_whole,
                                        find_scope_on,
                                        find_error,
                                        find_matches,
                                        find_active,
                                        recompute.clone(),
                                        goto.clone(),
                                        replace_current.clone(),
                                        replace_all.clone(),
                                        toggle_case.clone(),
                                        toggle_regex.clone(),
                                        toggle_whole.clone(),
                                        toggle_scope.clone(),
                                        close.clone(),
                                    )
                                    .into_element()
                                } else {
                                    view().into_element()
                                }
                            }
                        }))
                        .child(
                            scroll()
                                .size_full()
                                .element_ref(&editor_scroll)
                                .on_scroll(move |event: &ScrollEvent| {
                                    scroll_offset.set(event.offset.y.0);
                                    scroll_viewport.set(event.size.height.0);
                                    scroll_content.set(event.content_size.height.0);
                                })
                                .child(
                                    // 撑满滚动视口：否则内容比视口短时，居中容器只按内容
                                    // 高度排，下面的空白就露出了外层背景。
                                    view()
                                        .w_full()
                                        .items_center()
                                        .child(
                                        // 阅读宽度是上限：窗口再宽也不再拉长正文行，
                                        // 但窄窗口下必须跟着窗口收窄。
                                        view()
                                            .w_full()
                                            .h_full()
                                            .max_w(move || {
                                                let base = width.get();
                                                if source_mode.get() && split_view.get() {
                                                    px((base * 2.0).max(1100.0))
                                                } else {
                                                    px(base)
                                                }
                                            })
                                            .child(
                                            dynamic({
                                                let on_change = on_change.clone();
                                                let on_source_change = on_source_change.clone();
                                                let open_ai = open_ai.clone();
                                                let doc_for_selection = doc.clone();
                                                let scroll_caret = scroll_caret.clone();
                                                let refresh_for_drop = refresh.clone();
                                                let format_bubble = format.clone();
                                                let copy_bubble = copy_rich.clone();
                                                let message_for_drop = message;
                                                let preview_doc = preview_doc.clone();
                                                move || {
                                                    let focus = focus_mode.get();
                                                    let size = font_size.get();
                                                    let leading = line_height.get();
                                                    let _tab = tab_generation.get();
                                                    let session = doc_for_selection.borrow().session.clone();
                                                    if source_mode.get() {
                                                        let cb = on_source_change.clone();
                                                        let source_pane = editor()
                                                            .value(move || Some(source_text.get()))
                                                            .language("markdown")
                                                            .line_numbers(true)
                                                            .folding(true)
                                                            .active_line(true)
                                                            .indent_guides(true)
                                                            .fold_ranges(move || {
                                                                Some(crate::fold::markdown_ranges(
                                                                    &source_text.get(),
                                                                ))
                                                            })
                                                            .soft_wrap(true)
                                                            .bg(move || theme().background)
                                                            .font_size(px(15.0))
                                                            .line_height(px(24.0))
                                                            // 固定高度：Editor 必须拿到明确高度，h_full /
                                                            // flex_1 会让它的查找联动失效。窗口更高时
                                                            // 下方由每行的背景色补上，不露窗口底色。
                                                            .h(px(680.0))
                                                            .test_id("source-editor")
                                                            .auto_focus(true)
                                                            .classes(source_editor_classes())
                                                            .search(move || {
                                                                let query = find_query.get();
                                                                (find_open.get()
                                                                    && !query.is_empty())
                                                                .then(|| {
                                                                    let mut search =
                                                                        nsh_base::EditorSearch::new(
                                                                            query,
                                                                        );
                                                                    search.case_sensitive =
                                                                        find_case.get();
                                                                    search.regex =
                                                                        find_regex.get();
                                                                    search.whole_word =
                                                                        find_whole.get();
                                                                    search.in_selection =
                                                                        find_scope
                                                                            .get()
                                                                            .is_some();
                                                                    search
                                                                })
                                                            })
                                                            .on_search_change(
                                                                move |result: &nsh_base::EditorSearchResult| {
                                                                    let count = result.count as usize;
                                                                    find_matches
                                                                        .set(vec![(0, 0); count]);
                                                                    find_active.set(
                                                                        result.current.unwrap_or(0)
                                                                            as usize,
                                                                    );
                                                                },
                                                            )
                                                            .component_ref(&source_editor)
                                                            .on_selection_change(
                                                                move |all: &Vec<
                                                                    nsh_base::EditorSelection,
                                                                >| {
                                                                    if let Some(primary) =
                                                                        all.last()
                                                                    {
                                                                        cursor_line.set(
                                                                            primary.head.line
                                                                                as usize
                                                                                + 1,
                                                                        );
                                                                        cursor_column.set(
                                                                            primary.head.column
                                                                                as usize
                                                                                + 1,
                                                                        );
                                                                    }
                                                                },
                                                            )
                                                            .on_change(
                                                                move |change: &nsh_base::EditorChange| {
                                                                    cb(&change.value)
                                                                },
                                                            )
                                                            .into_element();
                                                        if !split_view.get() {
                                                            return source_pane;
                                                        }
                                                        let preview = dynamic({
                                                            let preview_doc = preview_doc.clone();
                                                            move || {
                                                                let _rev = preview_rev.get();
                                                                if let Some(error) = preview_error.get() {
                                                                    return view()
                                                                        .p(px(16.0))
                                                                        .child(
                                                                            text(error)
                                                                                .text_size(px(12.0))
                                                                                .text_color(move || {
                                                                                    theme().destructive
                                                                                }),
                                                                        )
                                                                        .into_element();
                                                                }
                                                                let session =
                                                                    preview_doc.borrow().session.clone();
                                                                rich_editor()
                                                                    .editor(session)
                                                                    .w_full()
                                                                    .test_id("split-preview")
                                                                    .editable(false)
                                                                    .classes(preview_classes(size, leading))
                                                                    .styles(editor_styles())
                                                                    .into_element()
                                                            }
                                                        });
                                                        return view()
                                                            .w_full()
                                                            .flex_row()
                                                            .gap(px(16.0))
                                                            .child(
                                                                view()
                                                                    .flex_1()
                                                                    .min_w(px(0.0))
                                                                    .child(source_pane),
                                                            )
                                                            .child(
                                                                view()
                                                                    .flex_1()
                                                                    .min_w(px(0.0))
                                                                    .border_l(px(1.0))
                                                                    .border_color(move || theme().border)
                                                                    .pl(px(16.0))
                                                                    .child(preview),
                                                            )
                                                            .into_element();
                                                    } else {
                                                        let cb = on_change.clone();
                                                        let open = open_ai.clone();
                                                        let format = format_bubble.clone();
                                                        let copy_rich = copy_bubble.clone();
                                                        let doc_for_selection =
                                                            doc_for_selection.clone();
                                                        let drop_doc = doc_for_selection.clone();
                                                        let drop_refresh = refresh_for_drop.clone();
                                                        let drop_message = message_for_drop;
                                                        let paste_doc = doc_for_selection.clone();
                                                        let paste_refresh =
                                                            refresh_for_drop.clone();
                                                        let paste_message = message_for_drop;
                                                        rich_editor()
                                                        .editor(session.clone())
                                                        .w_full()
                                                        .test_id("editor")
                                                        .auto_focus(true)
                                                        .editable(!ai_review.get() && !reading.get())
                                                        .focus_mode(Some("deepest".into()))
                                                        .classes(editor_classes(focus, size, leading))
                                                        .styles(editor_styles())
                                                        // 启动页已经是空状态提示，正文不再重复一遍。
                                                        .placeholder(move || {
                                                            if doc_path.get().is_none() {
                                                                None
                                                            } else {
                                                                Some(SharedString::from(
                                                                    "开始写作，或按 ⌘O 打开 Markdown 文件",
                                                                ))
                                                            }
                                                        })
                                                        .on_change(
                                                            move |change: &RichEditorChange| {
                                                                cb(change)
                                                            },
                                                        )
                                                        .on_file_drop({
                                                            let doc = drop_doc.clone();
                                                            let refresh = drop_refresh.clone();
                                                            let message = drop_message;
                                                            move |event: &FileDropEvent| {
                                                                let paths: Vec<PathBuf> = event
                                                                    .uris
                                                                    .iter()
                                                                    .filter_map(|uri| {
                                                                        uri.strip_prefix("file://")
                                                                            .map(percent_decode)
                                                                    })
                                                                    .map(PathBuf::from)
                                                                    .collect();
                                                                insert_images(
                                                                    &doc, &refresh, &message, paths,
                                                                );
                                                            }
                                                        })
                                                        .on_paste_files({
                                                            let doc = paste_doc.clone();
                                                            let refresh = paste_refresh.clone();
                                                            let message = paste_message;
                                                            move |paste: &RichEditorPastedFiles| {
                                                                let dir = doc.borrow().assets_dir();
                                                                let mut errors = Vec::new();
                                                                for file in &paste.files {
                                                                    match save_image_file(
                                                                        &dir, &file.name,
                                                                        &file.mime, &file.data,
                                                                    ) {
                                                                        Ok(path) => {
                                                                            let alt = Path::new(
                                                                                &file.name,
                                                                            )
                                                                            .file_stem()
                                                                            .and_then(|s| {
                                                                                s.to_str()
                                                                            })
                                                                            .unwrap_or("图片");
                                                                            if let Err(e) = doc
                                                                        .borrow_mut()
                                                                        .insert_image(
                                                                            &path.to_string_lossy(),
                                                                            alt,
                                                                        )
                                                                    {
                                                                        errors.push(e);
                                                                    }
                                                                        }
                                                                        Err(e) => errors.push(e),
                                                                    }
                                                                }
                                                                let uris: Vec<PathBuf> = paste
                                                                    .uris
                                                                    .iter()
                                                                    .filter_map(|uri| {
                                                                        file_uri_to_path(uri)
                                                                    })
                                                                    .collect();
                                                                if !uris.is_empty() {
                                                                    insert_images(
                                                                        &doc, &refresh, &message,
                                                                        uris,
                                                                    );
                                                                } else {
                                                                    if !errors.is_empty() {
                                                                        message.set(Some(
                                                                            errors.join("；"),
                                                                        ));
                                                                    }
                                                                    refresh();
                                                                }
                                                            }
                                                        })
                                                        .on_table_menu({
                                                            let show_table_menu = table_menu.clone();
                                                            move |menu: &RichEditorTableMenu| {
                                                                show_table_menu(menu)
                                                            }
                                                        })
                                                        .on_selection_change({
                                                            let scroll_for_selection = scroll_caret.clone();
                                                            let update_heading = update_heading.clone();
                                                            move |sel: &RichEditorSelection| {
                                                                let state = doc_for_selection
                                                                    .borrow()
                                                                    .session
                                                                    .state();
                                                                let from = sel.from as usize;
                                                                let to = sel.to as usize;
                                                                let text = if sel.empty {
                                                                    String::new()
                                                                } else {
                                                                    state.doc().text_between(
                                                                        from,
                                                                        to,
                                                                        Some("\n"),
                                                                        Some("\n"),
                                                                    )
                                                                };
                                                                selection.set(SelectionInfo {
                                                                    from,
                                                                    to,
                                                                    empty: sel.empty,
                                                                    text,
                                                                });
                                                                let size = state.doc().content().size();
                                                                let before = state.doc().text_between(
                                                                    0,
                                                                    from.min(size),
                                                                    Some("\n"),
                                                                    Some("\n"),
                                                                );
                                                                cursor_line.set(
                                                                    before.matches('\n').count() + 1,
                                                                );
                                                                cursor_column.set(
                                                                    before
                                                                        .rsplit('\n')
                                                                        .next()
                                                                        .unwrap_or("")
                                                                        .chars()
                                                                        .count()
                                                                        + 1,
                                                                );
                                                                update_heading();
                                                                let scroll_for_selection = scroll_for_selection.clone();
                                                                set_timeout(Duration::from_millis(16), move || {
                                                                    scroll_for_selection();
                                                                });
                                                            }
                                                        })
                                                        .bubble_menu(dynamic(move || {
                                                            if selection.get().empty
                                                                || reading.get()
                                                            {
                                                                return view().into_element();
                                                            }
                                                            let open = open.clone();
                                                            let format = format.clone();
                                                            let mark = |name: &'static str| {
                                                                let format = format.clone();
                                                                move || {
                                                                    format(
                                                                        "toggleMark",
                                                                        serde_json::json!({
                                                                            "name": name
                                                                        }),
                                                                    )
                                                                }
                                                            };
                                                            view()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(2.0))
                                                                .px(px(4.0))
                                                                .py(px(3.0))
                                                                .rounded(px(8.0))
                                                                .bg(move || theme().popover)
                                                                .border(px(1.0))
                                                                .border_color(move || {
                                                                    theme().border
                                                                })
                                                                .shadow_sm()
                                                                .child(bubble_format_button(
                                                                    "加粗所选",
                                                                    Icon::Bold,
                                                                    mark("bold"),
                                                                ))
                                                                .child(bubble_format_button(
                                                                    "斜体所选",
                                                                    Icon::Italic,
                                                                    mark("italic"),
                                                                ))
                                                                .child(bubble_format_button(
                                                                    "删除线所选",
                                                                    Icon::Strike,
                                                                    mark("strike"),
                                                                ))
                                                                .child(bubble_format_button(
                                                                    "行内代码所选",
                                                                    Icon::Code,
                                                                    mark("code"),
                                                                ))
                                                                .child(bubble_format_button(
                                                                    "复制为富文本",
                                                                    Icon::Copy,
                                                                    {
                                                                        let copy_rich =
                                                                            copy_rich.clone();
                                                                        move || copy_rich()
                                                                    },
                                                                ))
                                                                .child(
                                                                    view()
                                                                        .mx(px(3.0))
                                                                        .w(px(1.0))
                                                                        .h(px(16.0))
                                                                        .bg(move || theme().border),
                                                                )
                                                                .child(bar_button(
                                                                    "AI 写作",
                                                                    move || open(),
                                                                ))
                                                                .into_element()
                                                        }))
                                                        .into_element()
                                                    }
                                                }
                                            }),
                                        ),
                                    )
                                    .child(dynamic({
                                        let format = format.clone();
                                        let insert_table = insert_table.clone();
                                        let insert_toc = insert_toc.clone();
                                        let doc = doc.clone();
                                        let refresh = refresh.clone();
                                        move || {
                                            slash_menu_view(
                                                format.clone(),
                                                insert_table.clone(),
                                                insert_toc.clone(),
                                                doc.clone(),
                                                refresh.clone(),
                                                slash_open,
                                                slash_query,
                                                slash_x,
                                                slash_y,
                                                slash_from,
                                                slash_head,
                                                source_mode,
                                            )
                                        }
                                    }))
                                    .child(dynamic(move || {
                                        if typewriter.get() {
                                            view()
                                                .h(move || {
                                                    px((scroll_viewport.get() * 1.2).max(360.0))
                                                })
                                                .into_element()
                                        } else {
                                            view().into_element()
                                        }
                                    })),
                                ),
                        ),
                ),
        )
        .child(
            view()
                .h(px(28.0))
                .px(px(14.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(14.0))
                .border_t(px(1.0))
                .border_color(move || theme().border)
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground)
                .child(
                    text(move || {
                        message.get().unwrap_or_else(|| {
                            doc_path.get().map(|p| display_path(&p)).unwrap_or_default()
                        })
                    })
                    .text_size(px(11.0))
                    .text_overflow(nsh_core::EllipsizeMode::Middle)
                    .flex_1(),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(text(move || {
                            format!("{}:{}", cursor_line.get(), cursor_column.get())
                        }))
                        .child(status_separator())
                        .child(
                            text(move || line_ending.get().label())
                                .tooltip(hint_bubble(move || {
                                    "当前行尾符；文件菜单可切换 LF / CRLF".to_string()
                                })),
                        )
                        .child(status_separator())
                        .child(
                            text(move || encoding.get().to_string())
                                .tooltip(hint_bubble(move || {
                                    "保存编码；文件菜单可切换 UTF-8 / GBK".to_string()
                                })),
                        )
                        .child(dynamic(move || {
                            let selected = selection.get();
                            if selected.empty {
                                return view().into_element();
                            }
                            let chars = selected
                                .text
                                .chars()
                                .filter(|c| !c.is_whitespace())
                                .count();
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(10.0))
                                .child(status_separator())
                                .child(text(format!("已选 {chars} 字符")))
                                .into_element()
                        }))
                        .child(dynamic(move || {
                            let counted = stats.get();
                            if counted.words == 0 {
                                return view().into_element();
                            }
                            let detail = counted.clone();
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(10.0))
                                .child(status_separator())
                                .child(
                                    text(status_text(counted)).tooltip(hint_bubble(move || {
                                        format!("{} 字符 · {} 行", detail.chars, detail.lines)
                                    })),
                                )
                                .into_element()
                        })),
                ),
        )
        .child(dynamic({
            let close = close_ai.clone();
            let open_settings = open_ai_settings.clone();
            let start = start_ai.clone();
            let stop = stop_ai.clone();
            let copy = copy_ai.clone();
            let apply = apply_ai.clone();
            move || {
                if !ai_open.get() {
                    return view().into_element();
                }

                let header = view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(move || match ai_action.get() {
                            Some(action) => format!("AI 写作 · {}", action.label()),
                            None => "AI 写作".to_string(),
                        })
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(ai_actions_button(start.clone()))
                            .child(bar_button("设置", {
                                let open_settings = open_settings.clone();
                                move || open_settings()
                            }))
                            .child(icon_button(Icon::Close, "关闭", "关闭 AI 面板", {
                                let close = close.clone();
                                move || close()
                            })),
                    );

                let chips = Action::ALL.into_iter().map(|action| {
                    let start = start.clone();
                    button()
                        .h(px(28.0))
                        .px(px(13.0))
                        .items_center()
                        .rounded(px(14.0))
                        .accessibility_label(action.label())
                        .selected(move || ai_action.get() == Some(action))
                        .bg(move || {
                            if ai_action.get() == Some(action) {
                                theme().primary
                            } else {
                                theme().secondary
                            }
                        })
                        .hover(|style| {
                            style.bg(move || {
                                if ai_action.get() == Some(action) {
                                    theme().primary.opacity(0.9)
                                } else {
                                    theme().accent
                                }
                            })
                        })
                        .focus_visible(|style| {
                            style.bg(move || theme().primary.opacity(0.9))
                        })
                        .on_press(move || start(action))
                        .child(
                            text(action.label())
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || {
                                    if ai_action.get() == Some(action) {
                                        theme().primary_foreground
                                    } else {
                                        theme().secondary_foreground
                                    }
                                }),
                        )
                });

                // 预览按 Markdown 渲染：AI 输出里的标题、列表和代码围栏
                // 与正文同样排版，流式追加时只重排末尾变化的块。
                let preview = view()
                    .w_full()
                    .min_h(px(96.0))
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .border(px(1.0))
                    .border_color(move || theme().border)
                    .bg(move || theme().muted)
                    .child(scroll().max_h(px(240.0)).child(dynamic(move || {
                        if ai_result.get().is_empty() {
                            let placeholder = if ai_state.get() == AiState::Running {
                                "生成中…"
                            } else {
                                "选中文字后选择动作；续写会把光标前的内容作为上下文。"
                            };
                            return text(placeholder)
                                .text_size(px(14.0))
                                .line_height(px(23.0))
                                .text_color(move || theme().foreground)
                                .into_element();
                        }
                        let mut classes = TextViewClasses::default();
                        classes.root = Some("text-[14px] leading-[23px]".into());
                        let mut options = MarkdownOptions::default();
                        options.streaming = true;
                        text_view()
                            .markdown(move || Some(SharedString::from(ai_result.get())))
                            .options(options)
                            .classes(classes)
                            .into_element()
                    })));

                // 空闲时没有可执行动作，底部那行就不出现，免得只剩一个按钮悬在半空。
                let footer = view()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .when(ai_state.get() == AiState::Running, |el| {
                        el.child(bar_button("停止", {
                            let stop = stop.clone();
                            move || stop()
                        }))
                    })
                    .when(ai_state.get() == AiState::Done, |el| {
                        el.child(bar_button("复制", {
                            let copy = copy.clone();
                            move || copy()
                        }))
                        .child(primary_button(
                            if selection.get().empty {
                                "插入"
                            } else {
                                "替换"
                            },
                            {
                                let apply = apply.clone();
                                move || apply()
                            },
                        ))
                    })
                    .when(ai_state.get() == AiState::Failed, |el| {
                        el.child(bar_button("重试", {
                            let start = start.clone();
                            let action = ai_action.get().unwrap_or(Action::Polish);
                            move || start(action)
                        }))
                    });

                view()
                    .absolute()
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(34.0))
                    .px(px(16.0))
                    .flex_row()
                    .justify_center()
                    .child(
                        view()
                            .w_full()
                            .max_w(px(680.0))
                            .max_h(px(520.0))
                            .flex_col()
                            .gap(px(12.0))
                            .p(px(16.0))
                            .rounded(px(14.0))
                            .bg(move || theme().popover)
                            .border(px(1.0))
                            .border_color(move || theme().border)
                            .shadow_lg()
                            .child(header)
                            .child(
                                view()
                                    .flex_col()
                                    .gap(px(10.0))
                                    .child(view().flex_row().flex_wrap().gap(px(6.0)).child(chips))
                                    .when(!ai_key_saved.get(), |el| {
                                        el.child(
                                            text("尚未配置 API key；点「设置」填写后再使用 AI。")
                                                .text_size(px(12.0))
                                                .text_color(move || theme().muted_foreground),
                                        )
                                    })
                                    .when(ai_error.get().is_some(), |el| {
                                        el.child(
                                            text(move || ai_error.get().unwrap_or_default())
                                                .text_size(px(12.0))
                                                .text_color(move || theme().destructive),
                                        )
                                    })
                                    .child(preview)
                                    .when(ai_state.get() != AiState::Idle, |el| el.child(footer)),
                            ),
                    )
                    .into_element()
            }
        }))
        .child(dynamic({
            let close = move || {
                ai_settings_open.set(false);
                ai_settings_error.set(None);
            };
            let save = save_ai_settings.clone();
            move || {
                if !ai_settings_open.get() {
                    return view().into_element();
                }
                let settings_form = view()
                    .flex_col()
                    .gap(px(8.0))
                    .child(field_row(
                        "供应商",
                        input()
                            .test_id("ai-provider")
                            .value(move || ai_provider.get())
                            .placeholder("DeepSeek / OpenAI / Ollama")
                            .h(px(28.0))
                            .px(px(8.0))
                            .rounded(px(5.0))
                            .border(px(1.0))
                            .border_color(move || theme().input)
                            .bg(move || theme().background)
                            .on_change(move |value: &str| ai_provider.set(value.to_string())),
                    ))
                    .child(field_row(
                        "Base URL",
                        input()
                            .test_id("ai-base-url")
                            .value(move || ai_base_url.get())
                            .placeholder("https://api.deepseek.com/v1")
                            .h(px(28.0))
                            .px(px(8.0))
                            .rounded(px(5.0))
                            .border(px(1.0))
                            .border_color(move || theme().input)
                            .bg(move || theme().background)
                            .on_change(move |value: &str| ai_base_url.set(value.to_string())),
                    ))
                    .child(field_row(
                        "模型",
                        input()
                            .test_id("ai-model")
                            .value(move || ai_model.get())
                            .placeholder("deepseek-chat")
                            .h(px(28.0))
                            .px(px(8.0))
                            .rounded(px(5.0))
                            .border(px(1.0))
                            .border_color(move || theme().input)
                            .bg(move || theme().background)
                            .on_change(move |value: &str| ai_model.set(value.to_string())),
                    ))
                    .child(field_row(
                        "API Key",
                        input()
                            .test_id("ai-key")
                            .masked(true)
                            .value(move || ai_key.get())
                            .placeholder(if ai_key_saved.get() {
                                "已保存，留空则不修改"
                            } else {
                                "粘贴 API key"
                            })
                            .h(px(28.0))
                            .px(px(8.0))
                            .rounded(px(5.0))
                            .border(px(1.0))
                            .border_color(move || theme().input)
                            .bg(move || theme().background)
                            .on_change(move |value: &str| ai_key.set(value.to_string())),
                    ))
                    .child(
                        text(move || {
                            if ai_key_saved.get() {
                                "Key 存在本机设置文件，权限 0600。".to_string()
                            } else {
                                "Key 尚未设置；保存后写入本机设置文件。".to_string()
                            }
                        })
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                    )
                    .when(ai_settings_error.get().is_some(), |el| {
                        el.child(
                            text(move || ai_settings_error.get().unwrap_or_default())
                                .text_size(px(11.0))
                                .text_color(move || theme().destructive),
                        )
                    })
                    .child(
                        view().flex_row().justify_end().child(
                            button()
                                .test_id("ai-settings-save")
                                .accessibility_label("保存")
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(move || theme().primary)
                                .hover(|style| style.bg(move || theme().primary.opacity(0.88)))
                                .focus_visible(|style| {
                                    style.bg(move || theme().primary.opacity(0.88))
                                })
                                .on_press({
                                    let save = save.clone();
                                    move || save()
                                })
                                .child(
                                    text("保存")
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || theme().primary_foreground),
                                ),
                        ),
                    );

                view()
                    .absolute()
                    .left(px(0.0))
                    .right(px(0.0))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .bg(move || theme().background.opacity(0.96))
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .px(px(16.0))
                    .child(
                        view()
                            .w_full()
                            .max_w(px(520.0))
                            .flex_col()
                            .gap(px(12.0))
                            .p(px(16.0))
                            .rounded(px(12.0))
                            .bg(move || theme().popover)
                            .border(px(1.0))
                            .border_color(move || theme().border)
                            .shadow_lg()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        text("AI 设置")
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(bar_button("关闭", close)),
                            )
                            .child(settings_form),
                    )
                    .into_element()
            }
        }))

        .child(dynamic({
            move || {
                if !shortcuts_open.get() {
                    return view().into_element();
                }
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .bg(move || theme().background.opacity(0.55))
                    .flex_col()
                    .items_center()
                    .pt(px(70.0))
                    .on_press(move || shortcuts_open.set(false))
                    .child(shortcut_sheet())
                    .into_element()
            }
        }))
        .child(dynamic({
            let recompute = recompute_quick.clone();
            let open_doc = open_doc.clone();
            let close = close_quick.clone();
            move || {
                if !quick_open.get() {
                    return view().into_element();
                }
                let open_first = {
                    let open_doc = open_doc.clone();
                    let close = close.clone();
                    Rc::new(move || {
                        if let Some(path) = quick_results.get_untracked().first() {
                            open_doc(PathBuf::from(path));
                            close();
                        }
                    }) as Rc<dyn Fn()>
                };
                let on_submit = open_first.clone();
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .bg(move || theme().background.opacity(0.55))
                    .flex_col()
                    .items_center()
                    .pt(px(80.0))
                    .child(
                        view()
                            .w_full()
                            .max_w(px(520.0))
                            .flex_col()
                            .rounded(px(10.0))
                            .bg(move || theme().popover)
                            .border(px(1.0))
                            .border_color(move || theme().border)
                            .shadow_lg()
                            .overflow_hidden()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .border_b(px(1.0))
                                    .border_color(move || theme().border)
                                    .child(
                                        input()
                                            .auto_focus(true)
                                            .value(move || quick_query.get())
                                            .placeholder("搜索最近文件…")
                                            .test_id("快速搜索")
                                            .h(px(28.0))
                                            .flex_1()
                                            .on_change({
                                                let recompute = recompute.clone();
                                                move |text: &str| {
                                                    quick_query.set(text.to_string());
                                                    recompute();
                                                }
                                            })
                                            .on_submit(move |_: &str| on_submit()),
                                    )
                                    .child(bar_button("关闭", {
                                        let close = close.clone();
                                        move || close()
                                    })),
                            )
                            .child(dynamic({
                                let open_doc = open_doc.clone();
                                let close = close.clone();
                                move || {
                                    let results = quick_results.get();
                                    if results.is_empty() {
                                        return view()
                                            .p(px(12.0))
                                            .child(
                                                text("没有最近文件")
                                                    .text_size(px(12.0))
                                                    .text_color(move || theme().muted_foreground),
                                            )
                                            .into_element();
                                    }
                                    let rows = results
                                        .into_iter()
                                        .map(|path| {
                                            let buffer = PathBuf::from(&path);
                                            let name = buffer
                                                .file_name()
                                                .map(|name| name.to_string_lossy().to_string())
                                                .unwrap_or_else(|| path.clone());
                                            let parent = buffer
                                                .parent()
                                                .map(|dir| dir.to_string_lossy().to_string())
                                                .unwrap_or_default();
                                            let open = open_doc.clone();
                                            let close = close.clone();
                                            view()
                                                .px(px(10.0))
                                                .py(px(6.0))
                                                .rounded(px(5.0))
                                                .hover(|style| style.bg(move || theme().accent))
                                                .on_press(move || {
                                                    open(buffer.clone());
                                                    close();
                                                })
                                                .child(
                                                    view()
                                                        .w(px(440.0))
                                                        .flex_col()
                                                        .child(
                                                            text(name)
                                                                .text_size(px(12.0))
                                                                .text_color(move || {
                                                                    theme().foreground
                                                                })
                                                                .whitespace_nowrap()
                                                                .text_overflow(
                                                                    nsh_core::EllipsizeMode::Tail,
                                                                ),
                                                        )
                                                        .child(
                                                            text(parent)
                                                                .text_size(px(10.0))
                                                                .text_color(move || {
                                                                    theme().muted_foreground
                                                                })
                                                                .whitespace_nowrap()
                                                                .text_overflow(
                                                                    nsh_core::EllipsizeMode::Middle,
                                                                ),
                                                        ),
                                                )
                                        })
                                        .collect::<Vec<_>>();
                                    view().p(px(6.0)).flex_col().children(rows).into_element()
                                }
                            })),
                    )
                    .into_element()
            }
        }))
        .child(dynamic({
            let commands = commands.clone();
            let close = close_commands.clone();
            move || {
                if !command_open.get() {
                    return view().into_element();
                }
                let run_first: Rc<dyn Fn()> = {
                    let commands = commands.clone();
                    let close = close.clone();
                    Rc::new(move || {
                        let query = command_query.get_untracked().trim().to_lowercase();
                        let first = commands
                            .iter()
                            .find(|command| palette_matches(command, &query))
                            .map(|command| command.run.clone());
                        close();
                        if let Some(run) = first {
                            run();
                        }
                    })
                };
                let submit = run_first.clone();
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .bg(move || theme().background.opacity(0.55))
                    .flex_col()
                    .items_center()
                    .pt(px(80.0))
                    .child(
                        view()
                            .w_full()
                            .max_w(px(560.0))
                            .flex_col()
                            .rounded(px(10.0))
                            .bg(move || theme().popover)
                            .border(px(1.0))
                            .border_color(move || theme().border)
                            .shadow_lg()
                            .overflow_hidden()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .border_b(px(1.0))
                                    .border_color(move || theme().border)
                                    .child(
                                        input()
                                            .auto_focus(true)
                                            .value(move || command_query.get())
                                            .placeholder("输入命令名称或关键词…")
                                            .test_id("命令面板输入")
                                            .h(px(28.0))
                                            .flex_1()
                                            .on_change(move |text: &str| {
                                                command_query.set(text.to_string());
                                            })
                                            .on_submit(move |_: &str| submit()),
                                    )
                                    .child(bar_button("关闭", {
                                        let close = close.clone();
                                        move || close()
                                    })),
                            )
                            .child(dynamic({
                                let commands = commands.clone();
                                let close = close.clone();
                                move || {
                                    let query = command_query.get().trim().to_lowercase();
                                    let matches = commands
                                        .iter()
                                        .filter(|command| palette_matches(command, &query))
                                        .take(12)
                                        .collect::<Vec<_>>();
                                    if matches.is_empty() {
                                        return view()
                                            .p(px(12.0))
                                            .child(
                                                text("没有匹配的命令")
                                                    .text_size(px(12.0))
                                                    .text_color(move || theme().muted_foreground),
                                            )
                                            .into_element();
                                    }
                                    let rows = matches
                                        .into_iter()
                                        .enumerate()
                                        .map(|(index, command)| {
                                            let run = command.run.clone();
                                            let close = close.clone();
                                            let label = command.label;
                                            let shortcut = command.shortcut;
                                            let selected = index == 0;
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(16.0))
                                                .px(px(10.0))
                                                .py(px(6.0))
                                                .rounded(px(5.0))
                                                .role(AccessibilityRole::Option)
                                                .accessibility_state(move || {
                                                    AccessibilityState {
                                                        selected,
                                                        ..AccessibilityState::default()
                                                    }
                                                })
                                                .hover(|style| style.bg(move || theme().accent))
                                                .on_press(move || {
                                                    close();
                                                    run();
                                                })
                                                .child(
                                                    text(label)
                                                        .text_size(px(12.0))
                                                        .text_color(move || theme().foreground),
                                                )
                                                .child(
                                                    text(shortcut)
                                                        .text_size(px(10.0))
                                                        .text_color(move || theme().muted_foreground),
                                                )
                                        })
                                        .collect::<Vec<_>>();
                                    view()
                                        .p(px(6.0))
                                        .flex_col()
                                        .role(AccessibilityRole::Listbox)
                                        .children(rows)
                                        .into_element()
                                }
                            })),
                    )
                    .into_element()
            }
        }))
        .child(dynamic({
            let rows = settings_rows.clone();
            let close = close_settings.clone();
            move || {
                if !settings_open.get() {
                    return view().into_element();
                }
                let body = dynamic({
                    let rows = rows.clone();
                    move || settings_body(&rows, settings_query.get().trim())
                });
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .bg(move || theme().background.opacity(0.55))
                    .flex_col()
                    .items_center()
                    .pt(px(70.0))
                    .child(
                        view()
                            .w_full()
                            .max_w(px(620.0))
                            .flex_col()
                            .rounded(px(10.0))
                            .bg(move || theme().popover)
                            .border(px(1.0))
                            .border_color(move || theme().border)
                            .shadow_lg()
                            .overflow_hidden()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .border_b(px(1.0))
                                    .border_color(move || theme().border)
                                    .child(
                                        text("设置")
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        input()
                                            .auto_focus(true)
                                            .value(move || settings_query.get())
                                            .placeholder("搜索设置项…")
                                            .test_id("设置搜索")
                                            .h(px(28.0))
                                            .flex_1()
                                            .on_change(move |value: &str| {
                                                settings_query.set(value.to_string());
                                            }),
                                    )
                                    .child(bar_button("关闭", {
                                        let close = close.clone();
                                        move || close()
                                    })),
                            )
                            .child(body),
                    )
                    .into_element()
            }
        }))
        .child(dynamic({
            let doc = doc.clone();
            let refresh = refresh.clone();
            move || {
                let Some(target) = math_edit.get() else {
                    return view().into_element();
                };
                let pos = target.pos;
                let display = target.display;
                let close_math: Rc<dyn Fn()> = Rc::new(move || {
                    math_edit.set(None);
                    math_draft.set(String::new());
                });
                let save: Rc<dyn Fn()> = {
                    let doc = doc.clone();
                    let refresh = refresh.clone();
                    let close_math = close_math.clone();
                    Rc::new(move || {
                        if source_mode.get_untracked() {
                            message.set(Some("分屏预览只读；请在源码里修改公式".into()));
                            close_math();
                            return;
                        }
                        let tex = math_draft.get_untracked();
                        match doc
                            .borrow_mut()
                            .set_node_attr(pos, "tex", serde_json::json!(tex))
                        {
                            Ok(()) => {
                                close_math();
                                refresh();
                            }
                            Err(error) => message.set(Some(error)),
                        }
                    })
                };
                let submit = save.clone();
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .bg(move || theme().background.opacity(0.55))
                    .flex_col()
                    .items_center()
                    .pt(px(90.0))
                    .child(
                        view()
                            .w_full()
                            .max_w(px(560.0))
                            .flex_col()
                            .gap(px(10.0))
                            .p(px(14.0))
                            .rounded(px(10.0))
                            .bg(move || theme().popover)
                            .border(px(1.0))
                            .border_color(move || theme().border)
                            .shadow_lg()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        text("编辑公式")
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(bar_button("取消", {
                                        let close_math = close_math.clone();
                                        move || close_math()
                                    })),
                            )
                            .child(
                                input()
                                    .auto_focus(true)
                                    .test_id("math-editor-input")
                                    .value(move || math_draft.get())
                                    .placeholder("输入 LaTeX 公式…")
                                    .h(px(30.0))
                                    .px(px(8.0))
                                    .rounded(px(5.0))
                                    .border(px(1.0))
                                    .border_color(move || theme().input)
                                    .bg(move || theme().background)
                                    .on_change(move |value: &str| {
                                        math_draft.set(value.to_string());
                                    })
                                    .on_submit(move |_: &str| submit()),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .min_h(px(72.0))
                                    .p(px(10.0))
                                    .rounded(px(6.0))
                                    .border(px(1.0))
                                    .border_color(move || theme().border)
                                    .bg(move || theme().background)
                                    .items_center()
                                    .justify_center()
                                    .child(dynamic(move || {
                                        let draft = math_draft.get();
                                        if draft.trim().is_empty() {
                                            return text("预览")
                                                .text_size(px(12.0))
                                                .text_color(move || theme().muted_foreground)
                                                .into_element();
                                        }
                                        match crate::math_render::formula(&draft, display, 20.0) {
                                            Some(formula) => formula,
                                            None => text("LaTeX 语法无法排版")
                                                .text_size(px(12.0))
                                                .text_color(move || theme().destructive)
                                                .into_element(),
                                        }
                                    })),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .justify_end()
                                    .gap(px(6.0))
                                    .child(bar_button("保存", {
                                        let save = save.clone();
                                        move || save()
                                    })),
                            ),
                    )
                    .into_element()
            }
        }))
        .child(dynamic(move || {
            let Some(source) = mermaid_view.get() else {
                return view().into_element();
            };
            let close = move || {
                mermaid_view.set(None);
                mermaid_zoom.set(1.0);
            };
            let zoom = mermaid_zoom.get();
            let body: AnyElement = match crate::mermaid::render_svg(&source) {
                Ok(svg) => nsh_core::element::svg(
                    nsh_core::element::ImageSrc::svg_markup(&svg),
                )
                .w(px((760.0 * zoom).max(240.0)))
                .into_element(),
                Err(error) => text(format!("Mermaid 渲染失败：{error}"))
                    .text_size(px(13.0))
                    .text_color(move || theme().destructive)
                    .into_element(),
            };
            view()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .bg(move || theme().background.opacity(0.96))
                .flex_col()
                .child(
                    view()
                        .h(px(40.0))
                        .px(px(12.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .border_b(px(1.0))
                        .border_color(move || theme().border)
                        .child(
                            text("Mermaid 图表")
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(bar_button("缩小", {
                                    move || {
                                        let next = (mermaid_zoom.get_untracked() - 0.25).max(0.5);
                                        mermaid_zoom.set(next);
                                    }
                                }))
                                .child(
                                    text(format!("{}%", (zoom * 100.0).round() as i32))
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground),
                                )
                                .child(bar_button("放大", {
                                    move || {
                                        let next = (mermaid_zoom.get_untracked() + 0.25).min(3.0);
                                        mermaid_zoom.set(next);
                                    }
                                }))
                                .child(bar_button("重置", {
                                    move || mermaid_zoom.set(1.0)
                                }))
                                .child(bar_button("关闭", {
                                    let close = close.clone();
                                    move || close()
                                })),
                        ),
                )
                .child(
                    scroll().size_full().child(
                        scroll().horizontal().child(
                            view()
                                .p(px(24.0))
                                .child(body),
                        ),
                    ),
                )
                .into_element()
        }))
        .child(dynamic(move || {
            let Some(src) = lightbox.get() else {
                return view().into_element();
            };
            let close = move || lightbox.set(None);
            view()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .flex_col()
                .items_center()
                .justify_center()
                .bg(black())
                .on_press(move || lightbox.set(None))
                .child(
                    view()
                        .max_w(px(1000.0))
                        .max_h(px(760.0))
                        .p(px(12.0))
                        .flex_col()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            image(nsh_core::element::ImageSrc::from(src))
                                .max_w(px(960.0))
                                .max_h(px(700.0))
                                .object_fit(ResizeMode::Contain),
                        )
                        .child(bar_button("关闭", close)),
                )
                .into_element()
        }))
}

fn insert_images(
    doc: &Rc<RefCell<Document>>,
    refresh: &Rc<dyn Fn()>,
    message: &Signal<Option<String>>,
    paths: Vec<PathBuf>,
) {
    let dir = doc.borrow().assets_dir();
    let mut errors = Vec::new();
    for path in paths {
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
        else {
            continue;
        };
        if !is_image_extension(&ext) {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "image.png".into());
        match fs::read(&path) {
            Ok(data) => match save_image_file(&dir, &name, mime_for_extension(&ext), &data) {
                Ok(saved) => {
                    let alt = Path::new(&name)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("图片");
                    if let Err(e) = doc.borrow_mut().insert_image(&saved.to_string_lossy(), alt) {
                        errors.push(e);
                    }
                }
                Err(e) => errors.push(e),
            },
            Err(e) => errors.push(format!("读取 {} 失败：{e}", path.display())),
        }
    }
    if !errors.is_empty() {
        message.set(Some(errors.join("；")));
    }
    refresh();
}

fn save_image_file(dir: &Path, name: &str, mime: &str, data: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("创建图片目录失败：{e}"))?;
    let original = Path::new(name);
    let extension = original
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .or_else(|| extension_for_mime(mime))
        .unwrap_or_else(|| "png".into());
    let stem: String = original
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let stem = if stem.is_empty() {
        "image".to_string()
    } else {
        stem
    };
    let mut path = dir.join(format!("{stem}.{extension}"));
    let mut counter = 1;
    while path.exists() {
        path = dir.join(format!("{stem}-{counter}.{extension}"));
        counter += 1;
    }
    fs::write(&path, data).map_err(|e| format!("保存图片 {} 失败：{e}", path.display()))?;
    Ok(path)
}

fn is_image_extension(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "heic" | "avif"
    )
}

fn extension_for_mime(mime: &str) -> Option<String> {
    let ext = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/bmp" => "bmp",
        "image/heic" => "heic",
        "image/avif" => "avif",
        _ => return None,
    };
    Some(ext.to_string())
}

fn mime_for_extension(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "heic" => "image/heic",
        "avif" => "image/avif",
        _ => "image/png",
    }
}

fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    Some(PathBuf::from(percent_decode(rest)))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(value) = u8::from_str_radix(&input[i + 1..i + 3], 16)
        {
            out.push(value);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn apply_theme_json(json: &str) -> bool {
    match nsh_base::tokens_of(Some(json)) {
        Ok(tokens) => {
            nsh_core::element::set_tokens(tokens);
            true
        }
        Err(error) => {
            eprintln!("[theme] {error}");
            false
        }
    }
}

fn activate_app() {
    nsh_core::element::run_on_main_thread(|| {
        #[cfg(target_os = "macos")]
        {
            use objc2::MainThreadMarker;
            use objc2_app_kit::NSApplication;

            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            let app = NSApplication::sharedApplication(mtm);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
            let windows = app.windows();
            if let Some(window) = windows.iter().max_by(|a, b| {
                let area = |window: &objc2_app_kit::NSWindow| {
                    window.frame().size.width * window.frame().size.height
                };
                area(a).total_cmp(&area(b))
            }) {
                // 不设 CanJoinAllSpaces，也不调 orderFrontRegardless：前者让窗口
                // 脱离台前调度（Stage Manager）的分组，切到别的应用时它留在原地
                // 被遮挡，而不是收进左侧缩略图条；后者会把窗口强行压在别人的上面。
                if ACTIVATION_CENTERED.set(()).is_ok() {
                    window.center();
                }
                window.deminiaturize(None);
                window.makeKeyAndOrderFront(None);
            }
        }
    });
}

/// 同一个文件可能以符号链接的不同写法出现（macOS 的 /tmp 与 /private/tmp），
/// 打开前按真实路径判断，避免同一文件开出两个标签。
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn tab_label(path: Option<&Path>) -> String {
    path.and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "未命名".into())
}

fn apply_theme(name: &str) -> bool {
    let json = match name {
        "warm" => include_str!("../themes/warm.json"),
        "cobalt" => include_str!("../theme.json"),
        "graphite" => include_str!("../themes/graphite.json"),
        "celadon" => include_str!("../themes/celadon.json"),
        "rose-pine" => include_str!("../themes/rose-pine.json"),
        "nord" => include_str!("../themes/nord.json"),
        _ => include_str!("../theme.json"),
    };
    match nsh_base::tokens_of(Some(json)) {
        Ok(tokens) => {
            nsh_core::element::set_tokens(tokens);
            true
        }
        Err(error) => {
            eprintln!("[theme] {error}");
            false
        }
    }
}

fn file_export(
    doc: Rc<RefCell<Document>>,
    message: Signal<Option<String>>,
    export_running: Signal<bool>,
    format: &'static str,
    extension: &'static str,
    label: &'static str,
) -> Rc<dyn Fn()> {
    Rc::new(move || {
        if export_running.get() {
            return;
        }
        let (markdown, source_path) = {
            let doc = doc.borrow();
            let markdown = match doc.current_markdown() {
                Ok(markdown) => markdown,
                Err(error) => {
                    message.set(Some(error));
                    return;
                }
            };
            (markdown, doc.path.clone())
        };
        let Some(source_path) = source_path else {
            message.set(Some("先保存文档，再导出".into()));
            return;
        };
        let stem = source_path
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "未命名".into());
        let picked = FileDialog::new()
            .file_name(format!("{stem}.{extension}"))
            .filter(FileFilter::new(label, [extension]))
            .save_file();
        spawn(async move {
            let path = match picked.await {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(error) => {
                    message.set(Some(format!("保存对话框失败：{error}")));
                    return;
                }
            };
            export_running.set(true);
            message.set(Some(format!("正在导出 {label}…")));
            let target = path.clone();
            let result = nsh_core::element::blocking(move || {
                let dir = source_path.parent().unwrap_or_else(|| Path::new("."));
                let temp = dir.join(format!(".solomd-export-{}.md", std::process::id()));
                if let Err(error) = std::fs::write(&temp, markdown) {
                    return Err(format!("写入临时文件失败：{error}"));
                }
                let result = crate::export::export_document(&temp, &target, format);
                let _ = std::fs::remove_file(&temp);
                result
            })
            .await
            .map_err(|error| format!("导出任务失败：{error}"))
            .and_then(|result| result);
            export_running.set(false);
            match result {
                Ok(()) => message.set(Some(format!("已导出 {label}：{}", path.display()))),
                Err(error) => message.set(Some(error)),
            }
        });
    })
}

fn table_command(
    doc: Rc<RefCell<Document>>,
    message: Signal<Option<String>>,
    refresh: Rc<dyn Fn()>,
    name: &'static str,
) -> Rc<dyn Fn()> {
    Rc::new(move || match doc.borrow_mut().run_command(name) {
        Ok(true) => refresh(),
        Ok(false) => message.set(Some("请把光标放进表格".into())),
        Err(error) => message.set(Some(error)),
    })
}

fn print_preview(
    doc: Rc<RefCell<Document>>,
    message: Signal<Option<String>>,
    export_running: Signal<bool>,
    template: Signal<crate::export::Template>,
) -> Rc<dyn Fn()> {
    Rc::new(move || {
        if export_running.get() {
            return;
        }
        let (markdown, source_path) = {
            let doc = doc.borrow();
            let markdown = match doc.current_markdown() {
                Ok(markdown) => markdown,
                Err(error) => {
                    message.set(Some(error));
                    return;
                }
            };
            (markdown, doc.path.clone())
        };
        let Some(source_path) = source_path else {
            message.set(Some("先保存文档，再打印预览".into()));
            return;
        };
        spawn(async move {
            let chosen = template.get();
            export_running.set(true);
            message.set(Some(format!("正在按「{}」生成打印预览…", chosen.label())));
            let result = nsh_core::element::blocking(move || {
                let dir = source_path.parent().unwrap_or_else(|| Path::new("."));
                let temp_md = dir.join(format!(".solomd-print-{}.md", std::process::id()));
                let temp_pdf =
                    std::env::temp_dir().join(format!("solomd-print-{}.pdf", std::process::id()));
                if let Err(error) = std::fs::write(&temp_md, markdown) {
                    return Err(format!("写入临时文件失败：{error}"));
                }
                let result = crate::export::export_pdf_with(&temp_md, &temp_pdf, chosen);
                let _ = std::fs::remove_file(&temp_md);
                result.map(|()| temp_pdf)
            })
            .await
            .map_err(|error| format!("打印预览失败：{error}"))
            .and_then(|result| result);
            export_running.set(false);
            match result {
                Ok(pdf) => {
                    let _ = nsh_core::element::open_path(pdf).await;
                    message.set(None);
                }
                Err(error) => message.set(Some(error)),
            }
        });
    })
}

fn modified_at(path: &Path) -> Option<std::time::SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

fn normalize_for_compare(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
}

#[allow(clippy::too_many_arguments)]
fn find_bar(
    query: Signal<String>,
    replacement: Signal<String>,
    case: Signal<bool>,
    regex: Signal<bool>,
    whole: Signal<bool>,
    scope_on: Signal<bool>,
    error: Signal<Option<String>>,
    matches: Signal<Vec<(usize, usize)>>,
    active: Signal<usize>,
    recompute: Rc<dyn Fn()>,
    goto: Rc<dyn Fn(i64)>,
    replace_current: Rc<dyn Fn()>,
    replace_all: Rc<dyn Fn()>,
    toggle_case: Rc<dyn Fn()>,
    toggle_regex: Rc<dyn Fn()>,
    toggle_whole: Rc<dyn Fn()>,
    toggle_scope: Rc<dyn Fn()>,
    close: Rc<dyn Fn()>,
) -> impl IntoElement {
    let field = |value: Signal<String>, placeholder: &'static str| {
        let recompute = recompute.clone();
        let goto = goto.clone();
        input()
            .value(move || value.get())
            .placeholder(placeholder)
            .h(px(28.0))
            .px(px(9.0))
            .rounded(px(6.0))
            .test_id(placeholder)
            .border(px(1.0))
            .border_color(move || theme().input)
            .bg(move || theme().background)
            .on_change(move |text: &str| {
                value.set(text.to_string());
                recompute();
                goto(0);
            })
    };
    let count = move || {
        if error.get().is_some() {
            return "正则无效".to_string();
        }
        let total = matches.get().len();
        if total == 0 {
            "无匹配".to_string()
        } else {
            format!("{} / {}", active.get().min(total - 1) + 1, total)
        }
    };

    view()
        .w_full()
        .px(px(14.0))
        .py(px(7.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(view().w(px(220.0)).child(field(query, "查找")))
        .child(view().w(px(180.0)).child(field(replacement, "替换为")))
        .child(
            text(count)
                .w(px(56.0))
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(toggle_button("区分大小写", case, {
            let toggle_case = toggle_case.clone();
            move || toggle_case()
        }))
        .child(toggle_button("正则", regex, {
            let toggle_regex = toggle_regex.clone();
            move || toggle_regex()
        }))
        .child(toggle_button("整词", whole, {
            let toggle_whole = toggle_whole.clone();
            move || toggle_whole()
        }))
        .child(toggle_button("选区", scope_on, {
            let toggle_scope = toggle_scope.clone();
            move || toggle_scope()
        }))
        .child(bar_button("上一个", {
            let goto = goto.clone();
            move || goto(-1)
        }))
        .child(bar_button("下一个", {
            let goto = goto.clone();
            move || goto(1)
        }))
        .child(bar_button("替换", {
            let replace_current = replace_current.clone();
            move || replace_current()
        }))
        .child(bar_button("全部替换", {
            let replace_all = replace_all.clone();
            move || replace_all()
        }))
        .child(icon_button(Icon::Close, "关闭", "关闭查找", {
            let close = close.clone();
            move || close()
        }))
}

fn field_row(label: &'static str, field: impl IntoElement) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(
            text(label)
                .w(px(74.0))
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(view().flex_1().child(field))
}

fn format_rail(
    format: Rc<dyn Fn(&'static str, serde_json::Value)>,
    insert_image: Rc<dyn Fn()>,
    insert_table: Rc<dyn Fn()>,
) -> View {
    let run = |name: &'static str, args: serde_json::Value| {
        let format = format.clone();
        move || format(name, args.clone())
    };
    let mark = |name: &'static str| {
        let format = format.clone();
        let args = serde_json::json!({ "name": name });
        move || format("toggleMark", args.clone())
    };
    let heading = |level: u8| {
        let format = format.clone();
        move || format("toggleHeading", serde_json::json!({ "level": level }))
    };
    let separator = || {
        view()
            .mx(px(6.0))
            .w(px(1.0))
            .h(px(14.0))
            .bg(move || theme().border)
    };
    view()
        .h(px(34.0))
        .w_full()
        .px(px(12.0))
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .test_id("format-rail")
        .child(rail_slot(
            "format-h1",
            "一级标题",
            heading(1),
            rail_glyph("H1", FontWeight::SEMIBOLD),
        ))
        .child(rail_slot(
            "format-h2",
            "二级标题",
            heading(2),
            rail_glyph("H2", FontWeight::SEMIBOLD),
        ))
        .child(rail_slot(
            "format-body",
            "正文",
            run("setParagraph", serde_json::json!({})),
            rail_glyph("¶", FontWeight::MEDIUM),
        ))
        .child(separator())
        .child(rail_slot(
            "format-bold",
            "加粗",
            mark("bold"),
            icon(Icon::Bold, 16.0),
        ))
        .child(rail_slot(
            "format-italic",
            "斜体",
            mark("italic"),
            icon(Icon::Italic, 16.0),
        ))
        .child(rail_slot(
            "format-strike",
            "删除线",
            mark("strike"),
            icon(Icon::Strike, 16.0),
        ))
        .child(rail_slot(
            "format-code",
            "行内代码",
            mark("code"),
            icon(Icon::Code, 16.0),
        ))
        .child(separator())
        .child(rail_slot(
            "format-bullet",
            "无序列表",
            run("toggleBulletList", serde_json::json!({})),
            icon(Icon::ListBullet, 16.0),
        ))
        .child(rail_slot(
            "format-ordered",
            "有序列表",
            run("toggleOrderedList", serde_json::json!({})),
            icon(Icon::ListOrdered, 16.0),
        ))
        .child(rail_slot(
            "format-task",
            "任务列表",
            run("toggleTaskList", serde_json::json!({})),
            icon(Icon::ListTask, 16.0),
        ))
        .child(rail_slot(
            "format-quote",
            "引用",
            run("toggleBlockquote", serde_json::json!({})),
            icon(Icon::Quote, 16.0),
        ))
        .child(separator())
        .child(rail_slot(
            "format-codeblock",
            "代码块",
            run("toggleCodeBlock", serde_json::json!({})),
            icon(Icon::CodeBlock, 16.0),
        ))
        .child(rail_slot(
            "format-rule",
            "分隔线",
            run("setHorizontalRule", serde_json::json!({})),
            icon(Icon::Rule, 16.0),
        ))
        .child(rail_slot(
            "format-table",
            "插入表格",
            {
                let insert_table = insert_table.clone();
                move || insert_table()
            },
            icon(Icon::Table, 16.0),
        ))
        .child(rail_slot(
            "format-image",
            "插入图片",
            {
                let insert_image = insert_image.clone();
                move || insert_image()
            },
            icon(Icon::Image, 16.0),
        ))
}

/// 图标按钮的悬停提示。图标没有可见文字，动作名和快捷键要靠它补上。
fn hint_bubble(hint: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .bg(move || theme().popover)
        .border(px(1.0))
        .border_color(move || theme().border)
        .shadow_sm()
        .child(
            text(hint)
                .text_size(px(11.0))
                .text_color(move || theme().foreground),
        )
        .into_element()
}

/// 格式栏的悬停提示：作为按钮子节点挂上去，放在下方，不盖住上方标签栏。
fn hint_below(hint: &'static str) -> AnyElement {
    overlay()
        .hint(Duration::from_millis(500))
        .placement(Placement::Bottom)
        .offset(px(6.0))
        .margin(px(4.0))
        .pointer_events(PointerEvents::None)
        .child(
            view()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(move || theme().popover)
                .border(px(1.0))
                .border_color(move || theme().border)
                .shadow_sm()
                .child(
                    text(hint)
                        .text_size(px(11.0))
                        .text_color(move || theme().foreground),
                ),
        )
        .into_element()
}

/// 顶部工具与格式工具栏的按钮外壳：走 NSH 的 button 组件，
/// 这样角色、键盘焦点、选中状态和无障碍名都由组件负责。
fn icon_toggle(
    icon_kind: Icon,
    label: &'static str,
    hint: &'static str,
    active: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view().window_drag(false).child(
        button()
            .w(px(32.0))
            .h(px(30.0))
            .rounded(px(7.0))
            .items_center()
            .justify_center()
            .test_id(label)
            .accessibility_label(label)
            .selected(move || active())
            .text_color(move || {
                if active() {
                    theme().foreground
                } else {
                    theme().foreground.opacity(0.72)
                }
            })
            .bg(move || {
                if active() {
                    theme().accent
                } else {
                    theme().background.opacity(0.0)
                }
            })
            .hover(|s| s.bg(move || theme().accent))
            .focus_visible(|s| s.bg(move || theme().accent))
            .tooltip(hint_bubble(hint))
            .on_press(on_press)
            .child(icon(icon_kind, 17.0)),
    )
}

/// 不会点亮的图标按钮。
fn icon_button(
    icon_kind: Icon,
    label: &'static str,
    hint: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    icon_toggle(icon_kind, label, hint, || false, on_press)
}

/// 选区浮动条上的格式按钮：图标、无障碍名与悬停提示。
fn bubble_format_button(
    label: &'static str,
    icon_kind: Icon,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view().window_drag(false).child(
        button()
            .w(px(24.0))
            .h(px(24.0))
            .rounded(px(5.0))
            .items_center()
            .justify_center()
            .accessibility_label(label)
            .hover(|style| style.bg(move || theme().accent))
            .focus_visible(|style| style.bg(move || theme().accent))
            .tooltip(hint_bubble(label))
            .on_press(on_press)
            .child(icon(icon_kind, 15.0)),
    )
}

/// 快捷键速查里的键帽。
fn keycap(keys: &'static str) -> impl IntoElement {
    view()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            text(keys)
                .text_size(px(11.0))
                .font_family("monospace")
                .text_color(move || theme().muted_foreground),
        )
}

/// 工具栏里分组之间的竖线。
fn bar_divider() -> impl IntoElement {
    view()
        .mx(px(5.0))
        .w(px(1.0))
        .h(px(16.0))
        .bg(move || theme().border)
}

/// 格式栏的按钮外壳：字形或图标由调用处给。
fn rail_slot(
    test_id: &'static str,
    label: &'static str,
    on_press: impl Fn() + 'static,
    content: impl IntoElement,
) -> impl IntoElement {
    view().window_drag(false).child(
        button()
            .w(px(32.0))
            .h(px(26.0))
            .rounded(px(7.0))
            .items_center()
            .justify_center()
            .text_color(move || theme().foreground.opacity(0.82))
            .test_id(test_id)
            .accessibility_label(label)
            .hover(|s| s.bg(move || theme().accent))
            .focus_visible(|s| s.bg(move || theme().accent))
            .on_press(on_press)
            .child(content)
            .child(hint_below(label)),
    )
}

/// 用字形当图标的格式按钮（H1、H2、¶）。
fn rail_glyph(label: &'static str, weight: FontWeight) -> impl IntoElement {
    text(label)
        .text_size(px(11.5))
        .font_weight(weight)
        .text_color(move || theme().foreground)
}

/// 快捷键速查：两栏列出全部常用快捷键。
fn shortcut_sheet() -> impl IntoElement {
    const GROUPS: &[(&str, &[(&str, &str)])] = &[
        (
            "文件",
            &[
                ("新建标签页", "⌘T"),
                ("关闭标签页", "⌘W"),
                ("打开…", "⌘O"),
                ("保存", "⌘S"),
                ("另存为…", "⇧⌘S"),
                ("重新载入", "⇧⌘R"),
            ],
        ),
        (
            "编辑",
            &[
                ("撤销", "⌘Z"),
                ("重做", "⇧⌘Z"),
                ("粘贴为纯文本", "⇧⌘V"),
                ("复制为 Markdown", "⌥⌘C"),
                ("格式化文档", "⌥⌘L"),
                ("全选", "⌘A"),
                ("修复中文加粗", "无"),
            ],
        ),
        (
            "查找与跳转",
            &[
                ("查找与替换", "⌘F"),
                ("查找下一个", "⌘G"),
                ("查找上一个", "⇧⌘G"),
                ("快速打开", "⌘P"),
                ("命令面板", "⇧⌘P"),
                ("后退 / 前进", "⌥← / ⌥→"),
                ("大纲", "⇧⌘1"),
                ("最近文件", "⇧⌘2"),
            ],
        ),
        (
            "视图与排版",
            &[
                ("源码模式", "⌘/"),
                ("分屏预览", "⇧⌘D"),
                ("折叠当前标题", "⌥⌘F"),
                ("专注模式", "⇧⌘F"),
                ("打字机模式", "⇧⌘T"),
                ("快捷键速查", "⇧⌘/"),
            ],
        ),
    ];
    let column = |start: usize| {
        view().flex_col().gap(px(14.0)).children(
            GROUPS
                .iter()
                .skip(start)
                .take(2)
                .map(|(title, rows)| {
                    view()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            text(*title)
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .children(rows.iter().map(|(label, keys)| {
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(24.0))
                                .child(text(*label).text_size(px(12.0)))
                                .child(keycap(keys))
                        }))
                }),
        )
    };
    view()
        .w(px(520.0))
        .flex_col()
        .gap(px(14.0))
        .p(px(16.0))
        .rounded(px(10.0))
        .bg(move || theme().popover)
        .border(px(1.0))
        .border_color(move || theme().border)
        .shadow_lg()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text("快捷键")
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text("Esc 关闭")
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .flex_row()
                .gap(px(28.0))
                .child(column(0))
                .child(column(2)),
        )
}

fn bar_button(label: impl Into<SharedString>, on_press: impl Fn() + 'static) -> impl IntoElement {
    let label: SharedString = label.into();
    view().window_drag(false).child(
        button()
            .px(px(9.0))
            .py(px(4.0))
            .mr(px(2.0))
            .rounded(px(6.0))
            .hover(|s| s.bg(move || theme().accent))
            .on_press(on_press)
            .child(
                text(label)
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
            ),
    )
}

/// 文字切换按钮：打开时底色点亮。
fn toggle_button(
    label: impl Into<SharedString>,
    active: Signal<bool>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let label: SharedString = label.into();
    view().window_drag(false).child(
        button()
            .px(px(9.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .selected(move || active.get())
            .bg(move || {
                if active.get() {
                    theme().accent
                } else {
                    theme().background.opacity(0.0)
                }
            })
            .hover(|s| s.bg(move || theme().accent))
            .focus_visible(|s| s.bg(move || theme().accent))
            .on_press(on_press)
            .child(text(label).text_size(px(12.0)).text_color(move || {
                if active.get() {
                    theme().foreground
                } else {
                    theme().muted_foreground
                }
            })),
    )
}

/// AI 面板标题栏的动作菜单：五项写作动作放在这里，取代原先根视图的
/// 右键菜单，让编辑器的右键回到 NSH 自带的剪贴板菜单。
fn ai_actions_button(start: Rc<dyn Fn(Action)>) -> impl IntoElement {
    let items: Vec<MenuButtonItem> = Action::ALL
        .into_iter()
        .map(|action| MenuButtonItem::new(action.label(), action.label()))
        .collect();
    view().window_drag(false).child(
        menu_button()
            .items(items)
            .accessibility_label("AI 动作")
            .on_select(move |id: &SharedString| {
                let Some(action) = Action::ALL
                    .into_iter()
                    .find(|action| action.label() == id.as_ref())
                else {
                    return;
                };
                start(action);
            })
            .child(
                text("动作")
                    .text_size(px(12.0))
                    .text_color(move || theme().foreground),
            ),
    )
}

/// 主操作按钮：一个界面里只放一个，用来标示下一步。
fn primary_button(
    label: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let label: SharedString = label.into();
    view().window_drag(false).child(
        button()
            .px(px(14.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(move || theme().primary)
            .hover(|s| s.bg(move || theme().primary.opacity(0.88)))
            .on_press(on_press)
            .child(
                text(label)
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || theme().primary_foreground),
            ),
    )
}

/// 侧栏宽度：最近文件的路径按它留出可用宽度做省略。
const SIDEBAR_WIDTH: f32 = 248.0;

fn sidebar_empty(label: &'static str) -> View {
    view().px(px(8.0)).py(px(4.0)).child(
        text(label)
            .text_size(px(11.0))
            .text_color(move || theme().muted_foreground),
    )
}

fn sidebar_view(
    kind: SidebarKind,
    outline: Signal<Vec<OutlineItem>>,
    recent: Signal<Vec<String>>,
    doc_path: Signal<Option<PathBuf>>,
    current_heading: Signal<Option<usize>>,
    open_doc: Rc<dyn Fn(PathBuf)>,
    _document: Rc<RefCell<Document>>,
    jump: Rc<dyn Fn(usize)>,
    close: Rc<dyn Fn()>,
) -> impl IntoElement {
    let doc = doc_path;
    let outline_rows = move || {
        let items = outline.get();
        if items.is_empty() {
            return vec![sidebar_empty("没有标题")];
        }
        items
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let indent = px(6.0 + f32::from(item.level.saturating_sub(1)) * 12.0);
                let text_value = item.text.clone();
                let pos = item.pos;
                let jump = jump.clone();
                view()
                    .w_full()
                    .pl(indent)
                    .pr(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(move || {
                        if current_heading.get() == Some(index) {
                            theme().accent
                        } else {
                            theme().card.opacity(0.0)
                        }
                    })
                    .hover(|s| s.bg(move || theme().accent))
                    .tooltip(hint_bubble(SharedString::from(text_value.clone())))
                    .role(AccessibilityRole::Option)
                    .test_id("outline-item")
                    .accessibility_state(move || AccessibilityState {
                        selected: current_heading.get() == Some(index),
                        ..AccessibilityState::default()
                    })
                    .on_press(move || jump(pos))
                    .child(
                        text(text_value)
                            .text_size(px(12.5))
                            .text_color(move || theme().foreground)
                            .whitespace_nowrap()
                            .text_overflow(nsh_core::EllipsizeMode::Tail),
                    )
            })
            .collect::<Vec<_>>()
    };
    let recent_rows = move || {
        let current = doc.get();
        let paths = recent.get();
        if paths.is_empty() {
            return vec![sidebar_empty("没有最近文件")];
        }
        paths
            .into_iter()
            .take(10)
            .map(|p| {
                let path = PathBuf::from(&p);
                let active = current.as_ref() == Some(&path);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| p.clone());
                let parent = path
                    .parent()
                    .map(|d| d.to_string_lossy().to_string())
                    .unwrap_or_default();
                let open = open_doc.clone();
                view()
                    .w_full()
                    .py(px(5.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .bg(move || {
                        if active {
                            theme().accent
                        } else {
                            theme().card.opacity(0.0)
                        }
                    })
                    .hover(|s| s.bg(move || theme().accent))
                    .on_press({
                        let path = path.clone();
                        move || open(path.clone())
                    })
                    .child(
                        view()
                            .flex_col()
                            .child(
                                text(name)
                                    .text_size(px(12.0))
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(parent)
                                    .w(px(SIDEBAR_WIDTH - 44.0))
                                    .text_size(px(10.0))
                                    .text_color(move || theme().muted_foreground)
                                    .whitespace_nowrap()
                                    .text_overflow(nsh_core::EllipsizeMode::Middle),
                            ),
                    )
            })
            .collect::<Vec<_>>()
    };

    let title = match kind {
        SidebarKind::Outline => "大纲",
        SidebarKind::Recent => "最近文件",
    };
    let rows = match kind {
        SidebarKind::Outline => outline_rows(),
        SidebarKind::Recent => recent_rows(),
    };
    view()
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .flex_col()
        .border_r(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            view()
                .h(px(36.0))
                .pl(px(14.0))
                .pr(px(6.0))
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(title)
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view().pr(px(2.0)).child(icon_button(
                        Icon::ChevronLeft,
                        "关闭侧栏",
                        "关闭侧栏",
                        {
                            let close = close.clone();
                            move || close()
                        },
                    )),
                ),
        )
        .child(
            scroll().flex_1().child(
                view()
                    .px(px(8.0))
                    .py(px(8.0))
                    .flex_col()
                    .gap(px(2.0))
                    .children(rows),
            ),
        )
}

fn status_text(stats: Stats) -> String {
    format!("{} 字 · 约 {} 分钟", stats.words, stats.minutes)
}


/// 斜杠菜单：空段落里输入 `/` 时浮在光标附近的块插入列表。
fn slash_menu_view(
    format: Rc<dyn Fn(&'static str, serde_json::Value)>,
    insert_table: Rc<dyn Fn()>,
    insert_toc: Rc<dyn Fn()>,
    doc: Rc<RefCell<Document>>,
    refresh: Rc<dyn Fn()>,
    slash_open: Signal<bool>,
    slash_query: Signal<String>,
    slash_x: Signal<f32>,
    slash_y: Signal<f32>,
    slash_from: Signal<usize>,
    slash_head: Signal<usize>,
    source_mode: Signal<bool>,
) -> AnyElement {
    if !slash_open.get() || source_mode.get() {
        return view().into_element();
    }
    let query = slash_query.get().to_lowercase();
    let choose: Rc<dyn Fn(&'static str)> = Rc::new({
        let format = format.clone();
        let insert_table = insert_table.clone();
        let insert_toc = insert_toc.clone();
        let doc = doc.clone();
        let refresh = refresh.clone();
        move |id: &'static str| {
            let from = slash_from.get_untracked();
            let head = slash_head.get_untracked();
            let _ = doc.borrow_mut().replace_plain(from, head, "");
            match id {
                "h1" => format("toggleHeading", serde_json::json!({ "level": 1 })),
                "h2" => format("toggleHeading", serde_json::json!({ "level": 2 })),
                "h3" => format("toggleHeading", serde_json::json!({ "level": 3 })),
                "list" => format("toggleBulletList", serde_json::json!({})),
                "olist" => format("toggleOrderedList", serde_json::json!({})),
                "task" => format("toggleTaskList", serde_json::json!({})),
                "quote" => format("toggleBlockquote", serde_json::json!({})),
                "code" => format("toggleCodeBlock", serde_json::json!({})),
                "rule" => format("setHorizontalRule", serde_json::json!({})),
                "table" => insert_table(),
                "toc" => insert_toc(),
                _ => {}
            }
            refresh();
            slash_open.set(false);
            slash_query.set(String::new());
        }
    });
    let rows = SLASH_ITEMS
        .iter()
        .filter(|(id, label)| query.is_empty() || label.contains(&query) || id.contains(&query))
        .map(|(id, label)| {
            let choose = choose.clone();
            let id = *id;
            let label = *label;
            button()
                .w_full()
                .h(px(28.0))
                .px(px(10.0))
                .rounded(px(5.0))
                .items_center()
                .accessibility_label(label)
                .hover(|style| style.bg(move || theme().accent))
                .focus_visible(|style| style.bg(move || theme().accent))
                .on_press(move || choose(id))
                .child(
                    text(label)
                        .text_size(px(12.0))
                        .text_color(move || theme().foreground),
                )
                .into_element()
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return view().into_element();
    }
    view()
        .absolute()
        .left(move || px(slash_x.get().min(420.0)))
        .top(move || px(slash_y.get().min(520.0)))
        .w(px(190.0))
        .p(px(4.0))
        .flex_col()
        .gap(px(1.0))
        .rounded(px(8.0))
        .bg(move || theme().popover)
        .border(px(1.0))
        .border_color(move || theme().border)
        .shadow_lg()
        .test_id("slash-menu")
        .children(rows)
        .into_element()
}

/// 斜杠菜单的条目：命令 id 与显示名。
const SLASH_ITEMS: &[(&str, &str)] = &[
    ("h1", "一级标题"),
    ("h2", "二级标题"),
    ("h3", "三级标题"),
    ("list", "无序列表"),
    ("olist", "有序列表"),
    ("task", "任务列表"),
    ("quote", "引用"),
    ("code", "代码块"),
    ("rule", "分隔线"),
    ("table", "表格"),
    ("toc", "目录"),
];

/// 状态栏右侧的分隔符。
fn status_separator() -> impl IntoElement {
    view()
        .w(px(1.0))
        .h(px(9.0))
        .bg(move || theme().border)
}

/// 状态栏路径：主目录缩成 ~，其余原样。
fn display_path(path: &Path) -> String {
    match dirs::home_dir() {
        Some(home) => match path.strip_prefix(&home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        },
        None => path.display().to_string(),
    }
}

fn running_tests() -> bool {
    // 集成测试从 target/{debug,release}/{deps,build} 启动；不读取或改写用户的会话。
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let parts: Vec<String> = exe
        .components()
        .filter_map(|part| part.as_os_str().to_str().map(str::to_owned))
        .collect();
    parts.iter().any(|part| part == "target")
        && parts.iter().any(|part| part == "deps" || part == "build")
}

fn settings_body(rows: &[SettingRow], query: &str) -> AnyElement {
    let query = query.to_lowercase();
    let filtered = rows
        .iter()
        .filter(|row| settings_row_matches(row, &query))
        .collect::<Vec<_>>();
    if filtered.is_empty() {
        view()
            .p(px(12.0))
            .child(
                text("没有匹配的设置")
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
            )
            .into_element()
    } else {
        let mut children: Vec<AnyElement> = Vec::new();
        let mut section = "";
        for row in filtered {
            if row.section != section {
                section = row.section;
                children.push(
                    text(section)
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground)
                        .into_element(),
                );
            }
            let choices = row
                .choices
                .iter()
                .map(|choice| {
                    let active = choice.active.clone();
                    let active_bg = choice.active.clone();
                    let run = choice.run.clone();
                    let label = choice.label;
                    button()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .border(px(1.0))
                        .border_color(move || {
                            if active() {
                                theme().foreground
                            } else {
                                theme().border
                            }
                        })
                        .bg(move || {
                            if active_bg() {
                                theme().accent
                            } else {
                                theme().background
                            }
                        })
                        .on_press(move || run())
                        .child(
                            text(label)
                                .text_size(px(11.0))
                                .text_color(move || theme().foreground),
                        )
                        .into_element()
                })
                .collect::<Vec<_>>();
            children.push(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .child(
                        text(row.label)
                            .text_size(px(12.0))
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .children(choices),
                    )
                    .into_element(),
            );
        }
        scroll()
            .max_h(px(420.0))
            .child(view().p(px(6.0)).flex_col().gap(px(2.0)).children(children))
            .into_element()
    }
}

fn settings_row_matches(row: &SettingRow, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let haystack = format!("{} {} {}", row.section, row.label, row.keywords).to_lowercase();
    query.split_whitespace().all(|word| haystack.contains(word))
}

fn palette_matches(command: &PaletteCommand, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let haystack = format!("{} {}", command.label, command.keywords).to_lowercase();
    query.split_whitespace().all(|word| haystack.contains(word))
}

/// 表格表头吸顶：表头单元格随外层滚动视口粘在顶部。
fn editor_styles() -> RichEditorStyles {
    let mut styles = RichEditorStyles::default();
    let mut nodes = BTreeMap::new();
    let mut style = nsh_core::Style::default();
    let mut patch = nsh_core::StylePatch::default();
    let _ = patch.set(&mut style, "position", nsh_core::StyleValue::Str("sticky"));
    let _ = patch.set(&mut style, "top", nsh_core::StyleValue::Number(0.0));
    let _ = patch.set(&mut style, "zIndex", nsh_core::StyleValue::Number(2.0));
    nodes.insert("tableHeader".into(), patch.into());
    styles.nodes = Some(PartStyles(nodes));
    styles
}

fn preview_classes(font_size: f32, line_height: f32) -> RichEditorClasses {
    let mut classes = editor_classes(true, font_size, line_height);
    classes.content = Some("px-4 py-6".into());
    classes
}

fn source_editor_classes() -> EditorClasses {
    let mut classes = EditorClasses::default();
    classes.content = Some("px-10 py-10".into());
    classes
}

fn editor_classes(focus: bool, font_size: f32, line_height: f32) -> RichEditorClasses {
    let mut classes = RichEditorClasses::default();
    let dim = if focus { " opacity-60" } else { "" };
    classes.content = Some("px-10 py-10".into());
    classes.root = Some(format!("text-[{font_size}px] leading-[{line_height}]").into());
    classes.placeholder = Some("text-muted-foreground".into());
    classes.focused_node = Some("opacity-100!".into());
    let mut nodes = BTreeMap::new();
    // 段落间距按 4px 台阶收紧：行距 1.75 下 10px 能让段落分得开又不散。
    nodes.insert(
        "paragraph".into(),
        format!("text-[{font_size}px] leading-[{line_height}] my-[10px]{dim}"),
    );
    nodes.insert(
        "heading[level=1]".into(),
        format!("text-3xl font-bold leading-tight mt-[30px] mb-[12px]{dim}"),
    );
    nodes.insert(
        "heading[level=2]".into(),
        format!("text-2xl font-semibold leading-tight mt-[28px] mb-[10px]{dim}"),
    );
    nodes.insert(
        "heading[level=3]".into(),
        format!("text-xl font-semibold leading-snug mt-[22px] mb-[8px]{dim}"),
    );
    nodes.insert(
        "heading[level=4]".into(),
        format!("text-lg font-semibold leading-snug mt-[18px] mb-[6px]{dim}"),
    );
    nodes.insert(
        "heading[level=5]".into(),
        format!("text-base font-semibold leading-snug mt-[16px] mb-[4px]{dim}"),
    );
    nodes.insert(
        "heading[level=6]".into(),
        format!("text-sm font-semibold leading-snug mt-[16px] mb-[4px]{dim}"),
    );
    nodes.insert(
        "blockquote".into(),
        format!("border-l-2 border-border pl-4 text-muted-foreground my-[14px]{dim}"),
    );
    nodes.insert("bulletList".into(), "pl-6 my-[8px]".into());
    nodes.insert("orderedList".into(), "pl-6 my-[8px]".into());
    // 列表项内的段落已带上下边距，这里再加就会把清单拉得很稀。
    nodes.insert("listItem".into(), "my-0".into());
    // 代码块的外框、内边距和上下间距由 code_block.rs 的 NodeView 负责，
    // 这里只保留排版，避免两层容器叠加。
    nodes.insert("codeBlock".into(), format!("font-mono text-sm{dim}"));
    nodes.insert("horizontalRule".into(), format!("my-[24px]{dim}"));
    nodes.insert("image".into(), format!("my-[18px] rounded-md{dim}"));
    // 表格按内容宽度排，不撑满整栏；否则右侧会留出一大片空白。
    nodes.insert("table".into(), format!("my-[16px] text-sm border-collapse{dim}"));
    nodes.insert("tableRow".into(), "border-b border-border".into());
    nodes.insert("tableCell".into(), "border border-border px-3 py-[6px]".into());
    nodes.insert(
        "tableHeader".into(),
        "border border-border px-3 py-[6px] bg-muted font-semibold".into(),
    );
    classes.nodes = Some(nodes);

    let mut marks = BTreeMap::new();
    marks.insert("bold".into(), "font-bold".into());
    marks.insert("italic".into(), "italic".into());
    marks.insert("strike".into(), "line-through".into());
    marks.insert(
        "code".into(),
        "font-mono text-sm bg-muted px-1 rounded".into(),
    );
    marks.insert("link".into(), "text-primary underline".into());
    marks.insert("highlight".into(), "bg-accent".into());
    classes.marks = Some(marks);
    classes
}
