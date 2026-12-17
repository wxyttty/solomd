use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn find_bar_opens_and_counts_matches() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "hello world, hello again").unwrap();
    app.press("查找").unwrap();
    app.type_text("查找", "hello").unwrap();
    app.wait_for("1 / 2").unwrap();
    app.press("下一个").unwrap();
    app.wait_for("2 / 2").unwrap();
}

#[test]
fn replace_all_rewrites_every_match() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "cat and cat").unwrap();
    app.press("查找").unwrap();
    app.type_text("查找", "cat").unwrap();
    app.wait_for("1 / 2").unwrap();
    app.type_text("替换为", "dog").unwrap();
    app.press("全部替换").unwrap();
    app.wait_for("dog and dog").unwrap();
    app.wait_for("无匹配").unwrap();
}

#[test]
fn replace_one_rewrites_only_the_current_match() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "cat cat").unwrap();
    app.press("查找").unwrap();
    app.type_text("查找", "cat").unwrap();
    app.wait_for("1 / 2").unwrap();
    app.type_text("替换为", "dog").unwrap();
    app.press("替换").unwrap();
    app.wait_for("dog cat").unwrap();
    app.wait_for("1 / 1").unwrap();
    app.type_text("editor", "!").unwrap();
}

#[test]
fn regex_search_counts_pattern_matches() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "a1 b22 c333").unwrap();
    app.press("查找").unwrap();
    app.press("正则").unwrap();
    app.type_text("查找", "\\d+").unwrap();
    app.wait_for("1 / 3").unwrap();
}

#[test]
fn invalid_regex_reports_in_the_bar() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "abc").unwrap();
    app.press("查找").unwrap();
    app.press("正则").unwrap();
    app.type_text("查找", "(").unwrap();
    app.wait_for("正则无效").unwrap();
}

#[test]
fn whole_word_skips_partial_matches() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<solomd::App>())).unwrap();
    app.wait_for("未命名").unwrap();
    app.type_text("editor", "cat category cat").unwrap();
    app.press("查找").unwrap();
    app.type_text("查找", "cat").unwrap();
    app.wait_for("1 / 3").unwrap();
    app.press("整词").unwrap();
    app.wait_for("1 / 2").unwrap();
}
