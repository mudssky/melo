use axum::body::Body;
use axum::http::{Method, Request, header};
use tower::ServiceExt;

use crate::api::response::ApiResponse;
use crate::api::system::{DaemonStatusResponse, HealthResponse};
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::playback_runtime::ClientBootstrapSnapshot;
use crate::core::model::player::PlayerSnapshot;
use crate::core::model::track_content::TrackContentSnapshot;
use crate::domain::open::service::OpenResponse;

const DAEMON_PROBE_TIMEOUT_MS: u64 = 500;
const IN_PROCESS_MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

/// 命令行客户端与内置 MCP 对 daemon HTTP API 的统一封装。
#[derive(Clone)]
pub struct ApiClient {
    client: reqwest::Client,
    base_url: String,
    /// 可选 Bearer token（来自 MELO_API_TOKEN）。
    api_token: Option<String>,
    /// 可选进程内 Axum API 路由（供 daemon 内置 HTTP `/mcp` 零网络直调，跳过外层已验证的鉴权中间件）。
    in_process_router: Option<axum::Router>,
}

impl ApiClient {
    /// 创建新的 API 客户端（未显式设置 `MELO_API_TOKEN` 时，仅当 `base_url` 与本机已注册 daemon 一致时自动复用 `0600` 凭据）。
    ///
    /// # 参数
    /// - `base_url`：daemon 基础地址
    ///
    /// # 返回
    /// - `Self`：客户端实例
    pub fn new(base_url: String) -> Self {
        let token = resolve_client_token(&base_url);
        Self::new_with_token(base_url, token)
    }

    /// 使用显式凭据创建新的 API 客户端（无短探测超时，适合常规读写与长耗时维护命令）。
    pub fn new_with_token(base_url: String, api_token: Option<String>) -> Self {
        Self {
            client: build_client(None),
            base_url,
            api_token,
            in_process_router: None,
        }
    }

    /// 创建用于 daemon 探测的短超时客户端（500ms 超时，仅用于 `/api/health` 与状态探活）。
    ///
    /// # 参数
    /// - `base_url`：daemon 基础地址
    ///
    /// # 返回
    /// - `Self`：带短超时保护的客户端实例
    pub fn new_probe(base_url: String) -> Self {
        let token = resolve_client_token(&base_url);
        Self::new_probe_with_token(base_url, token)
    }

    /// 使用显式凭据创建用于 daemon 探活的短超时客户端（500ms）。
    pub fn new_probe_with_token(base_url: String, api_token: Option<String>) -> Self {
        Self {
            client: build_client(Some(std::time::Duration::from_millis(
                DAEMON_PROBE_TIMEOUT_MS,
            ))),
            base_url,
            api_token,
            in_process_router: None,
        }
    }

    /// 创建进程内直调客户端（供 daemon 内置 `/mcp` 端点复用全部 MCP 工具而不依赖回环端口）。
    ///
    /// # 参数
    /// - `router`：已完成状态绑定的内部 API `Router`
    ///
    /// # 返回值
    /// - `Self`：进程内直调客户端实例
    pub fn in_process(router: axum::Router) -> Self {
        Self {
            client: build_client(None),
            base_url: "http://in-process.melo".to_string(),
            api_token: None,
            in_process_router: Some(router),
        }
    }

    /// 从环境变量、daemon 注册文件和默认配置中发现客户端目标。
    ///
    /// # 参数
    /// - `settings`：当前配置
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：发现后的客户端实例
    pub async fn from_discovery(
        settings: &crate::core::config::settings::Settings,
    ) -> MeloResult<Self> {
        let base_url = crate::daemon::process::resolve_base_url(settings).await?;
        Ok(Self::new(base_url))
    }

    /// 返回客户端当前绑定的基础 URL。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&str`：基础 URL
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// 在请求上附加 Authorization Bearer（若配置了 token）。
    ///
    /// # 参数
    /// - `request`：原始请求构造器
    ///
    /// # 返回值
    /// - `reqwest::RequestBuilder`：可能带鉴权头的请求
    fn with_auth(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.api_token {
            Some(token) => request.header("Authorization", format!("Bearer {token}")),
            None => request,
        }
    }

    /// 发送请求并统一解包 API 响应壳（自动适配远端 HTTP 与进程内路由）。
    ///
    /// # 参数
    /// - `method`：HTTP 方法
    /// - `path`：以 `/` 开头的相对路径（可含 query）
    /// - `body`：可选 JSON 请求体
    ///
    /// # 返回值
    /// - `MeloResult<T>`：解包后的业务数据
    async fn request_and_decode<T>(
        &self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        if let Some(router) = &self.in_process_router {
            let (status, bytes) = self.send_in_process(router, method, path, body).await?;
            return Self::decode_api_bytes(status, &bytes);
        }
        let req = self.build_reqwest(method, path, body);
        self.send_and_decode(req).await
    }

    /// 发送请求并验证空数据成功响应（自动适配远端 HTTP 与进程内路由）。
    ///
    /// # 参数
    /// - `method`：HTTP 方法
    /// - `path`：以 `/` 开头的相对路径（可含 query）
    /// - `body`：可选 JSON 请求体
    ///
    /// # 返回值
    /// - `MeloResult<()>`：调用结果
    async fn request_and_decode_empty(
        &self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> MeloResult<()> {
        if let Some(router) = &self.in_process_router {
            let (status, bytes) = self.send_in_process(router, method, path, body).await?;
            return Self::decode_api_empty_bytes(status, &bytes);
        }
        let req = self.build_reqwest(method, path, body);
        self.send_and_decode_empty(req).await
    }

    /// 构造远端 `reqwest::RequestBuilder`。
    fn build_reqwest(
        &self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> reqwest::RequestBuilder {
        let url = format!("{}{}", self.base_url, path);
        let req_method =
            reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::GET);
        let builder = self.client.request(req_method, url);
        match body {
            Some(payload) => builder.json(payload),
            None => builder,
        }
    }

    /// 通过 `tower::ServiceExt::oneshot` 在进程内直调 daemon 内部 API 路由。
    async fn send_in_process(
        &self,
        router: &axum::Router,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> MeloResult<(u16, Vec<u8>)> {
        let mut builder = Request::builder().method(method).uri(path);
        let payload = if let Some(json_body) = body {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            let bytes = serde_json::to_vec(json_body)
                .map_err(|err| MeloError::Message(format!("error encoding request body: {err}")))?;
            Body::from(bytes)
        } else {
            Body::empty()
        };
        let request = builder.body(payload).map_err(|err| {
            MeloError::Message(format!("error building in-process request: {err}"))
        })?;
        let response = router.clone().oneshot(request).await.map_err(|err| {
            MeloError::Message(format!("error dispatching in-process request: {err}"))
        })?;
        let status = response.status().as_u16();
        let bytes = axum::body::to_bytes(response.into_body(), IN_PROCESS_MAX_RESPONSE_BYTES)
            .await
            .map_err(|err| {
                MeloError::Message(format!(
                    "error reading in-process response body (HTTP {status}): {err}"
                ))
            })?;
        Ok((status, bytes.to_vec()))
    }

    /// 发送原始二进制字节体并解包 JSON API 响应（支持进程内与远端模式，供音频片段上传识曲使用）。
    ///
    /// # 参数
    /// - `path`：以 `/` 开头的相对路径（可含 query）
    /// - `content_type`：请求头 `Content-Type`（如 `application/octet-stream`）
    /// - `bytes`：原始二进制请求体
    ///
    /// # 返回值
    /// - `MeloResult<T>`：解包后的业务数据
    pub async fn post_bytes_data<T>(
        &self,
        path: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        if let Some(router) = &self.in_process_router {
            let request = Request::builder()
                .method(Method::POST)
                .uri(path)
                .header(header::CONTENT_TYPE, content_type)
                .body(Body::from(bytes))
                .map_err(|err| {
                    MeloError::Message(format!("error building in-process binary request: {err}"))
                })?;
            let response = router.clone().oneshot(request).await.map_err(|err| {
                MeloError::Message(format!(
                    "error dispatching in-process binary request: {err}"
                ))
            })?;
            let status = response.status().as_u16();
            let resp_bytes =
                axum::body::to_bytes(response.into_body(), IN_PROCESS_MAX_RESPONSE_BYTES)
                    .await
                    .map_err(|err| {
                        MeloError::Message(format!(
                            "error reading in-process response body (HTTP {status}): {err}"
                        ))
                    })?;
            return Self::decode_api_bytes(status, &resp_bytes);
        }
        let url = format!("{}{}", self.base_url, path);
        let req = self
            .client
            .post(url)
            .header(header::CONTENT_TYPE, content_type)
            .body(bytes);
        self.send_and_decode(req).await
    }

    /// 从原始响应字节解包统一 `ApiResponse` envelope。
    fn decode_api_bytes_for<T>(target: Option<&str>, status: u16, bytes: &[u8]) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        let envelope: ApiResponse<T> = serde_json::from_slice(bytes)
            .map_err(|err| format_decode_error(target, status, bytes, &err))?;

        if envelope.code != 0 {
            return Err(MeloError::Message(format!(
                "api_error:{}:{}",
                envelope.code, envelope.msg
            )));
        }

        envelope
            .data
            .ok_or_else(|| MeloError::Message(format!("api_error:missing_data:status={status}")))
    }

    fn decode_api_bytes<T>(status: u16, bytes: &[u8]) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        Self::decode_api_bytes_for(None, status, bytes)
    }

    /// 从原始响应字节验证空数据成功响应。
    fn decode_api_empty_bytes_for(
        target: Option<&str>,
        status: u16,
        bytes: &[u8],
    ) -> MeloResult<()> {
        let envelope: ApiResponse<serde_json::Value> = serde_json::from_slice(bytes)
            .map_err(|err| format_decode_error(target, status, bytes, &err))?;

        if envelope.code != 0 {
            return Err(MeloError::Message(format!(
                "api_error:{}:{}",
                envelope.code, envelope.msg
            )));
        }

        Ok(())
    }

    fn decode_api_empty_bytes(status: u16, bytes: &[u8]) -> MeloResult<()> {
        Self::decode_api_empty_bytes_for(None, status, bytes)
    }

    /// 发送请求并统一解包 API 响应壳。
    ///
    /// # 参数
    /// - `request`：已配置好的请求构造器
    ///
    /// # 返回值
    /// - `MeloResult<T>`：解包后的业务数据
    async fn send_and_decode<T>(&self, request: reqwest::RequestBuilder) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        let response = self
            .with_auth(request)
            .send()
            .await
            .map_err(|err| MeloError::Message(format!("error sending request: {err}")))?;
        Self::decode_api_response(response).await
    }

    /// 解包统一 `ApiResponse` envelope（library/playlist 等 CLI 路径共用）。
    ///
    /// # 参数
    /// - `response`：HTTP 响应
    ///
    /// # 返回值
    /// - `MeloResult<T>`：业务数据；失败时保留 `api_error:{code}:{msg}` 形态
    pub async fn decode_api_response<T>(response: reqwest::Response) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        let url = response.url().to_string();
        let status = response.status().as_u16();
        let bytes = response.bytes().await.map_err(|err| {
            MeloError::Message(format!(
                "error decoding response body from {url} (HTTP {status}): {err}"
            ))
        })?;
        Self::decode_api_bytes_for(Some(&url), status, &bytes)
    }

    /// 发送请求并验证空数据成功响应。
    ///
    /// # 参数
    /// - `request`：已配置好的请求构造器
    ///
    /// # 返回值
    /// - `MeloResult<()>`：调用结果
    async fn send_and_decode_empty(&self, request: reqwest::RequestBuilder) -> MeloResult<()> {
        let response = self
            .with_auth(request)
            .send()
            .await
            .map_err(|err| MeloError::Message(format!("error sending request: {err}")))?;
        let url = response.url().to_string();
        let status = response.status().as_u16();
        let bytes = response.bytes().await.map_err(|err| {
            MeloError::Message(format!(
                "error decoding response body from {url} (HTTP {status}): {err}"
            ))
        })?;
        Self::decode_api_empty_bytes_for(Some(&url), status, &bytes)
    }

    /// GET 相对路径并解包为任意业务类型。
    ///
    /// # 参数
    /// - `path`：以 `/` 开头的 API 路径（可含 query）
    ///
    /// # 返回值
    /// - `MeloResult<T>`：业务数据
    pub async fn get_json<T>(&self, path: &str) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        self.request_and_decode(Method::GET, path, None).await
    }

    /// POST JSON 并解包为任意业务类型。
    ///
    /// # 参数
    /// - `path`：API 路径
    /// - `body`：JSON 请求体
    ///
    /// # 返回值
    /// - `MeloResult<T>`：业务数据
    pub async fn post_json_data<T>(&self, path: &str, body: serde_json::Value) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        self.request_and_decode(Method::POST, path, Some(&body))
            .await
    }

    /// POST 无体并解包为任意业务类型。
    ///
    /// # 参数
    /// - `path`：API 路径
    ///
    /// # 返回值
    /// - `MeloResult<T>`：业务数据
    pub async fn post_json_typed<T>(&self, path: &str) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        self.request_and_decode(Method::POST, path, None).await
    }

    /// PATCH JSON 并解包为任意业务类型。
    ///
    /// # 参数
    /// - `path`：API 路径
    /// - `body`：JSON 请求体
    ///
    /// # 返回值
    /// - `MeloResult<T>`：业务数据
    pub async fn patch_json_data<T>(&self, path: &str, body: serde_json::Value) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        self.request_and_decode(Method::PATCH, path, Some(&body))
            .await
    }

    /// PUT JSON 请求并解包为任意业务类型。
    ///
    /// # 参数
    /// - `path`：API 路径
    /// - `body`：JSON 请求体
    ///
    /// # 返回值
    /// - `MeloResult<T>`：业务数据
    pub async fn put_json_data<T>(&self, path: &str, body: serde_json::Value) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        self.request_and_decode(Method::PUT, path, Some(&body))
            .await
    }

    /// DELETE 请求并解包为任意业务类型。
    ///
    /// # 参数
    /// - `path`：API 路径
    ///
    /// # 返回值
    /// - `MeloResult<T>`：业务数据
    pub async fn delete_json<T>(&self, path: &str) -> MeloResult<T>
    where
        T: serde::de::DeserializeOwned,
    {
        self.request_and_decode(Method::DELETE, path, None).await
    }

    /// 获取播放器状态快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回
    /// - `MeloResult<PlayerSnapshot>`：状态快照
    pub async fn status(&self) -> MeloResult<PlayerSnapshot> {
        self.get_json("/api/player/status").await
    }

    /// 检查 daemon 健康状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回
    /// - `MeloResult<()>`：健康时返回 `Ok(())`
    pub async fn health(&self) -> MeloResult<()> {
        self.request_and_decode_empty(Method::GET, "/api/system/health", None)
            .await
    }

    /// 读取 daemon 健康响应。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<HealthResponse>`：健康响应
    pub async fn health_status(&self) -> MeloResult<HealthResponse> {
        self.get_json("/api/system/health").await
    }

    /// 读取 daemon 系统状态响应。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<DaemonStatusResponse>`：系统状态响应
    pub async fn daemon_status(&self) -> MeloResult<DaemonStatusResponse> {
        self.get_json("/api/system/status").await
    }

    /// 请求 daemon 直接打开一个目标。
    ///
    /// # 参数
    /// - `target`：目标路径
    /// - `mode`：触发模式
    ///
    /// # 返回
    /// - `MeloResult<OpenResponse>`：打开结果
    pub async fn open_target(&self, target: String, mode: &str) -> MeloResult<OpenResponse> {
        self.post_json_data(
            "/api/open",
            serde_json::json!({ "target": target, "mode": mode }),
        )
        .await
    }

    /// 获取 TUI 首页聚合快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<crate::core::model::tui::TuiSnapshot>`：TUI 首页快照
    pub async fn tui_home(&self) -> MeloResult<crate::core::model::tui::TuiSnapshot> {
        self.get_json("/api/tui/home").await
    }

    /// 获取新客户端初始化所需的 bootstrap 快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<ClientBootstrapSnapshot>`：bootstrap 快照
    pub async fn bootstrap(&self) -> MeloResult<ClientBootstrapSnapshot> {
        self.get_json("/api/bootstrap").await
    }

    /// 读取当前 runtime task（单槽）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Option<crate::core::model::runtime_task::RuntimeTaskSnapshot>>`：当前任务
    pub async fn tasks_current(
        &self,
    ) -> MeloResult<Option<crate::core::model::runtime_task::RuntimeTaskSnapshot>> {
        let response: crate::api::tasks::TasksCurrentResponse =
            self.get_json("/api/tasks/current").await?;
        Ok(response.task)
    }

    /// 预览指定歌单。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回值
    /// - `MeloResult<crate::api::playlist::PlaylistPreviewResponse>`：歌单预览结果
    pub async fn playlist_preview(
        &self,
        name: &str,
    ) -> MeloResult<crate::api::playlist::PlaylistPreviewResponse> {
        let mut url = reqwest::Url::parse("http://localhost/api/playlists/preview")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        url.query_pairs_mut().append_pair("name", name);
        let path = format!("{}?{}", url.path(), url.query().unwrap_or_default());
        self.get_json(&path).await
    }

    /// 播放指定歌单，并从给定索引起播。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `start_index`：起播索引
    ///
    /// # 返回值
    /// - `MeloResult<crate::core::model::tui::TuiSnapshot>`：新的 TUI 聚合快照
    pub async fn playlist_play(
        &self,
        name: &str,
        start_index: usize,
    ) -> MeloResult<crate::core::model::tui::TuiSnapshot> {
        self.post_json_data(
            "/api/playlists/play",
            serde_json::json!({ "name": name, "start_index": start_index }),
        )
        .await
    }

    /// 轻量提交指定歌单的播放命令。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `start_index`：起播索引
    ///
    /// # 返回值
    /// - `MeloResult<crate::api::playlist::PlaylistPlayCommandResponse>`：轻量命令响应
    pub async fn playlist_play_command(
        &self,
        name: &str,
        start_index: usize,
    ) -> MeloResult<crate::api::playlist::PlaylistPlayCommandResponse> {
        self.post_json_data(
            "/api/playlists/play-command",
            serde_json::json!({ "name": name, "start_index": start_index }),
        )
        .await
    }

    /// 读取指定歌曲的低频内容快照。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<TrackContentSnapshot>`：曲目内容快照
    pub async fn track_content(&self, song_id: i64) -> MeloResult<TrackContentSnapshot> {
        self.get_json(&format!("/api/tracks/content?song_id={song_id}"))
            .await
    }

    /// 发送一个无请求体的 POST 命令。
    ///
    /// # 参数
    /// - `path`：API 路径
    ///
    /// # 返回
    /// - `MeloResult<()>`：调用结果
    pub async fn post_no_body(&self, path: &str) -> MeloResult<()> {
        self.request_and_decode_empty(Method::POST, path, None)
            .await
    }

    /// 发送一个无请求体的 POST 命令，并读取播放器快照。
    ///
    /// # 参数
    /// - `path`：API 路径
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：接口返回的最新快照
    pub async fn post_json(&self, path: &str) -> MeloResult<PlayerSnapshot> {
        self.post_json_typed(path).await
    }

    /// 发送带 JSON 请求体的 POST 命令，并读取播放器快照。
    ///
    /// # 参数
    /// - `path`：API 路径
    /// - `body`：JSON 请求体
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：接口返回的最新快照
    pub async fn post_json_with_body(
        &self,
        path: &str,
        body: serde_json::Value,
    ) -> MeloResult<PlayerSnapshot> {
        self.post_json_data(path, body).await
    }

    /// 获取当前队列快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：当前快照
    pub async fn queue_show(&self) -> MeloResult<PlayerSnapshot> {
        self.status().await
    }

    /// 清空远端队列。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn queue_clear(&self) -> MeloResult<PlayerSnapshot> {
        self.post_json("/api/queue/clear").await
    }

    /// 选择远端队列中的某一项并播放。
    ///
    /// # 参数
    /// - `index`：目标索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn queue_play_index(&self, index: usize) -> MeloResult<PlayerSnapshot> {
        self.post_json_with_body("/api/queue/play", serde_json::json!({ "index": index }))
            .await
    }

    /// 选择远端队列索引但不启动服务器出声（Web local / Agent 用）。
    ///
    /// # 参数
    /// - `index`：目标索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照（current 已更新）
    pub async fn queue_select(&self, index: usize) -> MeloResult<PlayerSnapshot> {
        self.post_json_with_body("/api/queue/select", serde_json::json!({ "index": index }))
            .await
    }

    /// 切到下一首但不启动服务器出声。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn skip_next(&self) -> MeloResult<PlayerSnapshot> {
        self.post_json("/api/player/skip-next").await
    }

    /// 切到上一首但不启动服务器出声。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn skip_prev(&self) -> MeloResult<PlayerSnapshot> {
        self.post_json("/api/player/skip-prev").await
    }

    /// 删除远端队列中的某一项。
    ///
    /// # 参数
    /// - `index`：待删除索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn queue_remove(&self, index: usize) -> MeloResult<PlayerSnapshot> {
        self.post_json_with_body("/api/queue/remove", serde_json::json!({ "index": index }))
            .await
    }

    /// 移动远端队列中的某一项。
    ///
    /// # 参数
    /// - `from`：源索引
    /// - `to`：目标索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn queue_move(&self, from: usize, to: usize) -> MeloResult<PlayerSnapshot> {
        self.post_json_with_body(
            "/api/queue/move",
            serde_json::json!({ "from": from, "to": to }),
        )
        .await
    }

    /// 设置播放器音量。
    ///
    /// # 参数
    /// - `value`：目标音量百分比
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn player_volume(&self, value: u8) -> MeloResult<PlayerSnapshot> {
        self.post_json_with_body(
            "/api/player/volume",
            serde_json::json!({ "volume_percent": value }),
        )
        .await
    }

    /// 将播放器切换到静音状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn player_mute(&self) -> MeloResult<PlayerSnapshot> {
        self.post_json("/api/player/mute").await
    }

    /// 取消播放器静音。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn player_unmute(&self) -> MeloResult<PlayerSnapshot> {
        self.post_json("/api/player/unmute").await
    }

    /// 读取播放器模式快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn player_mode_show(&self) -> MeloResult<PlayerSnapshot> {
        self.status().await
    }

    /// 设置播放器循环模式。
    ///
    /// # 参数
    /// - `mode`：目标循环模式
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn player_mode_repeat(&self, mode: &str) -> MeloResult<PlayerSnapshot> {
        self.post_json_with_body(
            "/api/player/mode",
            serde_json::json!({ "repeat_mode": mode }),
        )
        .await
    }

    /// 设置播放器随机播放开关。
    ///
    /// # 参数
    /// - `enabled`：目标随机播放状态
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn player_mode_shuffle(&self, enabled: bool) -> MeloResult<PlayerSnapshot> {
        self.post_json_with_body(
            "/api/player/mode",
            serde_json::json!({ "shuffle_enabled": enabled }),
        )
        .await
    }
}

/// 根据可选超时构建 reqwest 客户端。
///
/// # 参数
/// - `timeout`：可选的请求超时；为 `None` 时表示使用 reqwest 默认行为
///
/// # 返回值
/// - `reqwest::Client`：构建好的 HTTP 客户端
fn build_client(timeout: Option<std::time::Duration>) -> reqwest::Client {
    let mut builder = reqwest::Client::builder();
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }

    builder.build().unwrap_or_else(|_| reqwest::Client::new())
}

/// 解析客户端应使用的 Bearer token：优先 `MELO_API_TOKEN`，否则仅在 `base_url` 命中本机已注册 daemon 时复用 `0600` 凭据。
fn resolve_client_token(base_url: &str) -> Option<String> {
    api_token_from_env()
        .or_else(|| crate::daemon::registry::resolve_registered_token_for_base_url(base_url))
}

fn format_decode_error(
    target: Option<&str>,
    status: u16,
    bytes: &[u8],
    err: &serde_json::Error,
) -> MeloError {
    let target_label = target.map(|url| format!(" at {url}")).unwrap_or_default();
    if status == 404 && bytes.trim_ascii().is_empty() {
        return MeloError::Message(format!(
            "endpoint not found (HTTP 404){target_label}; target daemon may be an older version or another instance (run `melo daemon status` or check `MELO_BASE_URL`)"
        ));
    }
    if status == 401 {
        return MeloError::Message(format!(
            "unauthorized (HTTP 401){target_label}; check `MELO_API_TOKEN` or restart the local daemon to refresh its 0600 registration"
        ));
    }
    MeloError::Message(format!(
        "error decoding response body{target_label} (HTTP {status}): {err}"
    ))
}

/// 从环境变量读取可选 API token。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Option<String>`：非空 `MELO_API_TOKEN` 时返回 Some
pub(crate) fn api_token_from_env() -> Option<String> {
    std::env::var("MELO_API_TOKEN")
        .ok()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
}
