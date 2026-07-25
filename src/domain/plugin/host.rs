use std::path::Path;

use wasmtime::{
    Config, Engine, Instance, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
};

use super::error::{PluginError, PluginResult};
use super::hooks::HookKind;
use super::manifest::PluginManifest;
use super::registry::ResourceBudget;

/// 单次调用的 Store 宿主状态（承载资源限额）。
struct HostState {
    /// wasmtime 资源限制器。
    limits: StoreLimits,
}

impl HostState {
    /// 构造带内存上限的宿主状态。
    ///
    /// # 参数
    /// - `max_memory_bytes`：线性内存上限（字节）
    ///
    /// # 返回值
    /// - `Self`：宿主状态
    fn new(max_memory_bytes: usize) -> Self {
        let limits = StoreLimitsBuilder::new()
            .memory_size(max_memory_bytes)
            .memories(1)
            .tables(1)
            .instances(1)
            .build();
        Self { limits }
    }
}

/// 已编译的插件模块（Engine + Module 可共享；每次调用新建 Store）。
#[derive(Clone)]
pub struct CompiledPlugin {
    /// 插件清单。
    pub manifest: PluginManifest,
    /// 插件根目录（清单所在目录）。
    pub root_dir: std::path::PathBuf,
    /// 编译后的模块。
    module: Module,
    /// 该插件可用的 hook。
    hooks: Vec<HookKind>,
    /// 资源预算。
    budget: ResourceBudget,
}

impl CompiledPlugin {
    /// 从清单目录加载并编译插件。
    ///
    /// # 参数
    /// - `engine`：共享 Wasm 引擎
    /// - `manifest_path`：`plugin.toml` 路径
    /// - `budget`：资源预算
    ///
    /// # 返回值
    /// - `PluginResult<Self>`：编译结果
    pub fn load(
        engine: &Engine,
        manifest_path: impl AsRef<Path>,
        budget: ResourceBudget,
    ) -> PluginResult<Self> {
        let manifest_path = manifest_path.as_ref();
        let root_dir = manifest_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let manifest = PluginManifest::load_from_path(manifest_path)?;
        manifest.validate_permissions()?;

        let entry_path = manifest.entry_path(&root_dir);
        let wasm_bytes = load_entry_bytes(&entry_path)?;
        let module = Module::new(engine, &wasm_bytes)
            .map_err(|err| PluginError::Compile(err.to_string()))?;

        // 以模块实际导出为准，再与清单声明取交集（清单仅作文档/过滤）。
        let declared = manifest.declared_hooks();
        let mut hooks = Vec::new();
        for hook in declared {
            if module.get_export(hook.export_name()).is_some() {
                hooks.push(hook);
            }
        }
        // 清单未声明但模块导出了 organize_match 时，仍允许（便于最小示例）。
        if hooks.is_empty() {
            for hook in [
                HookKind::OrganizeMatch,
                HookKind::Metadata,
                HookKind::SmartQuery,
                HookKind::Import,
            ] {
                if module.get_export(hook.export_name()).is_some() {
                    hooks.push(hook);
                }
            }
        }

        if hooks.is_empty() {
            return Err(PluginError::MissingHook(
                "plugin exports no supported hooks".into(),
            ));
        }

        Ok(Self {
            manifest,
            root_dir,
            module,
            hooks,
            budget,
        })
    }

    /// 判断插件是否提供指定 hook。
    ///
    /// # 参数
    /// - `hook`：hook 种类
    ///
    /// # 返回值
    /// - `bool`：是否提供
    pub fn has_hook(&self, hook: HookKind) -> bool {
        self.hooks.contains(&hook)
    }

    /// 调用 JSON 入参/出参风格的 hook。
    ///
    /// ABI：
    /// - `melo_alloc(size: i32) -> i32`
    /// - `melo_dealloc(ptr: i32, size: i32)`（可选）
    /// - `<hook>(in_ptr: i32, in_len: i32) -> i64`，高 32 位为 out_ptr，低 32 位为 out_len
    /// - 导出 `memory`
    ///
    /// # 参数
    /// - `hook`：目标 hook
    /// - `input_json`：输入 JSON 文本
    ///
    /// # 返回值
    /// - `PluginResult<String>`：输出 JSON 文本
    pub fn call_json_hook(&self, hook: HookKind, input_json: &str) -> PluginResult<String> {
        if !self.has_hook(hook) {
            return Err(PluginError::MissingHook(hook.export_name().into()));
        }

        let mut store = Store::new(
            self.module.engine(),
            HostState::new(self.budget.max_memory_bytes),
        );
        store.limiter(|state| &mut state.limits);
        store
            .set_fuel(self.budget.fuel)
            .map_err(|err| PluginError::Trap(format!("set_fuel failed: {err}")))?;

        // 不链接任何 WASI / 网络 import：默认禁网、禁宿主能力。
        let instance = Instance::new(&mut store, &self.module, &[])
            .map_err(|err| PluginError::Trap(format!("instantiate failed: {err}")))?;

        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| PluginError::Abi("missing exported memory".into()))?;

        let alloc = instance
            .get_typed_func::<i32, i32>(&mut store, "melo_alloc")
            .map_err(|err| PluginError::Abi(format!("missing melo_alloc: {err}")))?;

        let input_bytes = input_json.as_bytes();
        let input_len = i32::try_from(input_bytes.len())
            .map_err(|_| PluginError::Abi("input too large".into()))?;
        let input_ptr = alloc
            .call(&mut store, input_len)
            .map_err(|err| PluginError::Trap(format!("melo_alloc trap: {err}")))?;
        if input_ptr == 0 {
            return Err(PluginError::Trap("melo_alloc returned null".into()));
        }

        memory
            .write(&mut store, input_ptr as usize, input_bytes)
            .map_err(|err| PluginError::Abi(format!("write input failed: {err}")))?;

        let hook_fn: TypedFunc<(i32, i32), i64> = instance
            .get_typed_func(&mut store, hook.export_name())
            .map_err(|err| PluginError::MissingHook(format!("{}: {err}", hook.export_name())))?;

        let packed = hook_fn
            .call(&mut store, (input_ptr, input_len))
            .map_err(|err| PluginError::Trap(format!("{} trap: {err}", hook.export_name())))?;

        let out_ptr = ((packed as u64) >> 32) as u32 as usize;
        let out_len = (packed as u64 & 0xffff_ffff) as usize;
        if out_len == 0 {
            return Err(PluginError::Abi("hook returned empty output".into()));
        }

        let mut out_buf = vec![0u8; out_len];
        memory
            .read(&store, out_ptr, &mut out_buf)
            .map_err(|err| PluginError::Abi(format!("read output failed: {err}")))?;

        // 可选回收；失败忽略（bump allocator 常见 no-op）。
        if let Ok(dealloc) = instance.get_typed_func::<(i32, i32), ()>(&mut store, "melo_dealloc") {
            let _ = dealloc.call(&mut store, (input_ptr, input_len));
            if let Ok(out_ptr_i32) = i32::try_from(out_ptr)
                && let Ok(out_len_i32) = i32::try_from(out_len)
            {
                let _ = dealloc.call(&mut store, (out_ptr_i32, out_len_i32));
            }
        }

        String::from_utf8(out_buf).map_err(|err| PluginError::Abi(format!("output utf-8: {err}")))
    }
}

/// 构造启用 fuel 与安全默认项的 Wasm 引擎。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `PluginResult<Engine>`：引擎
pub fn build_engine() -> PluginResult<Engine> {
    let mut config = Config::new();
    // 指令配额：防止死循环拖垮宿主。
    config.consume_fuel(true);
    // 不启用多 memory；经典 module ABI 即可。
    config.wasm_multi_memory(false);
    Engine::new(&config).map_err(|err| PluginError::Compile(err.to_string()))
}

/// 读取入口文件字节；`.wat` 会先文本编译为 wasm。
///
/// # 参数
/// - `entry_path`：入口路径
///
/// # 返回值
/// - `PluginResult<Vec<u8>>`：wasm 字节
fn load_entry_bytes(entry_path: &Path) -> PluginResult<Vec<u8>> {
    let bytes = std::fs::read(entry_path).map_err(|err| {
        PluginError::Io(format!(
            "failed to read entry {}: {err}",
            entry_path.display()
        ))
    })?;

    let is_wat = entry_path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wat"));

    if is_wat {
        wat::parse_bytes(&bytes)
            .map(|cow| cow.into_owned())
            .map_err(|err| PluginError::Compile(format!("wat parse failed: {err}")))
    } else {
        Ok(bytes)
    }
}

/// 从原始 wasm/wat 字节编译临时插件（测试辅助）。
///
/// # 参数
/// - `engine`：引擎
/// - `name`：插件名
/// - `wasm_or_wat`：字节
/// - `is_wat`：是否为 WAT 文本
/// - `hooks`：声明 hook
/// - `budget`：资源预算
///
/// # 返回值
/// - `PluginResult<CompiledPlugin>`：编译结果
pub fn compile_bytes_for_test(
    engine: &Engine,
    name: &str,
    wasm_or_wat: &[u8],
    is_wat: bool,
    hooks: Vec<HookKind>,
    budget: ResourceBudget,
) -> PluginResult<CompiledPlugin> {
    let wasm_bytes = if is_wat {
        wat::parse_bytes(wasm_or_wat)
            .map(|cow| cow.into_owned())
            .map_err(|err| PluginError::Compile(format!("wat parse failed: {err}")))?
    } else {
        wasm_or_wat.to_vec()
    };

    let module =
        Module::new(engine, &wasm_bytes).map_err(|err| PluginError::Compile(err.to_string()))?;

    let mut resolved = Vec::new();
    for hook in &hooks {
        if module.get_export(hook.export_name()).is_some() {
            resolved.push(*hook);
        }
    }
    if resolved.is_empty() {
        return Err(PluginError::MissingHook(
            "test plugin exports no supported hooks".into(),
        ));
    }

    Ok(CompiledPlugin {
        manifest: PluginManifest {
            name: name.to_string(),
            version: "0.0.0-test".into(),
            description: String::new(),
            entry: "inline".into(),
            hooks: hooks.iter().map(|h| h.export_name().to_string()).collect(),
            permissions: Default::default(),
        },
        root_dir: Path::new(".").to_path_buf(),
        module,
        hooks: resolved,
        budget,
    })
}
