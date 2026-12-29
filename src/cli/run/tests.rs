#[test]
fn render_scan_cli_lines_formats_start_and_handoff() {
    let lines = super::render_scan_cli_lines("D:/Music/Aimer");

    assert_eq!(
        lines,
        vec![
            "Scanning D:/Music/Aimer...".to_string(),
            "Launching TUI, background scan continues...".to_string(),
        ]
    );
}

#[test]
fn launch_cwd_text_preserves_runtime_directory() {
    let text = super::launch_cwd_text(std::path::Path::new("D:/Music/Aimer"));
    assert_eq!(text, "D:/Music/Aimer");
}
