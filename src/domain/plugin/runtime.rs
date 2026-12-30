use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rquickjs::prelude::Async;
use rquickjs::{AsyncContext, AsyncRuntime, CatchResultExt, Function, Object, Promise};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tracing::{debug, info, warn};

use super::error::{PluginError, PluginResult};
use super::host_ops::{dispatch_codec_op, dispatch_crypto_op};
use super::http_bridge::{BridgeHttpRequest, HttpBridgePolicy, PluginHttpBridge};
use super::manifest::PluginManifest;
use super::store::{PluginStore, redact_secrets};

/// 单次插件调用的宿主机上下文（注入配置、日志脱敏词与持久化 KV 缓存句柄）。
#[derive(Clone, Default)]
pub struct PluginInvocationContext {
    /// 注入 `melo.config` 的有效配置键值表（含已合并的默认值与密钥）。
    pub config_values: BTreeMap<String, serde_json::Value>,
    /// 供 `melo.log` 实时打码的敏感配置值列表。
    pub secret_values_for_redaction: Vec<String>,
    /// 可选 SQLite 插件仓储（为 `None` 时 `melo.cache` 退化为单次调用内存缓存）。
    pub store: Option<PluginStore>,
}

/// 插件单次执行的沙盒资源预算。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxBudget {
    /// JS 堆内存上限（字节，默认 16 MiB）。
    pub max_memory_bytes: usize,
    /// JS 调用栈上限（字节，默认 512 KiB）。
    pub max_stack_bytes: usize,
    /// 单次调用超时上限（毫秒，默认 10 秒）。
    pub timeout_ms: u64,
}

impl Default for SandboxBudget {
    /// 构造默认沙盒资源预算。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：默认预算（16 MiB 堆、512 KiB 栈、10s 超时）
    fn default() -> Self {
        Self {
            max_memory_bytes: 16 * 1024 * 1024,
            max_stack_bytes: 512 * 1024,
            timeout_ms: 10_000,
        }
    }
}

/// 单个已加载并验证的 `rquickjs` 插件实例（持有清单、脚本源码与受控 HTTP 桥接）。
pub struct LoadedPlugin {
    /// 插件清单（含 ID、能力与 `permissions.domains`）。
    pub manifest: PluginManifest,
    /// 插件入口 JS 源码。
    script_source: String,
    /// 绑定该插件域名白名单与限流窗口的受控 HTTP 桥接器。
    http_bridge: Arc<PluginHttpBridge>,
}

impl LoadedPlugin {
    /// 从清单与 JS 源码构造插件实例并校验基础语法合法性。
    ///
    /// # 参数
    /// - `manifest`：已校验的插件清单
    /// - `script_source`：入口 `index.js` 脚本源码
    /// - `http_policy`：宿主机 HTTP 桥接安全策略
    ///
    /// # 返回值
    /// - `PluginResult<Self>`：就绪的插件实例
    pub fn new(
        manifest: PluginManifest,
        script_source: String,
        http_policy: HttpBridgePolicy,
    ) -> PluginResult<Self> {
        manifest.validate()?;
        if script_source.trim().is_empty() {
            return Err(PluginError::Script("plugin script is empty".to_string()));
        }
        let http_bridge = Arc::new(PluginHttpBridge::new(manifest.clone(), http_policy)?);
        Ok(Self {
            manifest,
            script_source,
            http_bridge,
        })
    }

    /// 返回该插件专属的受控 HTTP 桥接器引用（供音频流缓存与封面下载复用域名白名单）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Arc<PluginHttpBridge>`：受控 HTTP 桥接器
    pub fn http_bridge(&self) -> Arc<PluginHttpBridge> {
        Arc::clone(&self.http_bridge)
    }

    /// 在隔离的 `rquickjs::AsyncRuntime` 沙盒中执行指定扩展点方法。
    ///
    /// 每次调用均使用独立隔离的 `AsyncRuntime` + `AsyncContext`，强制配置：
    /// - 堆内存上限 (`set_memory_limit`)
    /// - 栈深度上限 (`set_max_stack_size`)
    /// - 死循环中断处理器 (`set_interrupt_handler`) + 外层 `tokio::time::timeout`
    /// - 仅注入受控 `melo.http.fetch` 与 `melo.log`，绝不暴露文件系统与进程执行权限
    ///
    /// # 参数
    /// - `method_name`：插件导出的异步/同步方法名（例如 `"searchTracks"`）
    /// - `input`：可序列化为 JSON 的输入请求
    /// - `budget`：本次执行的内存/栈/超时预算
    ///
    /// # 返回值
    /// - `PluginResult<Out>`：反序列化后的强类型响应
    pub async fn invoke<In, Out>(
        &self,
        method_name: &str,
        input: &In,
        budget: SandboxBudget,
    ) -> PluginResult<Out>
    where
        In: Serialize,
        Out: DeserializeOwned,
    {
        self.invoke_with_context(
            method_name,
            input,
            budget,
            PluginInvocationContext::default(),
        )
        .await
    }

    /// 在隔离沙盒中执行扩展点方法，并注入运行期配置、`melo.cache`、`melo.crypto` 与 `melo.codec`。
    ///
    /// # 参数
    /// - `method_name`：插件导出的异步/同步方法名
    /// - `input`：可序列化为 JSON 的输入请求
    /// - `budget`：内存/栈/超时预算
    /// - `invocation_ctx`：单次调用宿主机上下文（配置、脱敏词与 SQLite 缓存）
    ///
    /// # 返回值
    /// - `PluginResult<Out>`：反序列化后的强类型响应
    pub async fn invoke_with_context<In, Out>(
        &self,
        method_name: &str,
        input: &In,
        budget: SandboxBudget,
        invocation_ctx: PluginInvocationContext,
    ) -> PluginResult<Out>
    where
        In: Serialize,
        Out: DeserializeOwned,
    {
        // 同步 JS 在单次 poll 内可能占满时间预算，不能占用 Tokio 的 I/O 工作线程。
        // 把许可移入阻塞任务，调用方断开后也不会突破并发上限。
        static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
        let slot = SLOTS.try_acquire().map_err(|_| PluginError::Busy)?;
        let input_json = serde_json::to_string(input)?;
        let method = method_name.to_string();
        let source = self.script_source.clone();
        let plugin_id = self.manifest.id.clone();
        let bridge = Arc::clone(&self.http_bridge);
        let handle = tokio::runtime::Handle::current();
        let raw_json = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            handle.block_on(Self::run_isolated(
                input_json,
                method,
                source,
                plugin_id,
                bridge,
                budget,
                invocation_ctx,
            ))
        })
        .await
        .map_err(|err| PluginError::Execution(format!("plugin_worker_failed: {err}")))??;
        serde_json::from_str::<Out>(&raw_json).map_err(|err| {
            PluginError::Contract(format!(
                "plugin `{}` method `{method_name}` returned invalid JSON contract: {err}",
                self.manifest.id
            ))
        })
    }

    async fn run_isolated(
        input_json: String,
        method: String,
        script_source: String,
        plugin_id: String,
        bridge: Arc<PluginHttpBridge>,
        budget: SandboxBudget,
        invocation_ctx: PluginInvocationContext,
    ) -> PluginResult<String> {
        let timeout_ms = budget.timeout_ms.max(10);
        let timeout_dur = Duration::from_millis(timeout_ms);
        let deadline = Instant::now() + timeout_dur;

        let rt = AsyncRuntime::new()
            .map_err(|err| PluginError::Script(format!("create_quickjs_runtime_failed: {err}")))?;
        rt.set_memory_limit(budget.max_memory_bytes).await;
        rt.set_max_stack_size(budget.max_stack_bytes).await;
        rt.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)))
            .await;

        let ctx = AsyncContext::full(&rt)
            .await
            .map_err(|err| PluginError::Script(format!("create_quickjs_context_failed: {err}")))?;

        let config_json = serde_json::to_string(&invocation_ctx.config_values)?;
        let redaction_secrets = Arc::new(invocation_ctx.secret_values_for_redaction);
        let store_opt = invocation_ctx.store;
        let fallback_mem_cache: Arc<Mutex<BTreeMap<String, String>>> =
            Arc::new(Mutex::new(BTreeMap::new()));

        let fut = async move {
            let output_json: PluginResult<String> = ctx
                .async_with(async |ctx| {
                    // 1. 注入最小宿主机对象 `melo = { http, config, cache, crypto, codec, log }`（零 fs / 零 os / 零 exec）
                    let globals = ctx.globals();
                    let melo_obj = Object::new(ctx.clone()).map_err(|err| {
                        PluginError::Script(format!("create_melo_global_failed: {err}"))
                    })?;
                    let http_obj = Object::new(ctx.clone()).map_err(|err| {
                        PluginError::Script(format!("create_melo_http_failed: {err}"))
                    })?;

                    let bridge_for_fetch = Arc::clone(&bridge);
                    let fetch_fn = Function::new(
                        ctx.clone(),
                        Async(move |req_json: String| {
                            let bridge = Arc::clone(&bridge_for_fetch);
                            async move {
                                let parsed: BridgeHttpRequest =
                                    match serde_json::from_str(&req_json) {
                                        Ok(v) => v,
                                        Err(err) => {
                                            return serde_json::json!({
                                                "__melo_error": format!("invalid fetch request: {err}")
                                            })
                                            .to_string();
                                        }
                                    };
                                match bridge.fetch(parsed).await {
                                    Ok(resp) => serde_json::to_string(&resp).unwrap_or_else(|e| {
                                        serde_json::json!({
                                            "__melo_error": format!("encode response failed: {e}")
                                        })
                                        .to_string()
                                    }),
                                    Err(err) => serde_json::json!({
                                        "__melo_error": err.to_string()
                                    })
                                    .to_string(),
                                }
                            }
                        }),
                    )
                    .map_err(|err| {
                        PluginError::Script(format!("register_http_fetch_failed: {err}"))
                    })?;

                    let cache_plugin_id = plugin_id.clone();
                    let cache_store = store_opt.clone();
                    let cache_fallback = Arc::clone(&fallback_mem_cache);
                    let cache_fn = Function::new(
                        ctx.clone(),
                        Async(move |req_json: String| {
                            let pid = cache_plugin_id.clone();
                            let store = cache_store.clone();
                            let fallback = Arc::clone(&cache_fallback);
                            async move {
                                #[derive(serde::Deserialize)]
                                struct CacheOpReq {
                                    op: String,
                                    key: String,
                                    #[serde(default)]
                                    value: Option<String>,
                                    #[serde(default)]
                                    ttl_seconds: Option<i64>,
                                }
                                let parsed: CacheOpReq = match serde_json::from_str(&req_json) {
                                    Ok(v) => v,
                                    Err(err) => {
                                        return serde_json::json!({
                                            "__melo_error": format!("invalid cache request: {err}")
                                        })
                                        .to_string();
                                    }
                                };
                                let result: PluginResult<serde_json::Value> = match (parsed.op.as_str(), store) {
                                    ("get", Some(s)) => s
                                        .cache_get(&pid, &parsed.key)
                                        .await
                                        .map(|v| v.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null)),
                                    ("set", Some(s)) => s
                                        .cache_set(
                                            &pid,
                                            &parsed.key,
                                            parsed.value.as_deref().unwrap_or(""),
                                            parsed.ttl_seconds,
                                        )
                                        .await
                                        .map(|()| serde_json::Value::Bool(true)),
                                    ("delete", Some(s)) => s
                                        .cache_delete(&pid, &parsed.key)
                                        .await
                                        .map(|()| serde_json::Value::Bool(true)),
                                    ("get", None) => {
                                        let guard = fallback.lock().unwrap_or_else(|p| p.into_inner());
                                        Ok(guard
                                            .get(&parsed.key)
                                            .cloned()
                                            .map(serde_json::Value::String)
                                            .unwrap_or(serde_json::Value::Null))
                                    }
                                    ("set", None) => {
                                        let mut guard = fallback.lock().unwrap_or_else(|p| p.into_inner());
                                        guard.insert(
                                            parsed.key,
                                            parsed.value.unwrap_or_default(),
                                        );
                                        Ok(serde_json::Value::Bool(true))
                                    }
                                    ("delete", None) => {
                                        let mut guard = fallback.lock().unwrap_or_else(|p| p.into_inner());
                                        guard.remove(&parsed.key);
                                        Ok(serde_json::Value::Bool(true))
                                    }
                                    (other, _) => Err(PluginError::Execution(format!(
                                        "unsupported melo.cache op `{other}`"
                                    ))),
                                };
                                match result {
                                    Ok(val) => serde_json::json!({ "ok": true, "value": val }).to_string(),
                                    Err(err) => serde_json::json!({ "__melo_error": err.to_string() }).to_string(),
                                }
                            }
                        }),
                    )
                    .map_err(|err| {
                        PluginError::Script(format!("register_cache_fn_failed: {err}"))
                    })?;

                    let crypto_fn = Function::new(ctx.clone(), move |op: String, payload_json: String| {
                        match dispatch_crypto_op(&op, &payload_json) {
                            Ok(val) => serde_json::json!({ "value": val }).to_string(),
                            Err(err) => serde_json::json!({ "__melo_error": err.to_string() }).to_string(),
                        }
                    })
                    .map_err(|err| {
                        PluginError::Script(format!("register_crypto_fn_failed: {err}"))
                    })?;

                    let codec_fn = Function::new(ctx.clone(), move |op: String, payload_json: String| {
                        match dispatch_codec_op(&op, &payload_json) {
                            Ok(val) => serde_json::json!({ "value": val }).to_string(),
                            Err(err) => serde_json::json!({ "__melo_error": err.to_string() }).to_string(),
                        }
                    })
                    .map_err(|err| {
                        PluginError::Script(format!("register_codec_fn_failed: {err}"))
                    })?;

                    let log_plugin_id = plugin_id.clone();
                    let log_secrets = Arc::clone(&redaction_secrets);
                    let log_fn = Function::new(ctx.clone(), move |level: String, msg: String| {
                        let safe_msg = redact_secrets(&msg, &log_secrets);
                        match level.as_str() {
                            "warn" | "error" => {
                                warn!(plugin_id = %log_plugin_id, level = %level, "plugin log: {safe_msg}")
                            }
                            "debug" => {
                                debug!(plugin_id = %log_plugin_id, "plugin log: {safe_msg}")
                            }
                            _ => {
                                info!(plugin_id = %log_plugin_id, "plugin log: {safe_msg}")
                            }
                        }
                    })
                    .map_err(|err| PluginError::Script(format!("register_log_failed: {err}")))?;

                    http_obj
                        .set("__rawFetch", fetch_fn)
                        .map_err(|err| PluginError::Script(format!("bind_raw_fetch_failed: {err}")))?;
                    melo_obj
                        .set("http", http_obj)
                        .map_err(|err| PluginError::Script(format!("bind_melo_http_failed: {err}")))?;
                    melo_obj
                        .set("__rawCache", cache_fn)
                        .map_err(|err| PluginError::Script(format!("bind_raw_cache_failed: {err}")))?;
                    melo_obj
                        .set("__rawCrypto", crypto_fn)
                        .map_err(|err| PluginError::Script(format!("bind_raw_crypto_failed: {err}")))?;
                    melo_obj
                        .set("__rawCodec", codec_fn)
                        .map_err(|err| PluginError::Script(format!("bind_raw_codec_failed: {err}")))?;
                    melo_obj
                        .set("__configJson", config_json.as_str())
                        .map_err(|err| PluginError::Script(format!("bind_config_json_failed: {err}")))?;
                    melo_obj
                        .set("log", log_fn)
                        .map_err(|err| PluginError::Script(format!("bind_melo_log_failed: {err}")))?;
                    globals
                        .set("melo", melo_obj)
                        .map_err(|err| PluginError::Script(format!("bind_melo_failed: {err}")))?;

                    // 2. 注入轻量 JS 封装：`melo.http` / `melo.config` / `melo.cache` / `melo.crypto` / `melo.codec` + CommonJS 垫片
                    let bootstrap_js = r#"
                        globalThis.module = { exports: {} };
                        globalThis.exports = globalThis.module.exports;
                        const __unwrapHost = (raw) => {
                            const parsed = JSON.parse(raw);
                            if (parsed && typeof parsed.__melo_error === "string") {
                                throw new Error(parsed.__melo_error);
                            }
                            return parsed;
                        };
                        globalThis.melo.http.fetch = async function(input, init) {
                            const req = typeof input === "string"
                                ? Object.assign({ url: input }, init || {})
                                : Object.assign({}, input || {});
                            const raw = await globalThis.melo.http.__rawFetch(JSON.stringify(req));
                            return __unwrapHost(raw);
                        };
                        const __cfgSnapshot = Object.freeze(JSON.parse(globalThis.melo.__configJson || "{}"));
                        globalThis.melo.config = {
                            get(key) {
                                return Object.prototype.hasOwnProperty.call(__cfgSnapshot, key)
                                    ? __cfgSnapshot[key]
                                    : null;
                            },
                            all() {
                                return Object.assign({}, __cfgSnapshot);
                            },
                        };
                        globalThis.melo.cache = {
                            async get(key) {
                                const raw = await globalThis.melo.__rawCache(JSON.stringify({ op: "get", key: String(key) }));
                                return __unwrapHost(raw).value;
                            },
                            async set(key, value, ttlSeconds) {
                                const payload = { op: "set", key: String(key), value: String(value) };
                                if (typeof ttlSeconds === "number" && Number.isFinite(ttlSeconds)) {
                                    payload.ttl_seconds = Math.trunc(ttlSeconds);
                                }
                                const raw = await globalThis.melo.__rawCache(JSON.stringify(payload));
                                __unwrapHost(raw);
                            },
                            async delete(key) {
                                const raw = await globalThis.melo.__rawCache(JSON.stringify({ op: "delete", key: String(key) }));
                                __unwrapHost(raw);
                            },
                        };
                        const __callCrypto = (op, payload) => {
                            const raw = globalThis.melo.__rawCrypto(op, JSON.stringify(payload || {}));
                            return __unwrapHost(raw).value;
                        };
                        const __callCodec = (op, payload) => {
                            const raw = globalThis.melo.__rawCodec(op, JSON.stringify(payload || {}));
                            return __unwrapHost(raw).value;
                        };
                        globalThis.melo.crypto = {
                            md5(input, inputEncoding) {
                                return __callCrypto("md5", { input: String(input), input_encoding: inputEncoding || "utf8" });
                            },
                            sha1(input, inputEncoding) {
                                return __callCrypto("sha1", { input: String(input), input_encoding: inputEncoding || "utf8" });
                            },
                            sha256(input, inputEncoding) {
                                return __callCrypto("sha256", { input: String(input), input_encoding: inputEncoding || "utf8" });
                            },
                            hmacSha256(key, data, opts) {
                                const o = opts || {};
                                return __callCrypto("hmacSha256", {
                                    key: String(key),
                                    data: String(data),
                                    key_encoding: o.keyEncoding || o.key_encoding || "utf8",
                                    data_encoding: o.dataEncoding || o.data_encoding || "utf8",
                                    output_encoding: o.outputEncoding || o.output_encoding || "hex",
                                });
                            },
                            aesEncrypt(opts) {
                                const o = opts || {};
                                return __callCrypto("aesEncrypt", {
                                    mode: o.mode || "ecb",
                                    data: String(o.data ?? ""),
                                    key: String(o.key ?? ""),
                                    iv: o.iv !== undefined && o.iv !== null ? String(o.iv) : undefined,
                                    padding: o.padding || "pkcs7",
                                    data_encoding: o.dataEncoding || o.data_encoding || "utf8",
                                    key_encoding: o.keyEncoding || o.key_encoding || "utf8",
                                    iv_encoding: o.ivEncoding || o.iv_encoding || "utf8",
                                    output_encoding: o.outputEncoding || o.output_encoding || "hex",
                                });
                            },
                            aesDecrypt(opts) {
                                const o = opts || {};
                                return __callCrypto("aesDecrypt", {
                                    mode: o.mode || "ecb",
                                    data: String(o.data ?? ""),
                                    key: String(o.key ?? ""),
                                    iv: o.iv !== undefined && o.iv !== null ? String(o.iv) : undefined,
                                    padding: o.padding || "pkcs7",
                                    data_encoding: o.dataEncoding || o.data_encoding || "base64",
                                    key_encoding: o.keyEncoding || o.key_encoding || "utf8",
                                    iv_encoding: o.ivEncoding || o.iv_encoding || "utf8",
                                    output_encoding: o.outputEncoding || o.output_encoding || "utf8",
                                });
                            },
                            des3Decrypt(opts) {
                                const o = opts || {};
                                return __callCrypto("des3Decrypt", {
                                    mode: o.mode || "ecb",
                                    variant: o.variant || "standard",
                                    data: String(o.data ?? ""),
                                    key: String(o.key ?? ""),
                                    iv: o.iv !== undefined && o.iv !== null ? String(o.iv) : undefined,
                                    padding: o.padding || undefined,
                                    data_encoding: o.dataEncoding || o.data_encoding || "hex",
                                    key_encoding: o.keyEncoding || o.key_encoding || "utf8",
                                    iv_encoding: o.ivEncoding || o.iv_encoding || "utf8",
                                    output_encoding: o.outputEncoding || o.output_encoding || "base64",
                                });
                            },
                            randomHex(bytes) {
                                return __callCrypto("randomHex", { bytes: Math.trunc(Number(bytes)) });
                            },
                            uuid() {
                                return __callCrypto("uuid", {});
                            },
                        };
                        globalThis.melo.codec = {
                            base64Encode(input, inputEncoding) {
                                return __callCodec("base64Encode", { input: String(input), input_encoding: inputEncoding || "utf8" });
                            },
                            base64Decode(input, outputEncoding) {
                                return __callCodec("base64Decode", { input: String(input), output_encoding: outputEncoding || "utf8" });
                            },
                            zlibInflate(input, opts) {
                                const o = opts || {};
                                return __callCodec("zlibInflate", {
                                    input: String(input),
                                    input_encoding: o.inputEncoding || o.input_encoding || "base64",
                                    output_encoding: o.outputEncoding || o.output_encoding || "utf8",
                                    raw_deflate: Boolean(o.rawDeflate || o.raw_deflate),
                                });
                            },
                            gzipDecompress(input, opts) {
                                const o = opts || {};
                                return __callCodec("gzipDecompress", {
                                    input: String(input),
                                    input_encoding: o.inputEncoding || o.input_encoding || "base64",
                                    output_encoding: o.outputEncoding || o.output_encoding || "utf8",
                                });
                            },
                        };
                    "#;
                    ctx.eval::<(), _>(bootstrap_js)
                        .catch(&ctx)
                        .map_err(|err| format_caught_error(err, deadline))?;

                    // 3. 执行插件入口脚本
                    ctx.eval::<(), _>(script_source.as_str())
                        .catch(&ctx)
                        .map_err(|err| format_caught_error(err, deadline))?;

                    // 4. 查找并异步调用目标扩展点方法，支持 Promise 或同步返回值
                    globals
                        .set("__melo_invoke_method", method.as_str())
                        .map_err(|err| PluginError::Script(err.to_string()))?;
                    globals
                        .set("__melo_invoke_input", input_json.as_str())
                        .map_err(|err| PluginError::Script(err.to_string()))?;

                    let invoke_js = r#"
                        (async () => {
                            const plugin = globalThis.meloPlugin || (globalThis.module && globalThis.module.exports) || {};
                            const fn = plugin[globalThis.__melo_invoke_method];
                            if (typeof fn !== "function") {
                                throw new Error("__MELO_MISSING_HOOK__:" + globalThis.__melo_invoke_method);
                            }
                            const payload = JSON.parse(globalThis.__melo_invoke_input);
                            const result = await fn.call(plugin, payload);
                            return JSON.stringify(result === undefined ? {} : result);
                        })()
                    "#;

                    let promise: Promise = ctx
                        .eval(invoke_js)
                        .catch(&ctx)
                        .map_err(|err| format_caught_error(err, deadline))?;

                    let result_json: String = promise
                        .into_future()
                        .await
                        .catch(&ctx)
                        .map_err(|err| format_caught_error(err, deadline))?;

                    Ok(result_json)
                })
                .await
                .map_err(|job_err| {
                    if Instant::now() >= deadline {
                        PluginError::Timeout(timeout_ms)
                    } else {
                        PluginError::Execution(format!("quickjs job error: {job_err:?}"))
                    }
                })?;

            // 清理 QuickJS 挂起任务，避免 runtime drop 时产生泄露日志
            let _ = rt.idle().await;
            output_json
        };

        tokio::time::timeout(timeout_dur, fut)
            .await
            .map_err(|_| PluginError::Timeout(timeout_ms))?
    }
}

/// 将 QuickJS 捕获到的异常精准归类为超时、缺口能力、权限拒绝或执行异常。
///
/// # 参数
/// - `err`：`rquickjs::CaughtError`
/// - `deadline`：本次调用截止时刻
///
/// # 返回值
/// - `PluginError`：归类后的宿主机错误
fn format_caught_error(err: rquickjs::CaughtError<'_>, deadline: Instant) -> PluginError {
    let text = err.to_string();
    if Instant::now() >= deadline || text.contains("interrupted") {
        return PluginError::Timeout(0);
    }
    if let Some(rest) = text.split("__MELO_MISSING_HOOK__:").nth(1) {
        let name = rest.lines().next().unwrap_or(rest).trim();
        return PluginError::MissingCapability(format!("method `{name}` not exported"));
    }
    if text.contains("plugin permission denied:") || text.contains("not in plugin") {
        return PluginError::Permission(text);
    }
    PluginError::Execution(text)
}
