//! 应用设置：最近文件、阅读区宽度、AI 连接信息。
//!
//! 设置存 `~/Library/Application Support/solomd/settings.json`，与文档目录无关；
//! 单文件编辑器不要求笔记库。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const MAX_RECENT: usize = 12;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiSettings {
    /// 展示名。
    pub provider: String,
    pub base_url: String,
    pub model: String,
    /// 只存在本机设置文件里，权限 0600；不使用系统钥匙串。
    #[serde(default)]
    pub api_key: String,
    pub temperature: f32,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider: "DeepSeek".into(),
            base_url: "https://api.deepseek.com/v1".into(),
            model: "deepseek-chat".into(),
            api_key: String::new(),
            temperature: 0.3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default)]
    pub session: Vec<String>,
    #[serde(default)]
    pub session_active: usize,
    #[serde(default = "default_width")]
    pub reading_width: f32,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    #[serde(default)]
    pub show_sidebar: bool,
    #[serde(default)]
    pub focus_mode: bool,
    #[serde(default)]
    pub typewriter: bool,
    #[serde(default = "default_appearance")]
    pub appearance: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    /// 主题默认值版本：v2 起默认钴蓝，旧配置里保存的旧默认暖纸一次性迁移。
    #[serde(default)]
    pub theme_version: u8,
    #[serde(default)]
    pub theme_json: Option<String>,
    /// PDF 排版模板的 key：reading / print / manuscript。
    #[serde(default = "default_pdf_template")]
    pub pdf_template: String,
    #[serde(default)]
    pub ai: AiSettings,
}

fn default_width() -> f32 {
    760.0
}

fn default_font_size() -> f32 {
    16.0
}

fn default_line_height() -> f32 {
    1.75
}

fn default_theme() -> String {
    "cobalt".into()
}

fn default_appearance() -> String {
    "system".into()
}

fn default_pdf_template() -> String {
    "reading".into()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            session: Vec::new(),
            session_active: 0,
            reading_width: default_width(),
            font_size: default_font_size(),
            line_height: default_line_height(),
            show_sidebar: false,
            focus_mode: false,
            typewriter: false,
            appearance: default_appearance(),
            theme: default_theme(),
            theme_version: 2,
            theme_json: None,
            pdf_template: default_pdf_template(),
            ai: AiSettings::default(),
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("solomd")
            .join("settings.json")
    }

    pub fn load() -> Self {
        let Ok(raw) = std::fs::read_to_string(Self::path()) else {
            return Self::default();
        };
        let mut settings: Self = serde_json::from_str(&raw).unwrap_or_default();
        if settings.theme_version < 2 && settings.theme == "warm" {
            settings.theme = default_theme();
        }
        settings.theme_version = 2;
        settings.recent.retain(|p| Path::new(p).is_file());
        settings.recent.truncate(MAX_RECENT);
        settings
    }

    pub fn save(&self) {
        let path = Self::path();
        let Some(dir) = path.parent() else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let Ok(raw) = serde_json::to_string_pretty(self) else {
            return;
        };
        let tmp = dir.join("settings.json.tmp");
        if std::fs::write(&tmp, raw).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
            }
            let _ = std::fs::rename(tmp, path);
        }
    }

    pub fn touch_recent(&mut self, path: &Path) {
        let value = path.to_string_lossy().to_string();
        self.recent.retain(|p| p != &value);
        self.recent.insert(0, value);
        self.recent.truncate(MAX_RECENT);
    }
}
