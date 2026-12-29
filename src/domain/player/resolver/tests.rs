use crate::core::config::settings::PlayerSettings;
use crate::domain::player::factory::BackendChoice;
use crate::domain::player::resolver::{BackendAvailability, BackendResolver};

fn settings(backend: &str) -> PlayerSettings {
    PlayerSettings {
        backend: backend.to_string(),
        ..PlayerSettings::default()
    }
}

#[test]
fn auto_and_native_resolve_to_native_without_notice() {
    let resolver = BackendResolver;

    for mode in ["auto", "native", "rodio", ""] {
        let resolved = resolver
            .resolve_choice(&settings(mode), BackendAvailability { native: true })
            .unwrap();
        assert_eq!(resolved.choice, BackendChoice::Native);
        assert_eq!(resolved.notice, None);
    }
}

#[test]
fn removed_mpv_backends_return_clear_error() {
    let resolver = BackendResolver;

    for mode in ["mpv", "mpv_ipc", "mpv_lib"] {
        let err = resolver
            .resolve_choice(&settings(mode), BackendAvailability { native: true })
            .unwrap_err();
        assert!(err.to_string().contains("mpv_backend_removed"));
    }
}

#[test]
fn returns_error_when_no_backend_available() {
    let resolver = BackendResolver;
    let err = resolver
        .resolve_choice(&settings("auto"), BackendAvailability { native: false })
        .unwrap_err();
    assert!(err.to_string().contains("no_backend_available"));
}
