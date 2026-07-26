use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 服务器出声控制权持有者信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputHolder {
    /// 持有者 client_id。
    pub client_id: String,
    /// 可选展示名。
    pub name: Option<String>,
}

/// 内部租约。
#[derive(Debug, Clone)]
struct OutputLease {
    holder: OutputHolder,
    expires_at: Instant,
}

/// 出声锁对外状态快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputLockView {
    /// 当前有效持有者；空闲为 None。
    pub holder: Option<OutputHolder>,
    /// 剩余租约毫秒；无持有者为 None。
    pub expires_in_ms: Option<u64>,
    /// 是否允许 steal。
    pub allow_steal: bool,
}

/// 出声锁错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputLockError {
    /// 他人持有且未过期。
    HeldByOther {
        /// 当前持有者。
        holder: OutputHolder,
        /// 剩余毫秒。
        expires_in_ms: u64,
    },
    /// 需要持锁才能操作，但当前无有效锁或不是自己。
    NotController {
        /// 当前持有者（可能为 None）。
        holder: Option<OutputHolder>,
        /// 剩余毫秒。
        expires_in_ms: Option<u64>,
    },
    /// 配置禁止强制接管。
    StealForbidden {
        /// 当前持有者。
        holder: OutputHolder,
        /// 剩余毫秒。
        expires_in_ms: u64,
    },
    /// 仅持有者可 release/heartbeat。
    NotHolder,
    /// 内部锁中毒。
    Poisoned,
}

/// 全局服务器出声控制权（租约模型）。
#[derive(Debug)]
pub struct OutputLockRegistry {
    lease: Mutex<Option<OutputLease>>,
}

impl Default for OutputLockRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl OutputLockRegistry {
    /// 创建空闲出声锁。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：注册表
    pub fn new() -> Self {
        Self {
            lease: Mutex::new(None),
        }
    }

    /// 读取当前锁状态。
    ///
    /// # 参数
    /// - `now`：当前时刻
    /// - `allow_steal`：配置是否允许 steal
    /// - `ttl`：租约时长（仅用于展示策略，过期以 expires_at 为准）
    ///
    /// # 返回值
    /// - `Result<OutputLockView, OutputLockError>`：状态视图
    pub fn status(
        &self,
        now: Instant,
        allow_steal: bool,
    ) -> Result<OutputLockView, OutputLockError> {
        let mut guard = self.lease.lock().map_err(|_| OutputLockError::Poisoned)?;
        Self::expire_locked(&mut guard, now);
        Ok(Self::view_locked(&guard, now, allow_steal))
    }

    /// 申请或续租控制权。
    ///
    /// # 参数
    /// - `client_id`：申请者
    /// - `name`：可选展示名
    /// - `now`：当前时刻
    /// - `ttl`：租约时长
    /// - `allow_steal`：仅影响返回视图
    ///
    /// # 返回值
    /// - `Result<OutputLockView, OutputLockError>`：成功后的状态
    pub fn acquire(
        &self,
        client_id: &str,
        name: Option<String>,
        now: Instant,
        ttl: Duration,
        allow_steal: bool,
    ) -> Result<OutputLockView, OutputLockError> {
        let mut guard = self.lease.lock().map_err(|_| OutputLockError::Poisoned)?;
        Self::expire_locked(&mut guard, now);
        if let Some(lease) = guard.as_ref()
            && lease.holder.client_id != client_id
        {
            let expires_in_ms = remaining_ms(lease.expires_at, now);
            return Err(OutputLockError::HeldByOther {
                holder: lease.holder.clone(),
                expires_in_ms,
            });
        }
        *guard = Some(OutputLease {
            holder: OutputHolder {
                client_id: client_id.to_string(),
                name,
            },
            expires_at: now + ttl,
        });
        Ok(Self::view_locked(&guard, now, allow_steal))
    }

    /// 持有者释放控制权。
    ///
    /// # 参数
    /// - `client_id`：调用者
    /// - `now`：当前时刻
    /// - `allow_steal`：视图字段
    ///
    /// # 返回值
    /// - `Result<OutputLockView, OutputLockError>`：释放后状态
    pub fn release(
        &self,
        client_id: &str,
        now: Instant,
        allow_steal: bool,
    ) -> Result<OutputLockView, OutputLockError> {
        let mut guard = self.lease.lock().map_err(|_| OutputLockError::Poisoned)?;
        Self::expire_locked(&mut guard, now);
        match guard.as_ref() {
            Some(lease) if lease.holder.client_id == client_id => {
                *guard = None;
                Ok(Self::view_locked(&guard, now, allow_steal))
            }
            Some(_) => Err(OutputLockError::NotHolder),
            None => Ok(Self::view_locked(&guard, now, allow_steal)),
        }
    }

    /// 持有者心跳续租。
    ///
    /// # 参数
    /// - `client_id`：持有者
    /// - `now`：当前时刻
    /// - `ttl`：新租约时长
    /// - `allow_steal`：视图字段
    ///
    /// # 返回值
    /// - `Result<OutputLockView, OutputLockError>`：续租后状态
    pub fn heartbeat(
        &self,
        client_id: &str,
        now: Instant,
        ttl: Duration,
        allow_steal: bool,
    ) -> Result<OutputLockView, OutputLockError> {
        let mut guard = self.lease.lock().map_err(|_| OutputLockError::Poisoned)?;
        Self::expire_locked(&mut guard, now);
        match guard.as_mut() {
            Some(lease) if lease.holder.client_id == client_id => {
                lease.expires_at = now + ttl;
                Ok(Self::view_locked(&guard, now, allow_steal))
            }
            _ => Err(OutputLockError::NotHolder),
        }
    }

    /// 强制接管控制权。
    ///
    /// # 参数
    /// - `client_id`：新持有者
    /// - `name`：可选展示名
    /// - `now`：当前时刻
    /// - `ttl`：租约
    /// - `allow_steal`：是否允许
    ///
    /// # 返回值
    /// - `Result<OutputLockView, OutputLockError>`：接管后状态
    pub fn steal(
        &self,
        client_id: &str,
        name: Option<String>,
        now: Instant,
        ttl: Duration,
        allow_steal: bool,
    ) -> Result<OutputLockView, OutputLockError> {
        if !allow_steal {
            let mut guard = self.lease.lock().map_err(|_| OutputLockError::Poisoned)?;
            Self::expire_locked(&mut guard, now);
            if let Some(lease) = guard.as_ref() {
                return Err(OutputLockError::StealForbidden {
                    holder: lease.holder.clone(),
                    expires_in_ms: remaining_ms(lease.expires_at, now),
                });
            }
            // 空闲时 steal 等价 acquire
        }
        let mut guard = self.lease.lock().map_err(|_| OutputLockError::Poisoned)?;
        Self::expire_locked(&mut guard, now);
        *guard = Some(OutputLease {
            holder: OutputHolder {
                client_id: client_id.to_string(),
                name,
            },
            expires_at: now + ttl,
        });
        Ok(Self::view_locked(&guard, now, allow_steal))
    }

    /// 校验 client 是否为当前出声控制器。
    ///
    /// - `ttl_secs == 0`：锁禁用，始终通过
    /// - `client_id == None`：legacy CLI/TUI，放行
    /// - 否则必须持有未过期锁
    ///
    /// # 参数
    /// - `client_id`：可选客户端 ID
    /// - `now`：当前时刻
    /// - `ttl_secs`：配置 TTL；0 表示禁用
    ///
    /// # 返回值
    /// - `Result<(), OutputLockError>`：通过或冲突
    pub fn ensure_controller(
        &self,
        client_id: Option<&str>,
        now: Instant,
        ttl_secs: u64,
    ) -> Result<(), OutputLockError> {
        if ttl_secs == 0 {
            return Ok(());
        }
        let Some(id) = client_id else {
            // 无 client_id：兼容单机 CLI/TUI，不强制锁。
            return Ok(());
        };
        let mut guard = self.lease.lock().map_err(|_| OutputLockError::Poisoned)?;
        Self::expire_locked(&mut guard, now);
        match guard.as_ref() {
            Some(lease) if lease.holder.client_id == id => Ok(()),
            Some(lease) => Err(OutputLockError::NotController {
                holder: Some(lease.holder.clone()),
                expires_in_ms: Some(remaining_ms(lease.expires_at, now)),
            }),
            None => Err(OutputLockError::NotController {
                holder: None,
                expires_in_ms: None,
            }),
        }
    }

    /// 清理过期租约。
    ///
    /// # 参数
    /// - `guard`：可变租约
    /// - `now`：当前时刻
    ///
    /// # 返回值
    /// - 无
    fn expire_locked(guard: &mut Option<OutputLease>, now: Instant) {
        if let Some(lease) = guard.as_ref()
            && lease.expires_at <= now
        {
            *guard = None;
        }
    }

    /// 从内部状态构造视图。
    ///
    /// # 参数
    /// - `guard`：租约
    /// - `now`：当前时刻
    /// - `allow_steal`：配置
    ///
    /// # 返回值
    /// - `OutputLockView`：对外视图
    fn view_locked(guard: &Option<OutputLease>, now: Instant, allow_steal: bool) -> OutputLockView {
        match guard {
            Some(lease) => OutputLockView {
                holder: Some(lease.holder.clone()),
                expires_in_ms: Some(remaining_ms(lease.expires_at, now)),
                allow_steal,
            },
            None => OutputLockView {
                holder: None,
                expires_in_ms: None,
                allow_steal,
            },
        }
    }
}

/// 计算剩余租约毫秒（至少 0）。
///
/// # 参数
/// - `expires_at`：过期时刻
/// - `now`：当前时刻
///
/// # 返回值
/// - `u64`：剩余毫秒
fn remaining_ms(expires_at: Instant, now: Instant) -> u64 {
    expires_at
        .saturating_duration_since(now)
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}

#[cfg(test)]
mod tests;
