use crate::cli::output::{
    ErrorCode, OutputFormat, classify_error, current_format, daemon_unavailable_error,
    parse_format, set_format,
};
use crate::core::error::MeloError;

#[test]
fn parse_format_accepts_aliases() {
    assert_eq!(parse_format("json").unwrap(), OutputFormat::Json);
    assert_eq!(parse_format("compact-json").unwrap(), OutputFormat::Json);
    assert_eq!(parse_format("pretty").unwrap(), OutputFormat::Pretty);
    assert_eq!(parse_format("pretty-json").unwrap(), OutputFormat::Pretty);
    assert_eq!(parse_format("human").unwrap(), OutputFormat::Human);
    assert_eq!(parse_format("text").unwrap(), OutputFormat::Human);
}

#[test]
fn parse_format_rejects_unknown() {
    let err = parse_format("xml").unwrap_err().to_string();
    assert!(err.contains("unsupported_output_format:xml"));
    let (envelope, exit) = classify_error(&MeloError::Message(err));
    assert_eq!(envelope.code, "usage");
    assert_eq!(exit, 2);
}

#[test]
fn classify_daemon_unavailable_uses_exit_3() {
    let err = daemon_unavailable_error("daemon is unavailable", "run `melo daemon start`");
    let (envelope, exit) = classify_error(&err);
    assert_eq!(exit, 3);
    assert_eq!(envelope.code, ErrorCode::DaemonUnavailable.as_str());
    assert!(!envelope.ok);
    assert_eq!(envelope.api_code, 0);
    assert!(envelope.message.contains("daemon"));
    assert!(envelope.hint.contains("melo daemon start"));
}

#[test]
fn classify_legacy_daemon_unavailable_token() {
    let (envelope, exit) = classify_error(&MeloError::Message("daemon_unavailable".into()));
    assert_eq!(exit, 3);
    assert_eq!(envelope.code, "daemon_unavailable");
}

#[test]
fn classify_api_error_keeps_numeric_code() {
    let (envelope, exit) = classify_error(&MeloError::Message(
        "api_error:1404:playlist_not_found".into(),
    ));
    assert_eq!(exit, 1);
    assert_eq!(envelope.code, "api_error");
    assert_eq!(envelope.api_code, 1404);
    assert_eq!(envelope.message, "playlist_not_found");
}

#[test]
fn classify_transport_uses_exit_4() {
    let (envelope, exit) = classify_error(&MeloError::Message(
        "error sending request for url (http://127.0.0.1:1/): connection refused".into(),
    ));
    assert_eq!(exit, 4);
    assert_eq!(envelope.code, "transport");
}

#[test]
fn set_format_updates_thread_local() {
    set_format(OutputFormat::Json);
    assert_eq!(current_format(), OutputFormat::Json);
    set_format(OutputFormat::Pretty);
    assert_eq!(current_format(), OutputFormat::Pretty);
}
