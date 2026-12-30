//! 客户端多设备登记、昵称维护、删除与设备收听统计聚合。

use sqlx::{Row, SqlitePool};

use crate::core::error::{MeloError, MeloResult};

use super::ListeningStatsService;
use super::helpers::{db_err, now_rfc3339, sanitize_opt_text};
use super::types::{ClientDeviceItem, UpsertDeviceInput};

impl ListeningStatsService {
    /// 列出全部已登记设备及其收听统计（按最近活跃时间倒序）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<ClientDeviceItem>>`：设备列表
    pub async fn list_devices(&self) -> MeloResult<Vec<ClientDeviceItem>> {
        let pool = self.pool().await?;
        let rows = sqlx::query(
            "SELECT d.device_id, d.nickname, d.default_name, d.client_kind, d.platform,
                    d.first_seen_at, d.last_seen_at,
                    COALESCE(SUM(CASE WHEN e.effective_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                    COALESCE(SUM(CASE WHEN e.completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                    COALESCE(SUM(e.listened_seconds), 0.0) AS total_listened_seconds
             FROM client_devices d
             LEFT JOIN play_events e ON e.device_id = d.device_id
             GROUP BY d.device_id
             ORDER BY d.last_seen_at DESC, d.first_seen_at DESC",
        )
        .fetch_all(&pool)
        .await
        .map_err(db_err)?;

        rows.iter()
            .map(row_to_client_device)
            .collect::<MeloResult<Vec<_>>>()
    }

    /// 注册设备或更新自定义设备昵称。
    ///
    /// # 参数
    /// - `input`：设备信息与可选新昵称
    ///
    /// # 返回值
    /// - `MeloResult<ClientDeviceItem>`：更新后的设备条目
    pub async fn upsert_device(&self, input: UpsertDeviceInput) -> MeloResult<ClientDeviceItem> {
        let pool = self.pool().await?;
        let now = now_rfc3339();
        self.upsert_device_with_pool(&pool, input, &now).await
    }

    /// 删除指定设备条目（历史 `play_events` 保留快照名不受影响）。
    ///
    /// # 参数
    /// - `device_id`：设备 ID
    ///
    /// # 返回值
    /// - `MeloResult<bool>`：是否删除成功
    pub async fn delete_device(&self, device_id: &str) -> MeloResult<bool> {
        let trimmed = device_id.trim();
        if trimmed.is_empty() {
            return Err(MeloError::Message("invalid_device_id".to_string()));
        }
        let pool = self.pool().await?;
        let res = sqlx::query("DELETE FROM client_devices WHERE device_id = ?")
            .bind(trimmed)
            .execute(&pool)
            .await
            .map_err(db_err)?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn upsert_device_with_pool(
        &self,
        pool: &SqlitePool,
        input: UpsertDeviceInput,
        seen_at: &str,
    ) -> MeloResult<ClientDeviceItem> {
        let device_id = sanitize_opt_text(Some(&input.device_id), 96)
            .ok_or_else(|| MeloError::Message("invalid_device_id".to_string()))?;
        let default_name = sanitize_opt_text(input.default_name.as_deref(), 120)
            .unwrap_or_else(|| "未命名设备".to_string());
        let client_kind = sanitize_opt_text(input.client_kind.as_deref(), 32)
            .unwrap_or_else(|| "web".to_string());
        let platform = sanitize_opt_text(input.platform.as_deref(), 64);
        let user_agent = sanitize_opt_text(input.user_agent.as_deref(), 320);

        // `nickname` 为 `Some("")` 表示显式清空昵称恢复默认名；`None` 表示保留已有昵称。
        let update_nickname = input.nickname.is_some();
        let next_nickname = input
            .nickname
            .as_deref()
            .and_then(|raw| sanitize_opt_text(Some(raw), 64));

        if update_nickname {
            sqlx::query(
                "INSERT INTO client_devices (
                    device_id, nickname, default_name, client_kind, platform, user_agent, first_seen_at, last_seen_at
                 )
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(device_id) DO UPDATE SET
                    nickname = excluded.nickname,
                    default_name = COALESCE(NULLIF(excluded.default_name, '未命名设备'), client_devices.default_name),
                    client_kind = COALESCE(NULLIF(excluded.client_kind, ''), client_devices.client_kind),
                    platform = COALESCE(excluded.platform, client_devices.platform),
                    user_agent = COALESCE(excluded.user_agent, client_devices.user_agent),
                    last_seen_at = excluded.last_seen_at",
            )
            .bind(&device_id)
            .bind(&next_nickname)
            .bind(&default_name)
            .bind(&client_kind)
            .bind(&platform)
            .bind(&user_agent)
            .bind(seen_at)
            .bind(seen_at)
            .execute(pool)
            .await
            .map_err(db_err)?;
        } else {
            sqlx::query(
                "INSERT INTO client_devices (
                    device_id, nickname, default_name, client_kind, platform, user_agent, first_seen_at, last_seen_at
                 )
                 VALUES (?, NULL, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(device_id) DO UPDATE SET
                    default_name = COALESCE(NULLIF(excluded.default_name, '未命名设备'), client_devices.default_name),
                    client_kind = COALESCE(NULLIF(excluded.client_kind, ''), client_devices.client_kind),
                    platform = COALESCE(excluded.platform, client_devices.platform),
                    user_agent = COALESCE(excluded.user_agent, client_devices.user_agent),
                    last_seen_at = excluded.last_seen_at",
            )
            .bind(&device_id)
            .bind(&default_name)
            .bind(&client_kind)
            .bind(&platform)
            .bind(&user_agent)
            .bind(seen_at)
            .bind(seen_at)
            .execute(pool)
            .await
            .map_err(db_err)?;
        }

        let row = sqlx::query(
            "SELECT d.device_id, d.nickname, d.default_name, d.client_kind, d.platform,
                    d.first_seen_at, d.last_seen_at,
                    COALESCE(SUM(CASE WHEN e.effective_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                    COALESCE(SUM(CASE WHEN e.completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                    COALESCE(SUM(e.listened_seconds), 0.0) AS total_listened_seconds
             FROM client_devices d
             LEFT JOIN play_events e ON e.device_id = d.device_id
             WHERE d.device_id = ?
             GROUP BY d.device_id",
        )
        .bind(&device_id)
        .fetch_one(pool)
        .await
        .map_err(db_err)?;

        row_to_client_device(&row)
    }
}

fn row_to_client_device(row: &sqlx::sqlite::SqliteRow) -> MeloResult<ClientDeviceItem> {
    let nickname: Option<String> = row.try_get("nickname").map_err(db_err)?;
    let default_name: String = row.try_get("default_name").map_err(db_err)?;
    let display_name = nickname
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_name)
        .to_string();

    Ok(ClientDeviceItem {
        device_id: row.try_get("device_id").map_err(db_err)?,
        nickname,
        default_name,
        display_name,
        client_kind: row.try_get("client_kind").map_err(db_err)?,
        platform: row.try_get("platform").map_err(db_err)?,
        first_seen_at: row.try_get("first_seen_at").map_err(db_err)?,
        last_seen_at: row.try_get("last_seen_at").map_err(db_err)?,
        play_count: row.try_get("play_count").map_err(db_err)?,
        completed_plays: row.try_get("completed_plays").map_err(db_err)?,
        total_listened_seconds: row.try_get("total_listened_seconds").map_err(db_err)?,
    })
}
