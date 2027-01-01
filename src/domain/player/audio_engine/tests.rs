use crate::core::config::settings::Settings;
use crate::domain::player::audio_engine::AudioEngineBackend;
use crate::domain::player::backend::PlaybackBackend;

#[test]
fn audio_engine_backend_exposes_runtime_settings_and_name() {
    let mut settings = Settings::default();
    settings.player.exclusive_mode = true;
    settings.player.output_device = Some("DAC-USB".to_string());

    let backend = AudioEngineBackend::new(&settings);
    assert_eq!(backend.backend_name(), "native");
    let status = backend.status();
    assert!(status.exclusive_mode);
    assert_eq!(status.configured_device.as_deref(), Some("DAC-USB"));

    backend.set_exclusive_mode(false);
    backend.set_output_device(None);
    let updated = backend.status();
    assert!(!updated.exclusive_mode);
    assert_eq!(updated.configured_device, None);
}
