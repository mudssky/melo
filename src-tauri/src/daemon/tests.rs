use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use super::{
    DEFAULT_DAEMON_PORT, parse_loopback_port, request_daemon_shutdown, should_run_local_sidecar,
};
use crate::config::ConnectionMode;

#[test]
fn sidecar_only_runs_in_local_mode() {
    assert!(should_run_local_sidecar(ConnectionMode::Local));
    assert!(!should_run_local_sidecar(ConnectionMode::Remote));
}

#[test]
fn parse_loopback_port_extracts_valid_ports() {
    assert_eq!(
        parse_loopback_port("http://127.0.0.1:38123"),
        Some(DEFAULT_DAEMON_PORT)
    );
    assert_eq!(parse_loopback_port("http://127.0.0.1:41234/"), Some(41234));
    assert_eq!(parse_loopback_port("not-a-url"), None);
}

#[test]
fn request_daemon_shutdown_posts_http_without_external_curl() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral loopback");
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut buf = [0u8; 256];
        let n = stream.read(&mut buf).expect("read");
        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
        stream
            .write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .expect("write");
        req
    });

    let res = request_daemon_shutdown(&format!("http://127.0.0.1:{port}"));
    assert!(res.is_ok(), "shutdown failed: {res:?}");
    let captured = handle.join().expect("server thread");
    assert!(
        captured.starts_with("POST /api/system/shutdown HTTP/1.1\r\n"),
        "unexpected request line: {captured}"
    );
}
