use std::ffi::OsString;

use crate::cli::dispatch::{Dispatch, dispatch_args};

#[test]
fn dispatch_without_args_uses_default_launch() {
    assert_eq!(
        dispatch_args(&[OsString::from("melo")]),
        Dispatch::DefaultLaunch
    );
}

#[test]
fn dispatch_with_audio_path_prefers_direct_open() {
    let dispatch = dispatch_args(&[OsString::from("melo"), OsString::from("song.flac")]);
    assert_eq!(dispatch, Dispatch::DirectOpen("song.flac".into()));
}

#[test]
fn dispatch_with_known_subcommand_stays_in_clap_mode() {
    let dispatch = dispatch_args(&[OsString::from("melo"), OsString::from("play")]);
    assert_eq!(dispatch, Dispatch::Clap);
}

#[test]
fn dispatch_tools_stays_in_clap_mode() {
    let dispatch = dispatch_args(&[OsString::from("melo"), OsString::from("tools")]);
    assert_eq!(dispatch, Dispatch::Clap);
}

#[test]
fn dispatch_bootstrap_and_track_stay_in_clap_mode() {
    assert_eq!(
        dispatch_args(&[OsString::from("melo"), OsString::from("bootstrap")]),
        Dispatch::Clap
    );
    assert_eq!(
        dispatch_args(&[OsString::from("melo"), OsString::from("track")]),
        Dispatch::Clap
    );
}

#[test]
fn dispatch_watch_stays_in_clap_mode() {
    assert_eq!(
        dispatch_args(&[OsString::from("melo"), OsString::from("watch")]),
        Dispatch::Clap
    );
}

#[test]
fn dispatch_mcp_stays_in_clap_mode() {
    assert_eq!(
        dispatch_args(&[OsString::from("melo"), OsString::from("mcp")]),
        Dispatch::Clap
    );
}
