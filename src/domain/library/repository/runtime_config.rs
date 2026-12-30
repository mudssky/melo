use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use utoipa::ToSchema;

use crate::core::config::paths::ConfigLocationSource;
use crate::core::config::settings::AssetSourcePriority;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};

use super::LibraryRepository;

/// 单个配置字段的生效来源（SQLite 运行态覆盖 vs `config.toml`/环境变量默认）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConfigValueSource {
    /// 来自 SQLite `server_runtime_settings` 运行态持久化覆盖（热生效、重启保留）。
    Sqlite,
    /// 回落自静态 `config.toml`、环境变量或内置默认值。
    ConfigFile,
}

/// 服务端实际生效的配置与数据目录路径摘要（供 Web 设置页与 CLI 透明核对）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ServerRuntimePaths {
    /// 服务端实际解析到的配置文件路径。
    pub config_path: String,
    /// 配置文件路径命中的来源优先级。
    pub config_source: ConfigLocationSource,
    /// 加载时刻该配置文件是否存在于磁盘。
    pub config_exists: bool,
    /// 服务端数据根目录（用于数据库、缓存、隔离回收站等相对路径解析）。
    pub data_dir: String,
    /// 当前生效的 SQLite 数据库文件路径。
    pub database_path: String,
    /// 若显式注入了 `MELO_DATA_DIR`，展示其原值。
    pub env_data_dir: Option<String>,
}

/// 服务端运行态可变配置快照（SQLite 持久化覆盖，未覆盖项自动回落 `config.toml`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ServerRuntimeConfig {
    /// 服务端配置文件与数据目录路径摘要。
    pub paths: ServerRuntimePaths,
    /// 全局默认只读保护（作用于未归属任何已注册目录的路径，以及新建目录的默认只读值；已注册目录以各自 `library_roots.read_only` 为准）。
    pub default_read_only: bool,
    /// `default_read_only` 当前生效来源。
    pub default_read_only_source: ConfigValueSource,
    /// daemon 启动后是否自动触发后台增量扫描。
    pub scan_on_startup: bool,
    /// `scan_on_startup` 当前生效来源。
    pub scan_on_startup_source: ConfigValueSource,
    /// 定时后台增量扫描间隔（分钟，`0` 表示关闭定时扫描）。
    pub scan_interval_minutes: u64,
    /// `scan_interval_minutes` 当前生效来源。
    pub scan_interval_minutes_source: ConfigValueSource,
    /// 扫描时并行读取音频标签的并发度（`1..=16`）。
    pub scan_concurrency: usize,
    /// `scan_concurrency` 当前生效来源。
    pub scan_concurrency_source: ConfigValueSource,
    /// 封面与歌词读取优先级（`sidecar_first` / `embedded_first`）。
    pub sidecar_priority: AssetSourcePriority,
    /// `sidecar_priority` 当前生效来源。
    pub sidecar_priority_source: ConfigValueSource,
    /// 是否存在任何 SQLite 运行态覆盖字段。
    pub has_runtime_overrides: bool,
    /// 最近一次在 SQLite 更新运行态配置的时间（RFC3339）。
    pub updated_at: Option<String>,
}

/// 更新服务端运行态配置请求体（仅传需要修改的字段；设 `reset_to_file = true` 可清空 SQLite 覆盖回落 `config.toml`）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct UpdateServerRuntimeConfigInput {
    /// 若为 `true`，清空 SQLite 运行态覆盖，使全部运行态参数回落至 `config.toml` / 环境变量值。
    #[serde(default)]
    pub reset_to_file: bool,
    /// 更新全局默认只读保护。
    #[serde(default)]
    pub default_read_only: Option<bool>,
    /// 更新启动自动增量扫描开关。
    #[serde(default)]
    pub scan_on_startup: Option<bool>,
    /// 更新定时增量扫描间隔（分钟，`0` 表示禁用）。
    #[serde(default)]
    pub scan_interval_minutes: Option<u64>,
    /// 更新扫描并发度（`1..=16`）。
    #[serde(default)]
    pub scan_concurrency: Option<usize>,
    /// 更新封面与歌词读取优先级。
    #[serde(default)]
    pub sidecar_priority: Option<AssetSourcePriority>,
}

fn db_error(err: sqlx::Error) -> MeloError {
    MeloError::Message(err.to_string())
}

impl LibraryRepository {
    /// 组装当前服务端的路径解析摘要（零数据库开销）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `ServerRuntimePaths`：实际生效的配置路径、数据目录与数据库路径
    pub fn runtime_paths(&self) -> ServerRuntimePaths {
        let meta = &self.settings.runtime_meta;
        let config_path = if !meta.config_path.as_os_str().is_empty() {
            meta.config_path.clone()
        } else {
            self.settings.config_base_dir().join("config.toml")
        };
        ServerRuntimePaths {
            config_path: config_path.to_string_lossy().into_owned(),
            config_source: meta.config_source,
            config_exists: meta.config_exists,
            data_dir: self
                .settings
                .config_base_dir()
                .to_string_lossy()
                .into_owned(),
            database_path: self.settings.database.path.as_str().to_string(),
            env_data_dir: meta
                .env_data_dir
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
        }
    }

    /// 读取合并后的服务端有效运行态配置（SQLite 覆盖优先，空字段回落 `config.toml` / 环境变量）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<ServerRuntimeConfig>`：完整运行态配置及各字段来源
    pub async fn get_server_runtime_config(&self) -> MeloResult<ServerRuntimeConfig> {
        let pool = connect(&self.settings).await?;
        self.get_server_runtime_config_with_pool(&pool).await
    }

    /// 复用既有 SQLite 连接池读取服务端有效运行态配置。
    ///
    /// # 参数
    /// - `pool`：SQLite 连接池
    ///
    /// # 返回值
    /// - `MeloResult<ServerRuntimeConfig>`：完整运行态配置
    pub(crate) async fn get_server_runtime_config_with_pool(
        &self,
        pool: &SqlitePool,
    ) -> MeloResult<ServerRuntimeConfig> {
        let row = sqlx::query(
            "SELECT default_read_only, scan_on_startup, scan_interval_minutes,
                    scan_concurrency, sidecar_priority, updated_at
             FROM server_runtime_settings
             WHERE id = 1",
        )
        .fetch_optional(pool)
        .await
        .map_err(db_error)?;

        let mut cfg = ServerRuntimeConfig {
            paths: self.runtime_paths(),
            default_read_only: self.settings.library.read_only,
            default_read_only_source: ConfigValueSource::ConfigFile,
            scan_on_startup: self.settings.library.scan_on_startup,
            scan_on_startup_source: ConfigValueSource::ConfigFile,
            scan_interval_minutes: self.settings.library.scan_interval_minutes,
            scan_interval_minutes_source: ConfigValueSource::ConfigFile,
            scan_concurrency: self.settings.library.scan_concurrency.clamp(1, 16),
            scan_concurrency_source: ConfigValueSource::ConfigFile,
            sidecar_priority: self.settings.library.sidecar_priority,
            sidecar_priority_source: ConfigValueSource::ConfigFile,
            has_runtime_overrides: false,
            updated_at: None,
        };

        let Some(row) = row else {
            return Ok(cfg);
        };

        let mut has_override = false;
        if let Some(ro) = row
            .try_get::<Option<i64>, _>("default_read_only")
            .map_err(db_error)?
        {
            cfg.default_read_only = ro != 0;
            cfg.default_read_only_source = ConfigValueSource::Sqlite;
            has_override = true;
        }
        if let Some(startup) = row
            .try_get::<Option<i64>, _>("scan_on_startup")
            .map_err(db_error)?
        {
            cfg.scan_on_startup = startup != 0;
            cfg.scan_on_startup_source = ConfigValueSource::Sqlite;
            has_override = true;
        }
        if let Some(interval) = row
            .try_get::<Option<i64>, _>("scan_interval_minutes")
            .map_err(db_error)?
        {
            cfg.scan_interval_minutes = interval.max(0) as u64;
            cfg.scan_interval_minutes_source = ConfigValueSource::Sqlite;
            has_override = true;
        }
        if let Some(concurrency) = row
            .try_get::<Option<i64>, _>("scan_concurrency")
            .map_err(db_error)?
        {
            cfg.scan_concurrency = (concurrency.clamp(1, 16)) as usize;
            cfg.scan_concurrency_source = ConfigValueSource::Sqlite;
            has_override = true;
        }
        if let Some(raw_prio) = row
            .try_get::<Option<String>, _>("sidecar_priority")
            .map_err(db_error)?
            && let Some(parsed) = AssetSourcePriority::parse(&raw_prio)
        {
            cfg.sidecar_priority = parsed;
            cfg.sidecar_priority_source = ConfigValueSource::Sqlite;
            has_override = true;
        }
        cfg.has_runtime_overrides = has_override;
        cfg.updated_at = row
            .try_get::<Option<String>, _>("updated_at")
            .map_err(db_error)?;

        Ok(cfg)
    }

    /// 快捷读取当前有效的全局默认只读保护开关（SQLite 运行态覆盖优先，回落 `config.toml`）。
    ///
    /// # 参数
    /// - `pool`：SQLite 连接池
    ///
    /// # 返回值
    /// - `MeloResult<bool>`：全局默认只读保护是否开启
    pub(crate) async fn effective_default_read_only_with_pool(
        &self,
        pool: &SqlitePool,
    ) -> MeloResult<bool> {
        let override_val: Option<Option<i64>> = sqlx::query_scalar(
            "SELECT default_read_only FROM server_runtime_settings WHERE id = 1",
        )
        .fetch_optional(pool)
        .await
        .map_err(db_error)?;
        Ok(override_val
            .flatten()
            .map(|v| v != 0)
            .unwrap_or(self.settings.library.read_only))
    }

    /// 持久化更新服务端运行态配置（热生效，绝不改写磁盘上的 `config.toml`）。
    ///
    /// # 参数
    /// - `input`：待更新的运行态配置字段或重置指令
    ///
    /// # 返回值
    /// - `MeloResult<ServerRuntimeConfig>`：更新后的完整生效配置
    pub async fn update_server_runtime_config(
        &self,
        input: &UpdateServerRuntimeConfigInput,
    ) -> MeloResult<ServerRuntimeConfig> {
        let pool = connect(&self.settings).await?;

        if input.reset_to_file {
            sqlx::query("DELETE FROM server_runtime_settings WHERE id = 1")
                .execute(&pool)
                .await
                .map_err(db_error)?;
            return self.get_server_runtime_config_with_pool(&pool).await;
        }

        let current_row = sqlx::query(
            "SELECT default_read_only, scan_on_startup, scan_interval_minutes,
                    scan_concurrency, sidecar_priority
             FROM server_runtime_settings
             WHERE id = 1",
        )
        .fetch_optional(&pool)
        .await
        .map_err(db_error)?;

        let cur_ro = match current_row.as_ref() {
            Some(r) => r
                .try_get::<Option<i64>, _>("default_read_only")
                .map_err(db_error)?,
            None => None,
        };
        let cur_startup = match current_row.as_ref() {
            Some(r) => r
                .try_get::<Option<i64>, _>("scan_on_startup")
                .map_err(db_error)?,
            None => None,
        };
        let cur_interval = match current_row.as_ref() {
            Some(r) => r
                .try_get::<Option<i64>, _>("scan_interval_minutes")
                .map_err(db_error)?,
            None => None,
        };
        let cur_concurrency = match current_row.as_ref() {
            Some(r) => r
                .try_get::<Option<i64>, _>("scan_concurrency")
                .map_err(db_error)?,
            None => None,
        };
        let cur_priority = match current_row.as_ref() {
            Some(r) => r
                .try_get::<Option<String>, _>("sidecar_priority")
                .map_err(db_error)?,
            None => None,
        };

        let next_ro = input
            .default_read_only
            .map(|v| if v { 1i64 } else { 0i64 })
            .or(cur_ro);
        let next_startup = input
            .scan_on_startup
            .map(|v| if v { 1i64 } else { 0i64 })
            .or(cur_startup);
        let next_interval = input
            .scan_interval_minutes
            .map(|v| v.min(10_080) as i64)
            .or(cur_interval);
        let next_concurrency = input
            .scan_concurrency
            .map(|v| v.clamp(1, 16) as i64)
            .or(cur_concurrency);
        let next_priority = input
            .sidecar_priority
            .map(|v| v.as_str().to_string())
            .or(cur_priority);

        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO server_runtime_settings (
                id, default_read_only, scan_on_startup, scan_interval_minutes,
                scan_concurrency, sidecar_priority, updated_at
             ) VALUES (1, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                default_read_only = excluded.default_read_only,
                scan_on_startup = excluded.scan_on_startup,
                scan_interval_minutes = excluded.scan_interval_minutes,
                scan_concurrency = excluded.scan_concurrency,
                sidecar_priority = excluded.sidecar_priority,
                updated_at = excluded.updated_at",
        )
        .bind(next_ro)
        .bind(next_startup)
        .bind(next_interval)
        .bind(next_concurrency)
        .bind(next_priority)
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(db_error)?;

        self.get_server_runtime_config_with_pool(&pool).await
    }
}
