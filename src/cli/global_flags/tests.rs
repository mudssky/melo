use std::ffi::OsString;

use crate::cli::dispatch::{Dispatch, dispatch_args};
use crate::cli::global_flags::prepare_args;
use crate::core::config::settings::LoggingLevel;

#[test]
fn prepare_args_keeps_default_launch_when_only_verbose_is_present() {
    let prepared = prepare_args(&[OsString::from("melo"), OsString::from("--verbose")]).unwrap();

    assert!(prepared.logging.verbose);
    assert_eq!(prepared.dispatch_args, vec![OsString::from("melo")]);
    assert_eq!(
        dispatch_args(&prepared.dispatch_args),
        Dispatch::DefaultLaunch
    );
}

#[test]
fn prepare_args_preserves_direct_open_target_after_logging_flags() {
    let prepared = prepare_args(&[
        OsString::from("melo"),
        OsString::from("--verbose"),
        OsString::from("D:/Music"),
    ])
    .unwrap();

    assert_eq!(
        dispatch_args(&prepared.dispatch_args),
        Dispatch::DirectOpen("D:/Music".to_string())
    );
}

#[test]
fn prepare_args_extracts_explicit_levels_and_prefix_toggle() {
    let prepared = prepare_args(&[
        OsString::from("melo"),
        OsString::from("--log-level"),
        OsString::from("debug"),
        OsString::from("--daemon-log-level"),
        OsString::from("trace"),
        OsString::from("--no-log-prefix"),
        OsString::from("status"),
    ])
    .unwrap();

    assert_eq!(prepared.logging.log_level, Some(LoggingLevel::Debug));
    assert_eq!(prepared.logging.daemon_log_level, Some(LoggingLevel::Trace));
    assert!(prepared.logging.no_log_prefix);
    assert_eq!(
        prepared.clap_args,
        vec![OsString::from("melo"), OsString::from("status")]
    );
}

#[test]
fn prepare_args_preserves_subcommand_verbose_flags_after_dispatch_target() {
    let prepared = prepare_args(&[
        OsString::from("melo"),
        OsString::from("daemon"),
        OsString::from("status"),
        OsString::from("--verbose"),
    ])
    .unwrap();

    assert!(!prepared.logging.verbose);
    assert_eq!(
        prepared.clap_args,
        vec![
            OsString::from("melo"),
            OsString::from("daemon"),
            OsString::from("status"),
            OsString::from("--verbose"),
        ]
    );
    assert_eq!(prepared.dispatch_args, prepared.clap_args);
}

#[test]
fn prepare_args_extracts_global_format_json() {
    let prepared = prepare_args(&[
        OsString::from("melo"),
        OsString::from("--format"),
        OsString::from("json"),
        OsString::from("status"),
    ])
    .unwrap();

    assert_eq!(
        prepared.output_format,
        crate::cli::output::OutputFormat::Json
    );
    assert_eq!(
        prepared.clap_args,
        vec![OsString::from("melo"), OsString::from("status")]
    );
}

#[test]
fn prepare_args_accepts_json_shorthand_and_equals_form() {
    let shorthand = prepare_args(&[
        OsString::from("melo"),
        OsString::from("--json"),
        OsString::from("queue"),
    ])
    .unwrap();
    assert_eq!(
        shorthand.output_format,
        crate::cli::output::OutputFormat::Json
    );

    let equals = prepare_args(&[
        OsString::from("melo"),
        OsString::from("--format=pretty"),
        OsString::from("status"),
    ])
    .unwrap();
    assert_eq!(
        equals.output_format,
        crate::cli::output::OutputFormat::Pretty
    );
}

#[test]
fn prepare_args_extracts_format_after_subcommand() {
    let prepared = prepare_args(&[
        OsString::from("melo"),
        OsString::from("status"),
        OsString::from("--format"),
        OsString::from("json"),
    ])
    .unwrap();

    assert_eq!(
        prepared.output_format,
        crate::cli::output::OutputFormat::Json
    );
    assert_eq!(
        prepared.clap_args,
        vec![OsString::from("melo"), OsString::from("status")]
    );
}

#[test]
fn prepare_args_with_tty_defaults_to_human_on_tty_and_pretty_on_pipe() {
    let raw = [OsString::from("melo"), OsString::from("status")];
    let on_tty = crate::cli::global_flags::prepare_args_with_tty(&raw, true).unwrap();
    assert_eq!(
        on_tty.output_format,
        crate::cli::output::OutputFormat::Human
    );

    let on_pipe = crate::cli::global_flags::prepare_args_with_tty(&raw, false).unwrap();
    assert_eq!(
        on_pipe.output_format,
        crate::cli::output::OutputFormat::Pretty
    );

    let explicit_json = crate::cli::global_flags::prepare_args_with_tty(
        &[
            OsString::from("melo"),
            OsString::from("status"),
            OsString::from("--format"),
            OsString::from("json"),
        ],
        true,
    )
    .unwrap();
    assert_eq!(
        explicit_json.output_format,
        crate::cli::output::OutputFormat::Json
    );
}
