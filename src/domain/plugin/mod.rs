//! 基于嵌入式 `rquickjs` 的沙盒插件平台、5 类核心扩展点与宿主机聚合刮削编排器。
//!
//! 设计要点：
//! - 单目录/ZIP 插件包形态：`plugins/<id>/manifest.json + index.js`
//! - 强制堆内存上限、栈深度上限、超时中断处理器与 `tokio::time::timeout` 双保险
//! - 网络请求一律经宿主机受控桥接 `melo.http.fetch`（校验 `permissions.domains` 白名单、禁重定向绕过、防 SSRF 与速率限制），不暴露文件系统与进程执行
//! - 向沙盒提供纯 Rust 宿主机能力：`melo.config` / `melo.cache` / `melo.crypto` / `melo.codec` / 脱敏 `melo.log`
//! - 开放 5 类核心扩展点：音源搜索与流解析、歌词源、元数据/封面刮削、Scrobbler、歌单导入
//! - 宿主机预制多源聚合刮削工作台接口（搜索打分、两阶段 `external_id` 查词与封面预览、安全写回与批量缺失补全）

pub mod contracts;
pub mod error;
pub mod host_ops;
pub mod http_bridge;
pub mod importer;
pub mod installer;
pub mod manifest;
pub mod registry;
pub mod runtime;
pub mod scrape;
pub mod store;

pub use contracts::{
    DiscoverDetailRequest, DiscoverDetailResponse, DiscoverSheetSummary, DiscoverSheetTagsResponse,
    DiscoverSheetsRequest, DiscoverSheetsResponse, DiscoverTagGroup, DiscoverTagItem,
    DiscoverTopListGroup, DiscoverTopListItem, DiscoverTopListsResponse, LyricsSearchRequest,
    LyricsSearchResponse, MetadataScrapeRequest, MetadataScrapeResponse, PlaylistImportRequest,
    PlaylistImportResponse, PluginLyricsCandidate, PluginMetadataCandidate, PluginTrack,
    ScrobbleEventKind, ScrobbleRequest, ScrobbleResponse, StreamResolveRequest,
    StreamResolveResponse, TrackSearchRequest, TrackSearchResponse,
};
pub use error::{PluginError, PluginResult};
pub use http_bridge::{
    BridgeHttpRequest, BridgeHttpResponse, FetchedPluginImage, HttpBridgePolicy, PluginHttpBridge,
};
pub use importer::{
    CachedPluginStream, ImportPluginTrackRequest, ImportPluginTrackResponse, PluginMediaManager,
};
pub use manifest::{
    PluginCacheConfig, PluginCapability, PluginConfigField, PluginConfigFieldType,
    PluginConfigSelectOption, PluginManifest, PluginPermissions,
};
pub use registry::{PluginLoadReport, PluginRegistry, PluginSummary};
pub use runtime::{LoadedPlugin, PluginInvocationContext, SandboxBudget};
pub use scrape::{
    ScrapeApplyFields, ScrapeApplyMode, ScrapeApplyRequest, ScrapeApplyResponse,
    ScrapeBatchCandidatesRequest, ScrapeBatchCandidatesResponse, ScrapeBatchPreviewItem,
    ScrapeBatchPreviewRequest, ScrapeBatchPreviewResponse, ScrapeBatchSongSummary,
    ScrapeMetadataItem, ScrapePluginError, ScrapeResolveRequest, ScrapeResolveResponse,
    ScrapeSearchRequest, ScrapeSearchResponse,
};
pub use store::{EffectivePluginConfig, PluginPersistedState, PluginStore};

#[cfg(test)]
mod tests;
