//! 基于嵌入式 `rquickjs` 的沙盒插件平台与 5 类核心扩展点。
//!
//! 设计要点：
//! - 单目录插件包形态：`plugins/<id>/manifest.json + index.js`
//! - 强制堆内存上限、栈深度上限、超时中断处理器与 `tokio::time::timeout` 双保险
//! - 网络请求一律经宿主机受控桥接 `melo.http.fetch`（校验 `permissions.domains` 白名单、禁重定向绕过、防 SSRF 与速率限制），不暴露文件系统与进程执行
//! - 开放 5 类核心扩展点：音源搜索与流解析、歌词源、元数据/封面刮削、Scrobbler、歌单导入
//! - 支持在线音源边播边缓存及「一键收入本地曲库（下载原音质 + `lofty` 原子内嵌标签/封面/LRC 歌词后入库）」

pub mod contracts;
pub mod error;
pub mod http_bridge;
pub mod importer;
pub mod manifest;
pub mod registry;
pub mod runtime;

pub use contracts::{
    LyricsSearchRequest, LyricsSearchResponse, MetadataScrapeRequest, MetadataScrapeResponse,
    PlaylistImportRequest, PlaylistImportResponse, PluginLyricsCandidate, PluginMetadataCandidate,
    PluginTrack, ScrobbleEventKind, ScrobbleRequest, ScrobbleResponse, StreamResolveRequest,
    StreamResolveResponse, TrackSearchRequest, TrackSearchResponse,
};
pub use error::{PluginError, PluginResult};
pub use http_bridge::{BridgeHttpRequest, BridgeHttpResponse, HttpBridgePolicy, PluginHttpBridge};
pub use importer::{
    CachedPluginStream, ImportPluginTrackRequest, ImportPluginTrackResponse, PluginMediaManager,
};
pub use manifest::{PluginCapability, PluginManifest, PluginPermissions};
pub use registry::{PluginLoadReport, PluginRegistry, PluginSummary};
pub use runtime::{LoadedPlugin, SandboxBudget};

#[cfg(test)]
mod tests;
