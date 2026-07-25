//! TUI 多视图状态机与侧边栏契约测试。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use melo::tui::app::{ActiveView, App, FocusArea};
use melo::tui::event::{Action, ActionId};
use melo::tui::view::{SongRow, ViewKind};

#[test]
fn view_kind_all_covers_phase1_eight_views_in_sidebar_order() {
    let titles: Vec<_> = ViewKind::all().iter().map(|view| view.title()).collect();
    assert_eq!(
        titles,
        vec![
            "Songs",
            "Playlists",
            "Artists",
            "Albums",
            "Queue",
            "Search",
            "Settings",
            "Help"
        ]
    );
    assert_eq!(melo::tui::ui::sidebar::sections(), titles);
}

#[test]
fn digit_keys_select_views_without_keymap_core_rewrite() {
    let mut app = App::new_for_test();
    assert_eq!(app.active_view, ActiveView::Playlists);

    let action = app.handle_key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
    assert_eq!(action, Some(Action::SelectView(1)));
    assert_eq!(app.active_view, ActiveView::Songs);
    assert_eq!(app.focus, FocusArea::ViewPrimary);

    let action = app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    assert_eq!(action, Some(Action::SelectView(2)));
    assert_eq!(app.active_view, ActiveView::Playlists);
    assert_eq!(app.focus, FocusArea::PlaylistList);

    let action = app.handle_key(KeyEvent::new(KeyCode::Char('6'), KeyModifiers::NONE));
    assert_eq!(action, Some(Action::SelectView(6)));
    assert_eq!(app.active_view, ActiveView::Search);
    assert_eq!(app.focus, FocusArea::SearchInput);
}

#[test]
fn slash_opens_search_and_focuses_input() {
    let mut app = App::new_for_test();
    let action = app.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    assert_eq!(action, Some(Action::OpenSearch));
    assert_eq!(app.active_view, ActiveView::Search);
    assert_eq!(app.focus, FocusArea::SearchInput);
}

#[test]
fn search_input_captures_characters_and_submit() {
    let mut app = App::new_for_test();
    app.select_view(ActiveView::Search);
    assert_eq!(app.focus, FocusArea::SearchInput);

    assert_eq!(
        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)),
        None
    );
    assert_eq!(
        app.handle_key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE)),
        None
    );
    assert_eq!(app.search_state.query, "ai");

    let action = app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(action, Some(Action::SubmitSearch));
}

#[test]
fn tab_cycles_focus_inside_artists_view() {
    let mut app = App::new_for_test();
    app.select_view(ActiveView::Artists);
    assert_eq!(app.focus, FocusArea::ViewPrimary);

    app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(app.focus, FocusArea::ViewSecondary);

    app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(app.focus, FocusArea::ViewPrimary);
}

#[test]
fn songs_state_paginates_and_tracks_selection() {
    let mut app = App::new_for_test();
    app.select_view(ActiveView::Songs);
    app.songs_state.apply_page(
        vec![
            SongRow {
                id: 1,
                title: "One".into(),
            },
            SongRow {
                id: 2,
                title: "Two".into(),
            },
            SongRow {
                id: 3,
                title: "Three".into(),
            },
        ],
        100,
        0,
        false,
    );
    assert!(app.songs_state.loaded);
    assert_eq!(app.songs_state.selected, 0);

    app.navigate_current_list(2);
    assert_eq!(app.songs_state.selected, 2);
    assert_eq!(
        app.selected_queueable_song(),
        Some((3, "Three".to_string()))
    );

    // 接近末尾时应请求下一页。
    app.songs_state.selected = 2;
    assert!(app.songs_state.should_load_more());
}

#[test]
fn artists_and_albums_link_song_selection() {
    let mut app = App::new_for_test();
    app.select_view(ActiveView::Artists);
    app.artists_state.apply_items(vec![
        melo::api::library::LibraryArtistItem {
            id: 1,
            name: "Aimer".into(),
        },
        melo::api::library::LibraryArtistItem {
            id: 2,
            name: "YOASOBI".into(),
        },
    ]);
    assert!(app.artists_state.move_selection(1));
    assert_eq!(
        app.artists_state
            .selected_artist()
            .map(|item| item.name.as_str()),
        Some("YOASOBI")
    );

    app.artists_state.apply_songs(vec![SongRow {
        id: 9,
        title: "Idol".into(),
    }]);
    app.focus = FocusArea::ViewSecondary;
    assert_eq!(app.selected_queueable_song(), Some((9, "Idol".to_string())));

    app.select_view(ActiveView::Albums);
    app.albums_state
        .apply_items(vec![melo::api::library::LibraryAlbumItem {
            id: 3,
            title: "Unseen World".into(),
            year: Some(2021),
        }]);
    app.albums_state.apply_songs(vec![SongRow {
        id: 11,
        title: "Kaibutsu".into(),
    }]);
    app.focus = FocusArea::ViewSecondary;
    assert_eq!(
        app.selected_queueable_song(),
        Some((11, "Kaibutsu".to_string()))
    );
}

#[test]
fn queue_view_tracks_selection_from_snapshot() {
    let mut app = App::new_for_test();
    app.select_view(ActiveView::Queue);
    app.apply_snapshot(melo::core::model::player::PlayerSnapshot {
        queue_preview: vec!["A".into(), "B".into(), "C".into()],
        queue_index: Some(1),
        queue_len: 3,
        ..melo::core::model::player::PlayerSnapshot::default()
    });
    app.queue_state.move_selection(1, app.queue_titles.len());
    assert_eq!(app.queue_state.selected, 1);
    app.queue_state.move_selection(1, app.queue_titles.len());
    assert_eq!(app.queue_state.selected, 2);
}

#[test]
fn settings_state_holds_readonly_lines() {
    let mut app = App::new_for_test();
    app.select_view(ActiveView::Settings);
    app.settings_state.apply_lines(vec![
        "daemon.host = 127.0.0.1".into(),
        "player.backend = mpv".into(),
    ]);
    assert!(app.settings_state.loaded);
    app.navigate_current_list(1);
    assert_eq!(app.settings_state.selected, 1);
}

#[test]
fn home_snapshot_refresh_does_not_reset_active_view() {
    let mut app = App::new_for_test();
    app.select_view(ActiveView::Songs);
    app.apply_tui_snapshot(melo::core::model::tui::TuiSnapshot {
        player: melo::core::model::player::PlayerSnapshot::default(),
        active_task: None,
        playlist_browser: melo::core::model::tui::PlaylistBrowserSnapshot::default(),
        current_track: melo::core::model::tui::CurrentTrackSnapshot::default(),
    });
    assert_eq!(app.active_view, ActiveView::Songs);
}

#[test]
fn select_view_action_id_switches_view() {
    let mut app = App::new_for_test();
    let intent = app.handle_action(ActionId::SelectView(5));
    assert_eq!(intent, None);
    assert_eq!(app.active_view, ActiveView::Queue);
    assert_eq!(app.focus, FocusArea::ViewPrimary);
}

#[test]
fn view_digit_mapping_avoids_existing_letter_bindings() {
    // 数字键 1-8 专用于切视图；字母绑定（r/s/q/h/j/k/g）保持不变。
    for digit in 1u8..=8 {
        assert!(ViewKind::from_digit(digit).is_some());
    }
    assert!(ViewKind::from_digit(0).is_none());
    assert!(ViewKind::from_digit(9).is_none());
}
