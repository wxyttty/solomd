use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

fn draft_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("solomd-drafts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn untitled_draft_is_written_and_restored() {
    let dir = draft_dir();
    // SAFETY: 本测试二进制只有这一个用例。
    unsafe { std::env::set_var("SOLOMD_DRAFTS_DIR", &dir) };
    {
        let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
        app.wait_for("未命名").unwrap();
        app.type_text("editor", "还没保存的段落").unwrap();
        // 2 秒周期的草稿检查点。
        let mut written = false;
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(150));
            if std::fs::read_dir(&dir).unwrap().flatten().any(|e| {
                e.path().extension().is_some_and(|x| x == "json")
                    && std::fs::read_to_string(e.path())
                        .unwrap_or_default()
                        .contains("还没保存的段落")
            }) {
                written = true;
                break;
            }
        }
        assert!(written, "草稿文件没有写出：{:?}", std::fs::read_dir(&dir).unwrap().map(|e| e.map(|e| e.path())).collect::<Vec<_>>());
    }
    // 模拟重启：新应用从草稿恢复出内容并带未保存标记。
    {
        let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
        app.wait_for("还没保存的段落").unwrap();
        app.wait_for("• 未命名").unwrap();
        app.wait_for("已从崩溃草稿恢复 1 个标签；保存或关闭后草稿清除")
            .unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}
