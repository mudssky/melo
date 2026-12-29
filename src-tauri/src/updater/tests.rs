use super::{DEFAULT_UPDATER_ENDPOINT, resolve_updater_endpoint};

#[test]
fn resolve_updater_endpoint_supports_optional_mirror_prefix() {
    assert_eq!(resolve_updater_endpoint(None), DEFAULT_UPDATER_ENDPOINT);
    assert_eq!(
        resolve_updater_endpoint(Some("  ")),
        DEFAULT_UPDATER_ENDPOINT
    );
    assert_eq!(
        resolve_updater_endpoint(Some("https://gh-proxy.org/")),
        format!("https://gh-proxy.org/{DEFAULT_UPDATER_ENDPOINT}")
    );
}
