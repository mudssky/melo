use std::path::PathBuf;

use crate::daemon::registry::{
    DaemonRegistration, clear_registration_from_if_pid, load_registration_from,
    runtime_paths_from_env, store_registration_to,
};

#[test]
fn runtime_paths_share_state_and_log_directory() {
    let root = PathBuf::from("C:/Temp/melo-tests");
    let paths = runtime_paths_from_env(Some(root.clone()), None, None).unwrap();
    assert_eq!(paths.state_file, root.join("daemon.json"));
    assert_eq!(paths.log_file, root.join("daemon.log"));
}

#[test]
fn runtime_paths_default_under_localappdata() {
    let paths = runtime_paths_from_env(
        None,
        Some(PathBuf::from("C:/Users/test/AppData/Local")),
        None,
    )
    .unwrap();
    assert_eq!(
        paths.state_file,
        PathBuf::from("C:/Users/test/AppData/Local")
            .join("melo")
            .join("daemon.json")
    );
    assert_eq!(
        paths.log_file,
        PathBuf::from("C:/Users/test/AppData/Local")
            .join("melo")
            .join("daemon.log")
    );
}

#[test]
fn registration_round_trips_identity_and_log_metadata() {
    let registration = DaemonRegistration {
        instance_id: "test-instance".to_string(),
        base_url: "http://127.0.0.1:38123".to_string(),
        pid: 4242,
        started_at: "2026-04-11T13:00:00Z".to_string(),
        version: "0.1.0".to_string(),
        backend: "mpv".to_string(),
        host: "127.0.0.1".to_string(),
        port: 38123,
        log_path: "C:/Users/test/AppData/Local/melo/daemon.log".to_string(),
        data_dir: Some("C:/Users/test/AppData/Local/melo".to_string()),
        api_token: Some("local-auth-cred".to_string()),
    };

    let json = serde_json::to_string(&registration).unwrap();
    let decoded: DaemonRegistration = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.instance_id, "test-instance");
    assert_eq!(
        decoded.log_path,
        "C:/Users/test/AppData/Local/melo/daemon.log"
    );
    assert_eq!(decoded.api_token.as_deref(), Some("local-auth-cred"));
}

#[tokio::test]
async fn store_registration_uses_0600_and_pid_guarded_clear_protects_new_instance() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("daemon.json");
    let reg = DaemonRegistration {
        instance_id: "inst-1".to_string(),
        base_url: "http://127.0.0.1:38070".to_string(),
        pid: 12345,
        started_at: "2026-12-31T00:00:00Z".to_string(),
        version: "2.4.0".to_string(),
        backend: "native".to_string(),
        host: "127.0.0.1".to_string(),
        port: 38070,
        log_path: temp
            .path()
            .join("daemon.log")
            .to_string_lossy()
            .into_owned(),
        data_dir: Some(temp.path().to_string_lossy().into_owned()),
        api_token: Some("local-auth-cred".to_string()),
    };

    store_registration_to(&path, &reg).await.unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // 不同 PID 退出时不得删除新实例的注册文件
    clear_registration_from_if_pid(&path, 99999).await.unwrap();
    assert!(load_registration_from(&path).await.unwrap().is_some());

    // 自身 PID 退出时正常清理
    clear_registration_from_if_pid(&path, 12345).await.unwrap();
    assert!(load_registration_from(&path).await.unwrap().is_none());
}
