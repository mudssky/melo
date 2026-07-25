use std::path::PathBuf;

use super::*;
use crate::domain::plugin::hooks::{HookKind, OrganizeMatchInput};
use crate::domain::plugin::host::compile_bytes_for_test;
/// 构造会陷入死循环的 organize_match 插件（用于 fuel 隔离测试）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `&'static str`：WAT 源
fn infinite_loop_wat() -> &'static str {
    r#"
    (module
      (memory (export "memory") 1)
      (func (export "melo_alloc") (param $n i32) (result i32)
        (i32.const 64)
      )
      (func (export "melo_dealloc") (param $p i32) (param $n i32))
      (func (export "organize_match") (param $in_ptr i32) (param $in_len i32) (result i64)
        (loop $spin (br $spin))
        (i64.const 0)
      )
    )
    "#
}

/// 构造正常返回固定路径的插件。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `&'static str`：WAT 源
fn ok_organize_wat() -> &'static str {
    r#"
    (module
      (memory (export "memory") 1)
      (global $bump (mut i32) (i32.const 64))
      (data (i32.const 0) "{\"target_path\":\"from-plugin/demo.mp3\"}")
      (func (export "melo_alloc") (param $n i32) (result i32)
        (local $p i32)
        (local.set $p (global.get $bump))
        (global.set $bump (i32.add (global.get $bump) (local.get $n)))
        (local.get $p)
      )
      (func (export "melo_dealloc") (param $p i32) (param $n i32))
      (func (export "organize_match") (param $in_ptr i32) (param $in_len i32) (result i64)
        (i64.or
          (i64.shl (i64.extend_i32_u (i32.const 0)) (i64.const 32))
          (i64.extend_i32_u (i32.const 38))
        )
      )
    )
    "#
}

#[test]
fn parse_manifest_requires_name_and_entry() {
    let err = PluginManifest::parse("hooks = []").unwrap_err();
    assert!(matches!(err, PluginError::Manifest(_)));
}

#[test]
fn reject_network_permission() {
    let text = r#"
name = "evil"
entry = "x.wasm"
[permissions]
network = true
"#;
    let manifest = PluginManifest::parse(text).unwrap();
    let err = manifest.validate_permissions().unwrap_err();
    assert!(matches!(err, PluginError::Permission(_)));
}

#[test]
fn load_example_timestamp_plugin_and_call_organize_match() {
    let plugin_dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("plugins/melo-plugin-timestamp-template");
    assert!(
        plugin_dir.join("plugin.toml").is_file(),
        "example plugin.toml missing"
    );

    let registry = PluginRegistry::load_from_dirs(
        &[plugin_dir],
        ResourceBudget {
            fuel: 1_000_000,
            max_memory_bytes: 2 * 1024 * 1024,
        },
    );
    assert_eq!(registry.len(), 1);
    assert!(
        registry
            .plugins_with_hook(HookKind::OrganizeMatch)
            .contains(&"melo-plugin-timestamp-template")
    );

    let input = OrganizeMatchInput {
        song_id: 1,
        source_path: "/music/a.mp3".into(),
        title: "Blue Bird".into(),
        artist: Some("Ikimono Gakari".into()),
        static_playlists: vec![],
    };
    let (name, output) = registry
        .call_organize_match(&input)
        .expect("organize_match should succeed");
    assert_eq!(name, "melo-plugin-timestamp-template");
    assert_eq!(output.target_path, "timestamp-template/organized.mp3");
}

#[test]
fn fuel_exhaustion_is_isolated_and_does_not_panic_host() {
    let engine = host::build_engine().expect("engine");
    let evil = compile_bytes_for_test(
        &engine,
        "evil-loop",
        infinite_loop_wat().as_bytes(),
        true,
        vec![HookKind::OrganizeMatch],
        ResourceBudget {
            fuel: 5_000,
            max_memory_bytes: 1024 * 1024,
        },
    )
    .expect("compile evil");

    let good = compile_bytes_for_test(
        &engine,
        "good",
        ok_organize_wat().as_bytes(),
        true,
        vec![HookKind::OrganizeMatch],
        ResourceBudget::default(),
    )
    .expect("compile good");

    // 先 evil 后 good：evil trap 后仍可命中 good。
    let registry = PluginRegistry::empty().with_plugin(evil).with_plugin(good);

    let input = OrganizeMatchInput {
        song_id: 7,
        source_path: "/x.mp3".into(),
        title: "t".into(),
        artist: None,
        static_playlists: vec![],
    };
    let (name, output) = registry
        .call_organize_match(&input)
        .expect("good plugin should still run after evil trap");
    assert_eq!(name, "good");
    assert_eq!(output.target_path, "from-plugin/demo.mp3");
}

#[test]
fn missing_wasi_imports_mean_default_no_network() {
    // 声明需要 wasi 的模块在无 import 链接时实例化失败 → 视为隔离失败，不拖垮进程。
    let wasi_wat = r#"
    (module
      (import "wasi_snapshot_preview1" "fd_write"
        (func $fd_write (param i32 i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (func (export "melo_alloc") (param i32) (result i32) (i32.const 0))
      (func (export "melo_dealloc") (param i32 i32))
      (func (export "organize_match") (param i32 i32) (result i64)
        (call $fd_write (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0))
        drop
        (i64.const 0)
      )
    )
    "#;
    let engine = host::build_engine().expect("engine");
    let plugin = compile_bytes_for_test(
        &engine,
        "needs-wasi",
        wasi_wat.as_bytes(),
        true,
        vec![HookKind::OrganizeMatch],
        ResourceBudget::default(),
    )
    .expect("module compiles even with imports");

    let err = plugin
        .call_json_hook(
            HookKind::OrganizeMatch,
            r#"{"song_id":1,"source_path":"a","title":"t"}"#,
        )
        .expect_err("instantiate must fail without WASI linkage");
    assert!(
        matches!(err, PluginError::Trap(_)),
        "expected trap/instantiate error, got {err:?}"
    );
}
