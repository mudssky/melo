use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::{info, warn};
use wasmtime::Engine;

use super::error::{PluginError, PluginResult};
use super::hooks::{HookKind, OrganizeMatchInput, OrganizeMatchOutput};
use super::host::{CompiledPlugin, build_engine};
use crate::core::config::settings::{PluginSettings, Settings};

/// 插件执行资源预算。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceBudget {
    /// 每次 hook 调用可用的 fuel（近似指令配额）。
    pub fuel: u64,
    /// 线性内存上限（字节）。
    pub max_memory_bytes: usize,
}

impl Default for ResourceBudget {
    /// 默认预算：100 万 fuel + 16MiB 内存。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：默认预算
    fn default() -> Self {
        Self {
            fuel: 1_000_000,
            max_memory_bytes: 16 * 1024 * 1024,
        }
    }
}

impl ResourceBudget {
    /// 从配置构造预算。
    ///
    /// # 参数
    /// - `settings`：插件配置
    ///
    /// # 返回值
    /// - `Self`：预算
    pub fn from_settings(settings: &PluginSettings) -> Self {
        Self {
            fuel: settings.fuel,
            max_memory_bytes: settings.max_memory_bytes,
        }
    }
}

/// 单目录/单插件加载报告。
#[derive(Debug, Clone, Default)]
pub struct PluginLoadReport {
    /// 成功加载的插件名。
    pub loaded: Vec<String>,
    /// 失败条目：`(路径或名称, 错误信息)`。
    pub failed: Vec<(String, String)>,
}

/// 插件注册表：daemon 启动时加载，运行时按 hook 调度。
#[derive(Clone)]
pub struct PluginRegistry {
    /// 共享引擎。
    engine: Arc<Engine>,
    /// 已加载插件。
    plugins: Arc<Vec<CompiledPlugin>>,
    /// 资源预算。
    budget: ResourceBudget,
    /// 最近一次加载报告。
    report: Arc<PluginLoadReport>,
}

impl Default for PluginRegistry {
    /// 空注册表。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：空注册表
    fn default() -> Self {
        Self::empty()
    }
}

impl PluginRegistry {
    /// 构造空注册表（插件功能关闭时使用）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：空注册表
    pub fn empty() -> Self {
        // 引擎构造失败时退化为“无引擎”不可用；empty 场景不会调用 hook。
        let engine = build_engine().unwrap_or_else(|_| {
            // 理论上 Config 默认值不会失败；保底再尝试一次默认 Engine。
            Engine::default()
        });
        Self {
            engine: Arc::new(engine),
            plugins: Arc::new(Vec::new()),
            budget: ResourceBudget::default(),
            report: Arc::new(PluginLoadReport::default()),
        }
    }

    /// 按全局配置加载插件目录。
    ///
    /// 单个插件失败只记入报告，不阻断其他插件与 daemon 启动。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：注册表
    pub fn load_from_settings(settings: &Settings) -> Self {
        if !settings.plugins.enabled {
            info!("plugin system disabled by config");
            return Self::empty();
        }

        let budget = ResourceBudget::from_settings(&settings.plugins);
        let engine = match build_engine() {
            Ok(engine) => Arc::new(engine),
            Err(err) => {
                warn!(error = %err, "failed to create wasm engine; plugins disabled");
                return Self::empty();
            }
        };

        let mut plugins = Vec::new();
        let mut report = PluginLoadReport::default();

        for dir in &settings.plugins.dirs {
            let dir_path = PathBuf::from(dir);
            if !dir_path.exists() {
                report.failed.push((
                    dir.clone(),
                    format!("plugin dir not found: {}", dir_path.display()),
                ));
                continue;
            }
            Self::load_directory_into(&engine, &dir_path, budget, &mut plugins, &mut report);
        }

        for name in &report.loaded {
            info!(plugin = %name, "loaded wasm plugin");
        }
        for (path, err) in &report.failed {
            warn!(path = %path, error = %err, "skipped wasm plugin");
        }

        Self {
            engine,
            plugins: Arc::new(plugins),
            budget,
            report: Arc::new(report),
        }
    }

    /// 从显式目录列表加载（测试/自定义路径）。
    ///
    /// # 参数
    /// - `dirs`：插件目录列表（每个子目录含 `plugin.toml`，或目录本身即插件根）
    /// - `budget`：资源预算
    ///
    /// # 返回值
    /// - `Self`：注册表
    pub fn load_from_dirs(dirs: &[impl AsRef<Path>], budget: ResourceBudget) -> Self {
        let engine = match build_engine() {
            Ok(engine) => Arc::new(engine),
            Err(_) => return Self::empty(),
        };
        let mut plugins = Vec::new();
        let mut report = PluginLoadReport::default();
        for dir in dirs {
            Self::load_directory_into(&engine, dir.as_ref(), budget, &mut plugins, &mut report);
        }
        Self {
            engine,
            plugins: Arc::new(plugins),
            budget,
            report: Arc::new(report),
        }
    }

    /// 扫描目录：支持 `dir/plugin.toml` 或 `dir/*/plugin.toml`。
    ///
    /// # 参数
    /// - `engine`：共享引擎
    /// - `dir`：目录
    /// - `budget`：预算
    /// - `plugins`：输出插件列表
    /// - `report`：加载报告
    ///
    /// # 返回值
    /// - 无
    fn load_directory_into(
        engine: &Engine,
        dir: &Path,
        budget: ResourceBudget,
        plugins: &mut Vec<CompiledPlugin>,
        report: &mut PluginLoadReport,
    ) {
        let direct = dir.join("plugin.toml");
        if direct.is_file() {
            Self::try_load_one(engine, &direct, budget, plugins, report);
            return;
        }

        let read_dir = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(err) => {
                report
                    .failed
                    .push((dir.display().to_string(), err.to_string()));
                return;
            }
        };

        for entry in read_dir.filter_map(Result::ok) {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let manifest = path.join("plugin.toml");
            if manifest.is_file() {
                Self::try_load_one(engine, &manifest, budget, plugins, report);
            }
        }
    }

    /// 尝试加载单个插件；失败写入报告。
    ///
    /// # 参数
    /// - `engine`：引擎
    /// - `manifest_path`：清单路径
    /// - `budget`：预算
    /// - `plugins`：输出
    /// - `report`：报告
    ///
    /// # 返回值
    /// - 无
    fn try_load_one(
        engine: &Engine,
        manifest_path: &Path,
        budget: ResourceBudget,
        plugins: &mut Vec<CompiledPlugin>,
        report: &mut PluginLoadReport,
    ) {
        match CompiledPlugin::load(engine, manifest_path, budget) {
            Ok(plugin) => {
                report.loaded.push(plugin.manifest.name.clone());
                plugins.push(plugin);
            }
            Err(err) => {
                report
                    .failed
                    .push((manifest_path.display().to_string(), err.to_string()));
            }
        }
    }

    /// 返回已加载插件数量。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `usize`：数量
    pub fn len(&self) -> usize {
        self.plugins.len()
    }

    /// 是否未加载任何插件。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：是否为空
    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }

    /// 返回加载报告。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&PluginLoadReport`：报告
    pub fn report(&self) -> &PluginLoadReport {
        &self.report
    }

    /// 返回资源预算。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `ResourceBudget`：预算
    pub fn budget(&self) -> ResourceBudget {
        self.budget
    }

    /// 列出提供指定 hook 的插件名。
    ///
    /// # 参数
    /// - `hook`：hook 种类
    ///
    /// # 返回值
    /// - `Vec<&str>`：插件名
    pub fn plugins_with_hook(&self, hook: HookKind) -> Vec<&str> {
        self.plugins
            .iter()
            .filter(|p| p.has_hook(hook))
            .map(|p| p.manifest.name.as_str())
            .collect()
    }

    /// 调用 `organize_match`：按加载顺序取第一个成功返回非空 `target_path` 的插件。
    ///
    /// 插件 trap/错误会被吞掉并尝试下一个，保证不拖垮宿主。
    ///
    /// # 参数
    /// - `input`：organize 输入
    ///
    /// # 返回值
    /// - `Option<(String, OrganizeMatchOutput)>`：`(插件名, 输出)`
    pub fn call_organize_match(
        &self,
        input: &OrganizeMatchInput,
    ) -> Option<(String, OrganizeMatchOutput)> {
        let input_json = match serde_json::to_string(input) {
            Ok(json) => json,
            Err(err) => {
                warn!(error = %err, "serialize organize_match input failed");
                return None;
            }
        };

        for plugin in self.plugins.iter() {
            if !plugin.has_hook(HookKind::OrganizeMatch) {
                continue;
            }
            match plugin.call_json_hook(HookKind::OrganizeMatch, &input_json) {
                Ok(raw) => match serde_json::from_str::<OrganizeMatchOutput>(&raw) {
                    Ok(output) if !output.target_path.trim().is_empty() => {
                        return Some((plugin.manifest.name.clone(), output));
                    }
                    Ok(_) => {
                        warn!(
                            plugin = %plugin.manifest.name,
                            "organize_match returned empty target_path"
                        );
                    }
                    Err(err) => {
                        warn!(
                            plugin = %plugin.manifest.name,
                            error = %err,
                            "organize_match returned invalid json"
                        );
                    }
                },
                Err(err) => {
                    // 崩溃隔离：记录后继续，不传播 panic/trap。
                    warn!(
                        plugin = %plugin.manifest.name,
                        error = %err,
                        "organize_match failed; isolated"
                    );
                }
            }
        }
        None
    }

    /// 直接调用命名插件的 JSON hook（测试与诊断）。
    ///
    /// # 参数
    /// - `plugin_name`：插件名
    /// - `hook`：hook
    /// - `input_json`：输入
    ///
    /// # 返回值
    /// - `PluginResult<String>`：输出 JSON
    pub fn call_raw(
        &self,
        plugin_name: &str,
        hook: HookKind,
        input_json: &str,
    ) -> PluginResult<String> {
        let plugin = self
            .plugins
            .iter()
            .find(|p| p.manifest.name == plugin_name)
            .ok_or_else(|| PluginError::MissingHook(format!("plugin not loaded: {plugin_name}")))?;
        plugin.call_json_hook(hook, input_json)
    }

    /// 向注册表追加一个已编译插件（测试辅助）。
    ///
    /// # 参数
    /// - `plugin`：编译后的插件
    ///
    /// # 返回值
    /// - `Self`：新注册表
    pub fn with_plugin(self, plugin: CompiledPlugin) -> Self {
        let mut plugins = Arc::try_unwrap(self.plugins).unwrap_or_else(|arc| (*arc).clone());
        let mut report = Arc::try_unwrap(self.report).unwrap_or_else(|arc| (*arc).clone());
        report.loaded.push(plugin.manifest.name.clone());
        plugins.push(plugin);
        Self {
            engine: self.engine,
            plugins: Arc::new(plugins),
            budget: self.budget,
            report: Arc::new(report),
        }
    }

    /// 返回共享引擎（测试辅助）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&Engine`：引擎
    pub fn engine(&self) -> &Engine {
        &self.engine
    }
}
