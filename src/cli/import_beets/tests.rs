use crate::cli::import_beets::{display_path, resolve_beets_script};
use std::path::Path;

#[test]
fn resolve_beets_script_finds_repo_script() {
    let path = resolve_beets_script().expect("repo script must exist during tests");
    assert!(path.ends_with("scripts/beets_to_melo.py"));
    assert!(path.is_file());
}

#[test]
fn display_path_keeps_os_display() {
    let text = display_path(Path::new("scripts/beets_to_melo.py"));
    assert!(text.contains("beets_to_melo.py"));
}
