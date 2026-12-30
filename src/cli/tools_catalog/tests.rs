use std::collections::HashSet;

use crate::cli::tools_catalog::{DangerLevel, all_tools, find_tool, list_tools_catalog};

#[test]
fn catalog_has_no_duplicate_names() {
    let tools = all_tools();
    let mut seen = HashSet::new();
    for tool in &tools {
        assert!(
            seen.insert(tool.name.as_str()),
            "duplicate tool name: {}",
            tool.name
        );
    }
    assert!(
        tools.len() >= 10,
        "expected main-path coverage, got {}",
        tools.len()
    );
}

#[test]
fn catalog_envelope_marks_ok_and_version() {
    let catalog = list_tools_catalog();
    assert!(catalog.ok);
    assert_eq!(catalog.version, 1);
    assert!(!catalog.tools.is_empty());
}

#[test]
fn next_and_queue_play_start_server_audio() {
    let next = find_tool("next").expect("next");
    assert!(next.starts_server_audio);
    assert!(next.needs_daemon);

    let queue_play = find_tool("queue.play").expect("queue.play");
    assert!(queue_play.starts_server_audio);
    assert!(queue_play.needs_daemon);
}

#[test]
fn queue_select_and_skip_do_not_start_server_audio() {
    let select = find_tool("queue.select").expect("queue.select");
    assert!(!select.starts_server_audio);
    assert!(!select.mutates_queue);
    assert_eq!(select.openapi_path.as_deref(), Some("/api/queue/select"));

    let skip = find_tool("player.skip_next").expect("player.skip_next");
    assert!(!skip.starts_server_audio);
}

#[test]
fn db_query_is_local_maintenance() {
    let query = find_tool("db.query").expect("db.query");
    assert!(query.local_only);
    assert!(!query.needs_daemon);
    assert_eq!(query.danger_level, DangerLevel::Maintenance);
    assert!(query.openapi_path.is_none());
}

#[test]
fn required_main_path_names_exist() {
    for name in [
        "status",
        "play",
        "bootstrap",
        "track.content",
        "library.scan",
        "library.search",
        "library.sidecars.scan",
        "library.sidecars.pack",
        "library.overlays.list",
        "library.overlays.writeback",
        "playlist.load",
        "queue.show",
        "daemon.status",
        "tools",
    ] {
        assert!(find_tool(name).is_some(), "missing tool {name}");
    }
}

#[test]
fn bootstrap_and_track_content_are_read_only_no_audio() {
    let bootstrap = find_tool("bootstrap").expect("bootstrap");
    assert!(bootstrap.needs_daemon);
    assert!(!bootstrap.starts_server_audio);
    assert!(!bootstrap.mutates_queue);
    assert_eq!(bootstrap.openapi_path.as_deref(), Some("/api/bootstrap"));

    let content = find_tool("track.content").expect("track.content");
    assert!(content.needs_daemon);
    assert!(!content.starts_server_audio);
    assert_eq!(content.openapi_path.as_deref(), Some("/api/tracks/content"));
}

#[test]
fn tasks_show_and_wait_are_read_only_no_audio() {
    let show = find_tool("tasks.show").expect("tasks.show");
    assert!(show.needs_daemon);
    assert!(!show.starts_server_audio);
    assert_eq!(show.openapi_path.as_deref(), Some("/api/tasks/current"));

    let wait = find_tool("tasks.wait").expect("tasks.wait");
    assert!(wait.needs_daemon);
    assert!(!wait.starts_server_audio);
    assert!(wait.side_effects.iter().any(|s| s.contains("poll")));
}

#[test]
fn watch_is_long_running_read_only_stream() {
    let watch = find_tool("watch").expect("watch");
    assert!(watch.needs_daemon);
    assert!(!watch.starts_server_audio);
    assert!(
        watch
            .side_effects
            .iter()
            .any(|s| s == "long_running_stream")
    );
}
