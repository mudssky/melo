use crate::core::config::settings::PlayerSettings;
use crate::domain::player::factory::{BackendChoice, resolve_backend_choice};

#[test]
fn resolve_backend_choice_selects_native_rodio_when_available() {
    let settings = PlayerSettings::default();
    let choice = resolve_backend_choice(&settings, || true).unwrap();
    assert_eq!(choice, BackendChoice::Rodio);
}

#[test]
fn resolve_backend_choice_rejects_removed_mpv_backends() {
    for legacy in ["mpv", "mpv_ipc", "mpv_lib"] {
        let settings = PlayerSettings {
            backend: legacy.to_string(),
            ..PlayerSettings::default()
        };
        let err = resolve_backend_choice(&settings, || true).unwrap_err();
        assert!(err.to_string().contains("mpv_backend_removed"));
    }
}
