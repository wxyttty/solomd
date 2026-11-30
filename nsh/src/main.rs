use nsh_platform_macos::{AppOptions, AppSource, Root, run_app};

fn main() -> std::process::ExitCode {
    solomd::set_initial_path(std::env::args().nth(1).map(std::path::PathBuf::from));
    let options = AppOptions {
        app_id: "app.solomd.editor".into(),
        title: "SoloMD".into(),
        size: (1100, 760),
        icon: Some(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icon.png")),
        ..AppOptions::default()
    };
    let root = Root::of::<solomd::App>();
    let root = match nsh_base::Theme::from_json(include_str!("../theme.json")) {
        Ok(theme) => root.tokens(theme.into_tokens()),
        Err(error) => {
            eprintln!("[theme] {error}");
            root
        }
    };
    run_app(AppSource::Rust(root), options)
}
