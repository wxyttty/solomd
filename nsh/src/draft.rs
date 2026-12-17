//! 崩溃恢复草稿：未保存内容定期写到本机草稿目录，下次启动恢复。
//!
//! 草稿是明文 JSON（不加密、不是归档），最多 50 份、单份 8 MiB；保存成功或
//! 文档变干净后自己的草稿被删掉。命名文档平时已有 800ms 自动保存，草稿兜住
//! 自动保存来不及或失败的窗口与未命名文档。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const MAX_DRAFT_BYTES: usize = 8 * 1024 * 1024;
const MAX_DRAFTS: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Draft {
    /// 磁盘路径；未命名文档为 None。
    pub path: Option<String>,
    pub text: String,
    pub saved_at: u64,
}

/// 草稿目录；`SOLOMD_DRAFTS_DIR` 只给测试改位置。
pub fn dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SOLOMD_DRAFTS_DIR") {
        return PathBuf::from(dir);
    }
    crate::settings::Settings::path()
        .parent()
        .map(|dir| dir.join("drafts"))
        .unwrap_or_else(|| PathBuf::from("drafts"))
}

fn enabled() -> bool {
    std::env::var("SOLOMD_DRAFTS_DIR").is_ok() || !crate::running_tests()
}

/// 路径键：FNV-1a；未命名为 `untitled`。
fn key(path: Option<&Path>) -> String {
    let Some(path) = path else {
        return "untitled".into();
    };
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn file(path: Option<&Path>) -> PathBuf {
    dir().join(format!("{}.json", key(path)))
}

/// 记下当前未保存内容；干净的文档清掉自己的草稿。返回写入的草稿文件。
pub fn checkpoint(doc: &crate::document::Document) -> Option<PathBuf> {
    if !enabled() {
        return None;
    }
    if !doc.dirty {
        clear(doc.path.as_deref());
        return None;
    }
    let text = doc.current_markdown().ok()?;
    if text.len() > MAX_DRAFT_BYTES {
        return None;
    }
    let draft = Draft {
        path: doc.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
        text,
        saved_at: now(),
    };
    let path = file(doc.path.as_deref());
    let _ = fs::create_dir_all(dir());
    let tmp = path.with_extension("json.tmp");
    let raw = serde_json::to_vec(&draft).ok()?;
    fs::write(&tmp, raw).ok()?;
    fs::rename(&tmp, &path).ok()?;
    prune();
    Some(path)
}

/// 文件已保存、文档已干净：删掉它的草稿。
pub fn clear(path: Option<&Path>) {
    if !enabled() {
        return;
    }
    let _ = fs::remove_file(file(path));
}

/// 启动时读取草稿，新的在前。
pub fn load() -> Vec<Draft> {
    if !enabled() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(dir()) else {
        return Vec::new();
    };
    let mut drafts: Vec<Draft> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| fs::read(entry.path()).ok())
        .filter(|raw| raw.len() <= MAX_DRAFT_BYTES * 2)
        .filter_map(|raw| serde_json::from_slice(&raw).ok())
        .collect();
    drafts.sort_by(|a, b| b.saved_at.cmp(&a.saved_at));
    drafts.truncate(MAX_DRAFTS);
    drafts
}

/// 超过上限时删除最旧的草稿。
fn prune() {
    let Ok(entries) = fs::read_dir(dir()) else {
        return;
    };
    let mut files: Vec<(u64, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| {
            let secs = fs::metadata(entry.path())
                .ok()?
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs();
            Some((secs, entry.path()))
        })
        .collect();
    if files.len() <= MAX_DRAFTS {
        return;
    }
    files.sort_by_key(|(secs, _)| *secs);
    for (_, path) in files.iter().take(files.len() - MAX_DRAFTS) {
        let _ = fs::remove_file(path);
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}
