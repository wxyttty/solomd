//! file_versions.rs — 文件版本快照（上游 `webdav_sync.rs` 的版本历史子系统）。
//!
//! 不依赖 git、不依赖云端：每个文件一个槽目录
//! `<workspace>/.solomd-sync/versions/<leaf>_<sha16>/`，里面 `index.json`
//! 记录条目、`<id>.snap` 存原文。槽按相对路径的 sha256 前 16 位命名，所以
//! 同名文件在不同目录不会撞车，且目录名可读（保留叶名）。
//!
//! 跟着 workspace 走：网盘 / WebDAV 把 `.solomd-sync/versions` 一起同步，
//! 换设备也能看到历史。上游同款语义，只是把 Tauri command 换成普通 pub fn。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 版本槽根目录（相对 workspace）。
const SYNC_VERSIONS_REL: &str = ".solomd-sync/versions";
/// 单文件默认保留的版本数。
pub const DEFAULT_MAX_VERSIONS: usize = 50;
/// 冲突副本文件名里的标记（上游同款，用于识别和跳过已生成的副本）。
const CONFLICT_TAG: &str = " (冲突副本 ";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncVersionEntry {
    pub id: String,
    pub rel_path: String,
    pub sha256: String,
    pub size: u64,
    pub created_at: i64,
    pub label: String,
    pub device: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotDiffLine {
    /// `context` | `add` | `remove`
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotDiffHunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<SnapshotDiffLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotDiffResult {
    pub from_sha: Option<String>,
    pub to_sha: String,
    pub hunks: Vec<SnapshotDiffHunk>,
    /// 统一格式的 diff 文本（`@@ -1,n +1,m @@` + 每行前缀）。
    pub unified: String,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 版本时间戳 → 本地时区 `YYYY-MM-DD HH:MM`（UI 展示用）。
pub fn format_timestamp(ts: i64) -> String {
    use chrono::{Local, TimeZone as _};
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "-".to_string())
}

fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 设备名只用于版本条目展示，取一次缓存（GUI 进程通常没有 HOSTNAME 环境变量）。
fn device_hostname() -> String {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        for k in ["COMPUTERNAME", "HOSTNAME"] {
            if let Ok(v) = std::env::var(k) {
                let v = v.trim();
                if !v.is_empty() && v != "localhost" {
                    return v.to_string();
                }
            }
        }
        if let Ok(out) = std::process::Command::new("hostname").output() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
        "local".to_string()
    })
    .clone()
}

/// 相对路径 → 版本槽目录。叶名保留（可读），并接路径 sha256 前 16 位（防撞）。
fn version_slot_dir(workspace: &Path, rel_path: &str) -> PathBuf {
    let clean = rel_path.replace('\\', "/");
    let clean = clean.trim_matches('/');
    let path_hash = &sha256_hex(clean.as_bytes())[..16];
    let leaf = Path::new(clean)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    // 文件名里只留安全字符：版本目录会进网盘，避免不同文件系统上的怪字符。
    let safe_leaf: String = leaf
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    workspace
        .join(SYNC_VERSIONS_REL)
        .join(format!("{safe_leaf}_{path_hash}"))
}

/// 统一 workspace 相对路径表示。
///
/// 绝对路径必须在 workspace 内（macOS 的 `/private/var` 符号链接用
/// canonicalize 兜一次）；相对路径做规范化。**拒绝 `..`**——否则
/// `workspace.join(rel)` 能写到库外（上游没做这层，这里补上）。
pub fn normalize_workspace_rel(workspace: &Path, file_or_rel: &str) -> Option<String> {
    let join_components = |p: &Path| -> Option<String> {
        let mut parts = Vec::new();
        for c in p.components() {
            match c {
                std::path::Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
                std::path::Component::ParentDir => return None,
                _ => {}
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("/"))
        }
    };

    let p = Path::new(file_or_rel);
    if p.is_absolute() {
        if let Ok(stripped) = p.strip_prefix(workspace) {
            if let Some(s) = join_components(stripped) {
                return Some(s);
            }
        }
        if let (Some(parent), Some(name)) = (p.parent(), p.file_name()) {
            if let (Ok(canon_parent), Ok(canon_ws)) = (parent.canonicalize(), workspace.canonicalize())
            {
                if let Ok(stripped) = canon_parent.join(name).strip_prefix(&canon_ws) {
                    return join_components(stripped);
                }
            }
        }
        None
    } else {
        join_components(Path::new(&file_or_rel.replace('\\', "/")))
    }
}

fn read_index(slot_dir: &Path) -> Vec<SyncVersionEntry> {
    let index_path = slot_dir.join("index.json");
    std::fs::read_to_string(index_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_index(slot_dir: &Path, entries: &[SyncVersionEntry]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(entries).map_err(|e| e.to_string())?;
    std::fs::write(slot_dir.join("index.json"), json)
        .map_err(|e| format!("更新版本索引失败: {e}"))
}

/// 存一份快照。内容与最新一条 sha 相同则跳过（返回 None）。
///
/// 超过 `max_versions` 时删最旧的快照文件。
pub fn save_version_snapshot(
    workspace: &Path,
    rel_path: &str,
    content: &[u8],
    label: &str,
    max_versions: usize,
) -> Result<Option<SyncVersionEntry>, String> {
    if content.is_empty() {
        return Ok(None);
    }
    let clean_rel = rel_path.replace('\\', "/").trim_matches('/').to_string();
    if clean_rel.is_empty() {
        return Ok(None);
    }
    let sha = sha256_hex(content);
    let slot_dir = version_slot_dir(workspace, &clean_rel);
    std::fs::create_dir_all(&slot_dir).map_err(|e| format!("创建版本历史目录失败: {e}"))?;

    let mut entries = read_index(&slot_dir);
    // 内容没变就不记（否则每保存一次都多一条一模一样的）。
    if entries.first().map(|e| e.sha256.as_str()) == Some(sha.as_str()) {
        return Ok(None);
    }

    // 同一秒内连存两次时，把时间戳顶到前一条之后：id 带时间戳前缀，
    // 这样"新的在前"的排序才稳定（否则同秒内按 sha 随机排）。
    let now = entries
        .first()
        .map(|e| now_unix_secs().max(e.created_at + 1))
        .unwrap_or_else(now_unix_secs);
    let id = format!("{now}_{}", &sha[..8]);
    std::fs::write(slot_dir.join(format!("{id}.snap")), content)
        .map_err(|e| format!("写入版本快照失败: {e}"))?;

    let entry = SyncVersionEntry {
        id,
        rel_path: clean_rel,
        sha256: sha,
        size: content.len() as u64,
        created_at: now,
        label: if label.trim().is_empty() {
            "自动保存快照".to_string()
        } else {
            label.trim().to_string()
        },
        device: device_hostname(),
    };
    entries.insert(0, entry.clone());

    let keep = max_versions.max(1);
    while entries.len() > keep {
        if let Some(removed) = entries.pop() {
            let _ = std::fs::remove_file(slot_dir.join(format!("{}.snap", removed.id)));
        }
    }

    write_index(&slot_dir, &entries)?;
    Ok(Some(entry))
}

/// 列出某个文件的全部版本（新的在前）。
///
/// 自愈：目录里存在但 `index.json` 没记的 `.snap`（别的设备同步过来的）
/// 也一并列出，并从时间戳前缀恢复 created_at。
pub fn list_version_snapshots(
    workspace: &Path,
    rel_path: &str,
) -> Result<Vec<SyncVersionEntry>, String> {
    let slot_dir = version_slot_dir(workspace, rel_path);
    if !slot_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut entries = read_index(&slot_dir);
    entries.retain(|e| slot_dir.join(format!("{}.snap", e.id)).exists());

    let known: HashSet<String> = entries.iter().map(|e| e.id.clone()).collect();
    let clean_rel = rel_path.replace('\\', "/").trim_matches('/').to_string();
    if let Ok(rd) = std::fs::read_dir(&slot_dir) {
        for f in rd.flatten() {
            let path = f.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(stem) = name.strip_suffix(".snap") else {
                continue;
            };
            if known.contains(stem) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path) {
                let ts = stem
                    .split('_')
                    .next()
                    .and_then(|t| t.parse::<i64>().ok())
                    .unwrap_or_else(now_unix_secs);
                entries.push(SyncVersionEntry {
                    id: stem.to_string(),
                    rel_path: clean_rel.clone(),
                    sha256: sha256_hex(&bytes),
                    size: bytes.len() as u64,
                    created_at: ts,
                    label: "跨设备同步历史快照".to_string(),
                    device: "remote".to_string(),
                });
            }
        }
    }

    entries.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    Ok(entries)
}

/// 读某个版本的原始字节。`version_id` 过滤成安全字符（防目录穿越）。
pub fn read_version_snapshot(
    workspace: &Path,
    rel_path: &str,
    version_id: &str,
) -> Result<Vec<u8>, String> {
    let safe_id: String = version_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let snap = version_slot_dir(workspace, rel_path).join(format!("{safe_id}.snap"));
    if !snap.exists() {
        return Err(format!("未找到历史版本快照: {safe_id}"));
    }
    std::fs::read(&snap).map_err(|e| format!("读取历史版本快照失败: {e}"))
}

/// 行级 LCS diff。行数乘积超过 40 万时退化成「全删 + 全加」（大文件保护）。
pub fn compute_snapshot_diff(old_text: &str, new_text: &str, version_id: &str) -> SnapshotDiffResult {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    let n = old_lines.len();
    let m = new_lines.len();
    let mut diff_lines = Vec::new();

    if n.saturating_mul(m) <= 400_000 {
        let mut dp = vec![vec![0u32; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i][j] = if old_lines[i] == new_lines[j] {
                    dp[i + 1][j + 1] + 1
                } else {
                    dp[i + 1][j].max(dp[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if old_lines[i] == new_lines[j] {
                diff_lines.push(SnapshotDiffLine {
                    kind: "context".into(),
                    text: old_lines[i].to_string(),
                });
                i += 1;
                j += 1;
            } else if dp[i + 1][j] >= dp[i][j + 1] {
                diff_lines.push(SnapshotDiffLine {
                    kind: "remove".into(),
                    text: old_lines[i].to_string(),
                });
                i += 1;
            } else {
                diff_lines.push(SnapshotDiffLine {
                    kind: "add".into(),
                    text: new_lines[j].to_string(),
                });
                j += 1;
            }
        }
        while i < n {
            diff_lines.push(SnapshotDiffLine {
                kind: "remove".into(),
                text: old_lines[i].to_string(),
            });
            i += 1;
        }
        while j < m {
            diff_lines.push(SnapshotDiffLine {
                kind: "add".into(),
                text: new_lines[j].to_string(),
            });
            j += 1;
        }
    } else {
        for l in &old_lines {
            diff_lines.push(SnapshotDiffLine {
                kind: "remove".into(),
                text: (*l).to_string(),
            });
        }
        for l in &new_lines {
            diff_lines.push(SnapshotDiffLine {
                kind: "add".into(),
                text: (*l).to_string(),
            });
        }
    }

    let mut unified = format!("@@ -1,{n} +1,{m} @@\n");
    for l in &diff_lines {
        unified.push(match l.kind.as_str() {
            "add" => '+',
            "remove" => '-',
            _ => ' ',
        });
        unified.push_str(&l.text);
        unified.push('\n');
    }

    SnapshotDiffResult {
        from_sha: Some(version_id.to_string()),
        to_sha: "working-copy".into(),
        hunks: vec![SnapshotDiffHunk {
            old_start: 1,
            old_lines: n as u32,
            new_start: 1,
            new_lines: m as u32,
            lines: diff_lines,
        }],
        unified,
    }
}

/// 给磁盘上的文件存快照（读盘 → save_version_snapshot）。
pub fn save_file_snapshot(
    workspace: &Path,
    file_or_rel: &str,
    label: &str,
    max_versions: usize,
) -> Result<Option<SyncVersionEntry>, String> {
    let Some(rel) = normalize_workspace_rel(workspace, file_or_rel) else {
        return Ok(None);
    };
    let full = workspace.join(&rel);
    if !full.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(&full).map_err(|e| format!("读取文件失败: {e}"))?;
    save_version_snapshot(workspace, &rel, &bytes, label, max_versions)
}

pub fn list_file_versions(
    workspace: &Path,
    file_or_rel: &str,
) -> Result<Vec<SyncVersionEntry>, String> {
    let Some(rel) = normalize_workspace_rel(workspace, file_or_rel) else {
        return Ok(Vec::new());
    };
    list_version_snapshots(workspace, &rel)
}

/// 快照 vs 当前工作副本的 diff。
pub fn get_file_version_diff(
    workspace: &Path,
    file_or_rel: &str,
    version_id: &str,
) -> Result<SnapshotDiffResult, String> {
    let rel = normalize_workspace_rel(workspace, file_or_rel)
        .ok_or("文件不在当前工作区目录内")?;
    let snap = read_version_snapshot(workspace, &rel, version_id)?;
    let snap_text = String::from_utf8_lossy(&snap).into_owned();
    let current_path = workspace.join(&rel);
    let current_text = if current_path.exists() {
        std::fs::read_to_string(&current_path).unwrap_or_default()
    } else {
        String::new()
    };
    Ok(compute_snapshot_diff(&snap_text, &current_text, version_id))
}

/// 回滚到某个版本：先把当前内容存成「回滚前自动备份」，再写回快照。
/// 返回写回的内容。
pub fn restore_file_version(
    workspace: &Path,
    file_or_rel: &str,
    version_id: &str,
    max_versions: usize,
) -> Result<String, String> {
    let rel = normalize_workspace_rel(workspace, file_or_rel)
        .ok_or("文件不在当前工作区目录内")?;
    let snap = read_version_snapshot(workspace, &rel, version_id)?;
    let target = workspace.join(&rel);
    if target.exists()
        && let Ok(cur) = std::fs::read(&target)
    {
        let _ = save_version_snapshot(workspace, &rel, &cur, "版本回滚前自动备份", max_versions);
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    std::fs::write(&target, &snap).map_err(|e| format!("写入恢复文件失败: {e}"))?;
    Ok(String::from_utf8_lossy(&snap).into_owned())
}

/// 清理版本历史。`file_or_rel` 为 None 时清所有文件。返回删除的条目数。
pub fn prune_file_versions(
    workspace: &Path,
    file_or_rel: Option<&str>,
    keep: usize,
) -> Result<usize, String> {
    let versions_root = workspace.join(SYNC_VERSIONS_REL);
    if !versions_root.is_dir() {
        return Ok(0);
    }
    let keep = keep.max(1);
    let mut pruned = 0usize;

    let slots: Vec<PathBuf> = match file_or_rel {
        Some(f) => normalize_workspace_rel(workspace, f)
            .map(|rel| vec![version_slot_dir(workspace, &rel)])
            .unwrap_or_default(),
        None => std::fs::read_dir(&versions_root)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default(),
    };

    for slot in slots {
        let idx = slot.join("index.json");
        if !idx.is_file() {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&idx) else {
            continue;
        };
        let Ok(mut entries) = serde_json::from_str::<Vec<SyncVersionEntry>>(&raw) else {
            continue;
        };
        let mut changed = false;
        while entries.len() > keep {
            if let Some(old) = entries.pop() {
                let _ = std::fs::remove_file(slot.join(format!("{}.snap", old.id)));
                pruned += 1;
                changed = true;
            }
        }
        if changed {
            let _ = write_index(&slot, &entries);
        }
    }
    Ok(pruned)
}

/// 冲突副本：多设备并发改同一个文件时，把对方的内容另存一份
/// `<stem> (冲突副本 <origin> <ts>_<sha6>).<ext>`，不静默覆盖。
pub fn write_conflict_copy(
    workspace: &Path,
    local_rel: &str,
    conflicting_bytes: &[u8],
    origin_tag: &str,
) -> Option<String> {
    if conflicting_bytes.is_empty() || local_rel.contains(CONFLICT_TAG) {
        return None;
    }
    let rel_p = Path::new(local_rel);
    let stem = rel_p.file_stem().and_then(|s| s.to_str()).unwrap_or("note");
    let ext = rel_p.extension().and_then(|e| e.to_str()).unwrap_or("md");
    let sha6 = &sha256_hex(conflicting_bytes)[..6];
    let ts = now_unix_secs();
    let filename = if ext.is_empty() {
        format!("{stem}{CONFLICT_TAG}{origin_tag} {ts}_{sha6})")
    } else {
        format!("{stem}{CONFLICT_TAG}{origin_tag} {ts}_{sha6}).{ext}")
    };
    let conflict_rel = match rel_p.parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            let dir = p
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            format!("{dir}/{filename}")
        }
        _ => filename,
    };
    let target = workspace.join(&conflict_rel);
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&target, conflicting_bytes)
        .ok()
        .map(|_| conflict_rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn save_list_read_round_trip_and_dedupe() {
        let tmp = ws();
        let root = tmp.path();
        let e = save_version_snapshot(root, "notes/a.md", b"v1", "手动", 10)
            .unwrap()
            .expect("第一条应写入");
        assert_eq!(e.rel_path, "notes/a.md");
        assert_eq!(e.size, 2);

        // 同样内容不重复记
        assert!(save_version_snapshot(root, "notes/a.md", b"v1", "手动", 10)
            .unwrap()
            .is_none());

        save_version_snapshot(root, "notes/a.md", b"v2", "手动", 10).unwrap();
        let list = list_version_snapshots(root, "notes/a.md").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].sha256, sha256_hex(b"v2"), "新的在前");

        let bytes = read_version_snapshot(root, "notes/a.md", &e.id).unwrap();
        assert_eq!(bytes, b"v1");
    }

    #[test]
    fn pruning_keeps_newest_and_deletes_files() {
        let tmp = ws();
        let root = tmp.path();
        for i in 0..5 {
            save_version_snapshot(root, "a.md", format!("v{i}").as_bytes(), "x", 50).unwrap();
        }
        let pruned = prune_file_versions(root, Some("a.md"), 2).unwrap();
        assert_eq!(pruned, 3);
        let list = list_version_snapshots(root, "a.md").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(
            std::fs::read_dir(root.join(SYNC_VERSIONS_REL))
                .unwrap()
                .flatten()
                .flat_map(|d| std::fs::read_dir(d.path()).unwrap().flatten())
                .filter(|f| f.file_name().to_string_lossy().ends_with(".snap"))
                .count(),
            2,
            "snapl 文件应该和索引一起被删"
        );
    }

    #[test]
    fn save_respects_max_versions() {
        let tmp = ws();
        let root = tmp.path();
        for i in 0..4 {
            save_version_snapshot(root, "a.md", format!("v{i}").as_bytes(), "x", 2).unwrap();
        }
        assert_eq!(list_version_snapshots(root, "a.md").unwrap().len(), 2);
    }

    #[test]
    fn diff_marks_add_remove_context() {
        let d = compute_snapshot_diff("a\nb\nc\n", "a\nB\nc\n", "v1");
        let kinds: Vec<&str> = d.hunks[0].lines.iter().map(|l| l.kind.as_str()).collect();
        assert_eq!(kinds, vec!["context", "remove", "add", "context"]);
        assert!(d.unified.contains("-b"));
        assert!(d.unified.contains("+B"));
        assert!(d.unified.contains(" a"));
        assert_eq!(d.from_sha.as_deref(), Some("v1"));
    }

    #[test]
    fn restore_backs_up_current_then_writes_snapshot() {
        let tmp = ws();
        let root = tmp.path();
        std::fs::write(root.join("n.md"), "old").unwrap();
        let v = save_version_snapshot(root, "n.md", b"old", "x", 20).unwrap().unwrap();
        std::fs::write(root.join("n.md"), "new").unwrap();

        let text = restore_file_version(root, "n.md", &v.id, 20).unwrap();
        assert_eq!(text, "old");
        assert_eq!(std::fs::read_to_string(root.join("n.md")).unwrap(), "old");
        let list = list_version_snapshots(root, "n.md").unwrap();
        assert_eq!(list.len(), 2, "回滚前应自动备份 new");
        assert!(list[0].label.contains("回滚前"));
    }

    #[test]
    fn conflict_copy_does_not_touch_original() {
        let tmp = ws();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("d")).unwrap();
        std::fs::write(root.join("d/x.md"), "local").unwrap();
        let rel = write_conflict_copy(root, "d/x.md", b"remote", "devB").unwrap();
        assert!(rel.starts_with("d/x"), "同名目录内: {rel}");
        assert!(rel.contains("冲突副本"));
        assert!(rel.ends_with(".md"));
        assert_eq!(std::fs::read_to_string(root.join("d/x.md")).unwrap(), "local");
        assert_eq!(std::fs::read(root.join(&rel)).unwrap(), b"remote");
        // 已是冲突副本的不再套娃
        assert!(write_conflict_copy(root, &rel, b"remote2", "devC").is_none());
    }

    #[test]
    fn normalize_rejects_traversal_and_outside_paths() {
        let tmp = ws();
        let root = tmp.path();
        assert_eq!(
            normalize_workspace_rel(root, "a/b.md").as_deref(),
            Some("a/b.md")
        );
        assert_eq!(normalize_workspace_rel(root, "../evil.md"), None);
        assert_eq!(normalize_workspace_rel(root, "a/../../evil.md"), None);
        assert_eq!(normalize_workspace_rel(root, "/etc/passwd"), None);
        let inside = root.join("ok.md");
        assert_eq!(
            normalize_workspace_rel(root, &inside.to_string_lossy()).as_deref(),
            Some("ok.md")
        );
    }

    #[test]
    fn version_id_is_sanitized() {
        let tmp = ws();
        let root = tmp.path();
        let v = save_version_snapshot(root, "a.md", b"x", "l", 5).unwrap().unwrap();
        // 带穿越的 id 过滤后找不到
        assert!(read_version_snapshot(root, "a.md", "../../etc/passwd").is_err());
        assert!(read_version_snapshot(root, "a.md", &v.id).is_ok());
    }

    #[test]
    fn foreign_snapshots_are_discovered() {
        let tmp = ws();
        let root = tmp.path();
        let v = save_version_snapshot(root, "a.md", b"x", "l", 5).unwrap().unwrap();
        let slot = version_slot_dir(root, "a.md");
        // 模拟从别的设备同步过来、没进 index 的快照
        std::fs::write(slot.join("1700000000_deadbeef.snap"), b"foreign").unwrap();
        let list = list_version_snapshots(root, "a.md").unwrap();
        assert_eq!(list.len(), 2);
        let foreign = list.iter().find(|e| e.id == "1700000000_deadbeef").unwrap();
        assert_eq!(foreign.created_at, 1_700_000_000);
        assert_eq!(foreign.size, 7);
        // 原来的还在
        assert!(list.iter().any(|e| e.id == v.id));
    }
}