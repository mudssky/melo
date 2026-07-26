use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 默认 presence TTL（秒）。
pub const DEFAULT_PRESENCE_TTL_SECS: u64 = 60;
/// 默认最大在线客户端数。
pub const DEFAULT_PRESENCE_MAX: usize = 200;

/// 内存中的客户端在线记录。
#[derive(Debug, Clone)]
pub struct ClientPresence {
    /// 客户端 ID。
    pub client_id: String,
    /// 自报名称。
    pub name: Option<String>,
    /// 播放模式：`local` / `remote` 等。
    pub mode: Option<String>,
    /// 最近活跃时刻。
    pub last_seen: Instant,
    /// 可选 User-Agent 短摘要。
    pub user_agent_short: Option<String>,
}

/// 列表 DTO 用的只读快照（无 Instant，便于序列化）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientPresenceSnapshot {
    /// 客户端 ID。
    pub client_id: String,
    /// 自报名称。
    pub name: Option<String>,
    /// 播放模式。
    pub mode: Option<String>,
    /// 距上次心跳的毫秒数。
    pub last_seen_age_ms: u64,
    /// 是否持有服务器出声锁（由调用方填入）。
    pub holds_output_lock: bool,
    /// User-Agent 短摘要。
    pub user_agent_short: Option<String>,
}

/// 客户端在线注册表（内存 + TTL + 容量上限）。
#[derive(Debug)]
pub struct ClientPresenceRegistry {
    entries: Mutex<HashMap<String, ClientPresence>>,
    ttl: Duration,
    max_entries: usize,
}

impl Default for ClientPresenceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ClientPresenceRegistry {
    /// 使用默认 TTL（60s）与容量（200）构造。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：注册表
    pub fn new() -> Self {
        Self::with_limits(
            Duration::from_secs(DEFAULT_PRESENCE_TTL_SECS),
            DEFAULT_PRESENCE_MAX,
        )
    }

    /// 自定义 TTL / 容量（测试用）。
    ///
    /// # 参数
    /// - `ttl`：空闲超时
    /// - `max_entries`：最大条目数
    ///
    /// # 返回值
    /// - `Self`：注册表
    pub fn with_limits(ttl: Duration, max_entries: usize) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
            max_entries: max_entries.max(1),
        }
    }

    /// 清理过期并在超限时淘汰最旧项。
    ///
    /// # 参数
    /// - `entries`：可变表
    /// - `now`：当前时刻
    ///
    /// # 返回值
    /// - 无
    fn maintain_locked(&self, entries: &mut HashMap<String, ClientPresence>, now: Instant) {
        let ttl = self.ttl;
        entries.retain(|_, presence| now.duration_since(presence.last_seen) <= ttl);
        while entries.len() > self.max_entries {
            let oldest = entries
                .iter()
                .min_by_key(|(_, presence)| presence.last_seen)
                .map(|(id, _)| id.clone());
            if let Some(id) = oldest {
                entries.remove(&id);
            } else {
                break;
            }
        }
    }

    /// 登记或刷新客户端在线状态。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID（空串忽略）
    /// - `name`：可选名称（`Some` 时覆盖，`None` 保留旧值）
    /// - `mode`：可选模式
    /// - `user_agent_short`：可选 UA 摘要
    /// - `now`：当前时刻
    ///
    /// # 返回值
    /// - 无
    pub fn hello(
        &self,
        client_id: &str,
        name: Option<String>,
        mode: Option<String>,
        user_agent_short: Option<String>,
        now: Instant,
    ) {
        let client_id = client_id.trim();
        if client_id.is_empty() {
            return;
        }
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        self.maintain_locked(&mut entries, now);
        match entries.get_mut(client_id) {
            Some(existing) => {
                existing.last_seen = now;
                if let Some(name) = name {
                    existing.name = Some(name);
                }
                if let Some(mode) = mode {
                    existing.mode = Some(mode);
                }
                if let Some(ua) = user_agent_short {
                    existing.user_agent_short = Some(ua);
                }
            }
            None => {
                // 预留槽位：maintain 后若仍满，再踢最旧
                if entries.len() >= self.max_entries {
                    let oldest = entries
                        .iter()
                        .min_by_key(|(_, presence)| presence.last_seen)
                        .map(|(id, _)| id.clone());
                    if let Some(id) = oldest {
                        entries.remove(&id);
                    }
                }
                entries.insert(
                    client_id.to_string(),
                    ClientPresence {
                        client_id: client_id.to_string(),
                        name,
                        mode,
                        last_seen: now,
                        user_agent_short,
                    },
                );
            }
        }
    }

    /// 仅刷新 last_seen（WS 消息 / heartbeat）。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    /// - `now`：当前时刻
    ///
    /// # 返回值
    /// - 无
    pub fn touch(&self, client_id: &str, now: Instant) {
        let client_id = client_id.trim();
        if client_id.is_empty() {
            return;
        }
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        self.maintain_locked(&mut entries, now);
        if let Some(existing) = entries.get_mut(client_id) {
            existing.last_seen = now;
        }
    }

    /// 列出未过期客户端快照（不含 output lock 字段，调用方填充）。
    ///
    /// # 参数
    /// - `now`：当前时刻
    ///
    /// # 返回值
    /// - `Vec<ClientPresenceSnapshot>`：按 last_seen 新→旧
    pub fn list(&self, now: Instant) -> Vec<ClientPresenceSnapshot> {
        let Ok(mut entries) = self.entries.lock() else {
            return Vec::new();
        };
        self.maintain_locked(&mut entries, now);
        let mut items: Vec<ClientPresenceSnapshot> = entries
            .values()
            .map(|presence| {
                let age = now
                    .duration_since(presence.last_seen)
                    .as_millis()
                    .min(u128::from(u64::MAX)) as u64;
                ClientPresenceSnapshot {
                    client_id: presence.client_id.clone(),
                    name: presence.name.clone(),
                    mode: presence.mode.clone(),
                    last_seen_age_ms: age,
                    holds_output_lock: false,
                    user_agent_short: presence.user_agent_short.clone(),
                }
            })
            .collect();
        items.sort_by_key(|item| item.last_seen_age_ms);
        items
    }

    /// 当前未过期条目数（测试用）。
    ///
    /// # 参数
    /// - `now`：当前时刻
    ///
    /// # 返回值
    /// - `usize`：数量
    pub fn len(&self, now: Instant) -> usize {
        self.list(now).len()
    }

    /// 是否为空。
    ///
    /// # 参数
    /// - `now`：当前时刻
    ///
    /// # 返回值
    /// - `bool`：无活跃客户端
    pub fn is_empty(&self, now: Instant) -> bool {
        self.len(now) == 0
    }
}

#[cfg(test)]
mod tests;
