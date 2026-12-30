use serde::Serialize;

/// 工具危险等级（Agent / skill 路由用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DangerLevel {
    /// 只读或无害控制。
    Safe,
    /// 会改动队列/库/歌单等可变状态。
    Mutates,
    /// 维护/诊断旁路（如 db query）。
    Maintenance,
    /// 破坏性操作（删除、清空等）。
    Destructive,
}

/// 单个参数描述（简化 schema，非完整 JSON Schema）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ArgSpec {
    /// 参数名。
    pub name: String,
    /// 简化类型标签：string / i64 / usize / bool / path / …
    #[serde(rename = "type")]
    pub type_name: String,
    /// 是否必填。
    pub required: bool,
    /// 可选说明。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

impl ArgSpec {
    /// 构造参数描述。
    ///
    /// # 参数
    /// - `name`：参数名
    /// - `type_name`：类型标签
    /// - `required`：是否必填
    ///
    /// # 返回值
    /// - `Self`
    pub fn new(name: impl Into<String>, type_name: impl Into<String>, required: bool) -> Self {
        Self {
            name: name.into(),
            type_name: type_name.into(),
            required,
            summary: None,
        }
    }

    /// 附加摘要说明。
    ///
    /// # 参数
    /// - `self`：当前参数
    /// - `summary`：说明文本
    ///
    /// # 返回值
    /// - `Self`
    pub fn with_summary(mut self, summary: impl Into<String>) -> Self {
        self.summary = Some(summary.into());
        self
    }
}

/// 单条 CLI/MCP 可发现工具描述。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ToolSpec {
    /// 稳定工具名（点分路径，MCP 同构）。
    pub name: String,
    /// 人类可读 CLI 调用示例。
    pub cli: String,
    /// 一句话摘要。
    pub summary: String,
    /// 参数列表。
    pub args: Vec<ArgSpec>,
    /// 对应 OpenAPI 路径；本地/旁路命令为空。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub openapi_path: Option<String>,
    /// HTTP 方法；无 API 时为空。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_method: Option<String>,
    /// 是否需要 daemon。
    pub needs_daemon: bool,
    /// 是否改写播放队列结构/内容。
    pub mutates_queue: bool,
    /// 是否会启动服务器侧出声。
    pub starts_server_audio: bool,
    /// 其它副作用标签。
    pub side_effects: Vec<String>,
    /// 危险等级。
    pub danger_level: DangerLevel,
    /// 是否仅本地（不经 HTTP）。
    pub local_only: bool,
}

/// 成功输出顶层 envelope。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ToolsCatalog {
    /// 恒为 true。
    pub ok: bool,
    /// 工具表。
    pub tools: Vec<ToolSpec>,
    /// catalog schema 版本。
    pub version: u32,
}

/// catalog schema 版本号。
pub const TOOLS_CATALOG_VERSION: u32 = 1;

/// 返回完整工具目录（静态表，MCP 必须读此模块而非复制）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `ToolsCatalog`：可直接 `emit_success` 的载荷
pub fn list_tools_catalog() -> ToolsCatalog {
    ToolsCatalog {
        ok: true,
        tools: all_tools(),
        version: TOOLS_CATALOG_VERSION,
    }
}

/// 返回全部 ToolSpec（主路径一期集 + A1 预留注释位）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`：工具列表
pub fn all_tools() -> Vec<ToolSpec> {
    let mut tools = Vec::with_capacity(72);
    tools.extend(playback_tools());
    tools.extend(session_content_tools());
    tools.extend(queue_tools());
    tools.extend(player_tools());
    tools.extend(library_tools());
    tools.extend(playlist_tools());
    tools.extend(daemon_tools());
    tools.extend(db_tools());
    tools.extend(runtime_task_tools());
    tools.extend(watch_tools());
    tools.extend(meta_tools());
    tools
}

/// 构造基础 ToolSpec。
///
/// # 参数
/// - `name`：稳定名
/// - `cli`：CLI 示例
/// - `summary`：摘要
///
/// # 返回值
/// - `ToolSpec`：默认 safe / 无 API / 无副作用
fn tool(name: &str, cli: &str, summary: &str) -> ToolSpec {
    ToolSpec {
        name: name.to_string(),
        cli: cli.to_string(),
        summary: summary.to_string(),
        args: Vec::new(),
        openapi_path: None,
        http_method: None,
        needs_daemon: false,
        mutates_queue: false,
        starts_server_audio: false,
        side_effects: Vec::new(),
        danger_level: DangerLevel::Safe,
        local_only: false,
    }
}

/// 播放控制主路径。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn playback_tools() -> Vec<ToolSpec> {
    vec![
        {
            let mut t = tool(
                "status",
                "melo status",
                "Fetch current player snapshot and docs URL",
            );
            t.openapi_path = Some("/api/player/status".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool("play", "melo play", "Start or resume server-side playback");
            t.openapi_path = Some("/api/player/play".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.starts_server_audio = true;
            t.side_effects = vec!["updates_current".into(), "starts_server_audio".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool("pause", "melo pause", "Pause server-side playback");
            t.openapi_path = Some("/api/player/pause".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.side_effects = vec!["updates_playback_state".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "toggle",
                "melo toggle",
                "Toggle play/pause on the daemon player",
            );
            t.openapi_path = Some("/api/player/toggle".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.starts_server_audio = true;
            t.side_effects = vec!["updates_playback_state".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "next",
                "melo next",
                "Skip to next queue item and start server audio",
            );
            t.openapi_path = Some("/api/player/next".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.starts_server_audio = true;
            t.side_effects = vec!["updates_current".into(), "starts_server_audio".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "prev",
                "melo prev",
                "Return to previous queue item and start server audio",
            );
            t.openapi_path = Some("/api/player/prev".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.starts_server_audio = true;
            t.side_effects = vec!["updates_current".into(), "starts_server_audio".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool("stop", "melo stop", "Stop the active playback session");
            t.openapi_path = Some("/api/player/stop".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.side_effects = vec!["updates_playback_state".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
    ]
}

/// 会话 bootstrap 与曲目内容只读面。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn session_content_tools() -> Vec<ToolSpec> {
    vec![
        {
            let mut t = tool(
                "bootstrap",
                "melo bootstrap",
                "Fetch client bootstrap snapshot for session restore (runtime + default mode)",
            );
            t.openapi_path = Some("/api/bootstrap".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t.starts_server_audio = false;
            t.side_effects = vec!["read_only_session_snapshot".into()];
            t
        },
        {
            let mut t = tool(
                "track.content",
                "melo track content --song-id <id>",
                "Fetch track lyrics/artwork content snapshot by song id",
            );
            t.args = vec![ArgSpec::new("song_id", "i64", true).with_summary("library song id")];
            t.openapi_path = Some("/api/tracks/content".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t.starts_server_audio = false;
            t.side_effects = vec!["read_only_track_content".into()];
            t
        },
    ]
}

/// 队列相关工具。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn queue_tools() -> Vec<ToolSpec> {
    vec![
        {
            let mut t = tool(
                "queue.add",
                "melo queue add <song_ids...>",
                "Append library songs to the end of the queue",
            );
            t.args = vec![
                ArgSpec::new("song_ids", "i64[]", true)
                    .with_summary("one or more library song ids"),
            ];
            t.openapi_path = Some("/api/queue/add".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.mutates_queue = true;
            t.side_effects = vec!["appends_queue_items".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "queue.show",
                "melo queue show",
                "Print the current queue snapshot",
            );
            // queue show 复用 player status / queue 视图
            t.openapi_path = Some("/api/player/status".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "queue.remove",
                "melo queue remove <index>",
                "Remove a queue item by index",
            );
            t.args = vec![ArgSpec::new("index", "usize", true)];
            t.openapi_path = Some("/api/queue/remove".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.mutates_queue = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "queue.move",
                "melo queue move <from> <to>",
                "Move a queue item to a new index",
            );
            t.args = vec![
                ArgSpec::new("from", "usize", true),
                ArgSpec::new("to", "usize", true),
            ];
            t.openapi_path = Some("/api/queue/move".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.mutates_queue = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool("queue.clear", "melo queue clear", "Clear the entire queue");
            t.openapi_path = Some("/api/queue/clear".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.mutates_queue = true;
            t.danger_level = DangerLevel::Destructive;
            t.side_effects = vec!["clears_queue".into()];
            t
        },
        {
            let mut t = tool(
                "queue.play",
                "melo queue play <index>",
                "Play a queue item by index (starts server audio)",
            );
            t.args = vec![ArgSpec::new("index", "usize", true)];
            t.openapi_path = Some("/api/queue/play".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.starts_server_audio = true;
            t.side_effects = vec!["updates_current".into(), "starts_server_audio".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        // A1 playback-semantic-parity：CLI 绑定落地后保持本行；API 已存在。
        {
            let mut t = tool(
                "queue.select",
                "melo queue select <index>",
                "Select queue index without starting server audio",
            );
            t.args = vec![ArgSpec::new("index", "usize", true)];
            t.openapi_path = Some("/api/queue/select".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.mutates_queue = false;
            t.starts_server_audio = false;
            t.side_effects = vec!["updates_current_index".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
    ]
}

/// 播放器高级控制。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn player_tools() -> Vec<ToolSpec> {
    vec![
        {
            let mut t = tool(
                "player.volume",
                "melo player volume <value>",
                "Set player volume percentage",
            );
            t.args = vec![ArgSpec::new("value", "u8", true).with_summary("0-100")];
            t.openapi_path = Some("/api/player/volume".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool("player.mute", "melo player mute", "Mute the player");
            t.openapi_path = Some("/api/player/mute".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool("player.unmute", "melo player unmute", "Unmute the player");
            t.openapi_path = Some("/api/player/unmute".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "player.seek",
                "melo player seek <target>",
                "Seek to absolute seconds or relative offset (+5s/-10s)",
            );
            t.args = vec![ArgSpec::new("target", "string", true)];
            t.openapi_path = Some("/api/player/seek".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "player.mode.show",
                "melo player mode show",
                "Print repeat/shuffle mode snapshot",
            );
            t.openapi_path = Some("/api/player/status".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "player.mode.repeat",
                "melo player mode repeat <mode>",
                "Set repeat mode to off/one/all",
            );
            t.args = vec![ArgSpec::new("mode", "string", true)];
            t.openapi_path = Some("/api/player/mode".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "player.mode.shuffle",
                "melo player mode shuffle <enabled>",
                "Enable or disable shuffle (true/false)",
            );
            t.args = vec![ArgSpec::new("enabled", "bool", true)];
            t.openapi_path = Some("/api/player/mode".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "player.skip_next",
                "melo player skip-next",
                "Skip to next without starting server audio",
            );
            t.openapi_path = Some("/api/player/skip-next".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.starts_server_audio = false;
            t.side_effects = vec!["updates_current_index".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "player.skip_prev",
                "melo player skip-prev",
                "Skip to previous without starting server audio",
            );
            t.openapi_path = Some("/api/player/skip-prev".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.starts_server_audio = false;
            t.side_effects = vec!["updates_current_index".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
    ]
}

/// 媒体库工具。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn library_tools() -> Vec<ToolSpec> {
    vec![
        {
            let mut t = tool(
                "library.scan",
                "melo library scan <path>",
                "Scan a directory into the library",
            );
            t.args = vec![ArgSpec::new("path", "path", true)];
            t.openapi_path = Some("/api/library/scan".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.side_effects = vec!["writes_library_db".into(), "may_spawn_scan_task".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "library.list",
                "melo library list [--limit N] [--offset N]",
                "List library songs with optional pagination",
            );
            t.args = vec![
                ArgSpec::new("limit", "u32", false),
                ArgSpec::new("offset", "u32", false),
            ];
            t.openapi_path = Some("/api/library/songs".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "library.search",
                "melo library search <query>",
                "Search library songs by text query",
            );
            t.args = vec![ArgSpec::new("query", "string", true)];
            t.openapi_path = Some("/api/library/search".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "library.show",
                "melo library show <id>",
                "Show library song detail by id",
            );
            t.args = vec![ArgSpec::new("id", "i64", true)];
            t.openapi_path = Some("/api/library/songs/{id}".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "library.stats",
                "melo library stats",
                "Print library aggregate stats",
            );
            t.openapi_path = Some("/api/library/stats".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "library.sidecars.scan",
                "melo library sidecars scan [--root-id N] [--limit N]",
                "Scan tracks that have external sidecar covers or lyrics pending embed",
            );
            t.args = vec![
                ArgSpec::new("root_id", "i64", false),
                ArgSpec::new("limit", "usize", false),
            ];
            t.openapi_path = Some("/api/library/sidecars/scan".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "library.sidecars.pack",
                "melo library sidecars pack [--root-id N] [--song-id N...] [--dry-run] [--after keep|trash]",
                "Atomically pack external sidecar covers and lyrics into audio files",
            );
            t.args = vec![
                ArgSpec::new("root_id", "i64", false),
                ArgSpec::new("song_id", "i64[]", false),
                ArgSpec::new("dry_run", "bool", false),
                ArgSpec::new("after", "string", false)
                    .with_summary("keep (default) | trash (move packed sidecars to OS trash)"),
                ArgSpec::new("no_lyrics", "bool", false),
                ArgSpec::new("no_cover", "bool", false),
                ArgSpec::new("overwrite_embedded", "bool", false),
            ];
            t.openapi_path = Some("/api/library/sidecars/pack".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.side_effects = vec![
                "writes_audio_files".into(),
                "may_trash_sidecars".into(),
                "writes_library_db".into(),
            ];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "library.overlays.list",
                "melo library overlays list",
                "List SQLite local overlays (metadata/cover/lyrics) pending writeback",
            );
            t.openapi_path = Some("/api/storage/overlays".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "library.overlays.writeback",
                "melo library overlays writeback [--song-id N...] [--dry-run] [--no-gc]",
                "Atomically write SQLite local overlays back into audio files",
            );
            t.args = vec![
                ArgSpec::new("song_id", "i64[]", false),
                ArgSpec::new("dry_run", "bool", false),
                ArgSpec::new("no_gc", "bool", false),
            ];
            t.openapi_path = Some("/api/storage/overlays/writeback".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.side_effects = vec!["writes_audio_files".into(), "writes_library_db".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
    ]
}

/// 歌单工具。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn playlist_tools() -> Vec<ToolSpec> {
    vec![
        {
            let mut t = tool(
                "playlist.list",
                "melo playlist list",
                "List static, smart, and visible ephemeral playlists",
            );
            t.openapi_path = Some("/api/playlists".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "playlist.show",
                "melo playlist show <name>",
                "Show playlist detail and song preview",
            );
            t.args = vec![ArgSpec::new("name", "string", true)];
            t.openapi_path = Some("/api/playlists/{name}".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "playlist.create",
                "melo playlist create <name> [--desc TEXT]",
                "Create a static playlist",
            );
            t.args = vec![
                ArgSpec::new("name", "string", true),
                ArgSpec::new("desc", "string", false),
            ];
            t.openapi_path = Some("/api/playlists".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "playlist.delete",
                "melo playlist delete <name>",
                "Delete a static playlist",
            );
            t.args = vec![ArgSpec::new("name", "string", true)];
            t.openapi_path = Some("/api/playlists/{name}".into());
            t.http_method = Some("DELETE".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Destructive;
            t
        },
        {
            let mut t = tool(
                "playlist.rename",
                "melo playlist rename <old> <new>",
                "Rename a static playlist",
            );
            t.args = vec![
                ArgSpec::new("old", "string", true),
                ArgSpec::new("new", "string", true),
            ];
            t.openapi_path = Some("/api/playlists/{name}/rename".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "playlist.add",
                "melo playlist add <name> <song_ids...>",
                "Add songs to a static playlist",
            );
            t.args = vec![
                ArgSpec::new("name", "string", true),
                ArgSpec::new("song_ids", "i64[]", true),
            ];
            t.openapi_path = Some("/api/playlists/{name}/add".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "playlist.remove",
                "melo playlist remove <name> <song_ids...>",
                "Remove songs from a static playlist",
            );
            t.args = vec![
                ArgSpec::new("name", "string", true),
                ArgSpec::new("song_ids", "i64[]", true),
            ];
            t.openapi_path = Some("/api/playlists/{name}/remove".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "playlist.load",
                "melo playlist load <name> [--append|--replace] [--play]",
                "Load a playlist into the playback queue",
            );
            t.args = vec![
                ArgSpec::new("name", "string", true),
                ArgSpec::new("append", "bool", false),
                ArgSpec::new("replace", "bool", false),
                ArgSpec::new("play", "bool", false)
                    .with_summary("when set, starts server audio after load"),
            ];
            t.openapi_path = Some("/api/playlists/{name}/load".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.mutates_queue = true;
            // --play 时出声；catalog 按「可能出声」标注 true，skill 需读 args
            t.starts_server_audio = true;
            t.side_effects = vec!["replaces_or_appends_queue".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool(
                "playlist.preview",
                "melo playlist preview <name>",
                "Preview songs in a playlist",
            );
            t.args = vec![ArgSpec::new("name", "string", true)];
            t.openapi_path = Some("/api/playlists/preview".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t
        },
        {
            let mut t = tool(
                "playlist.sync",
                "melo playlist sync [name]",
                "Sync smart playlists by materializing rule matches",
            );
            t.args = vec![ArgSpec::new("name", "string", false)];
            t.openapi_path = Some("/api/playlists/sync".into());
            t.http_method = Some("POST".into());
            t.needs_daemon = true;
            t.danger_level = DangerLevel::Mutates;
            t
        },
    ]
}

/// Daemon 生命周期子集。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn daemon_tools() -> Vec<ToolSpec> {
    vec![
        {
            let mut t = tool(
                "daemon.status",
                "melo daemon status [--json] [--verbose]",
                "Print daemon registration and process state",
            );
            t.args = vec![
                ArgSpec::new("json", "bool", false),
                ArgSpec::new("verbose", "bool", false),
            ];
            t.local_only = true;
            t
        },
        {
            let mut t = tool(
                "daemon.start",
                "melo daemon start",
                "Start the managed daemon",
            );
            t.local_only = true;
            t.side_effects = vec!["may_spawn_daemon_process".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
        {
            let mut t = tool("daemon.stop", "melo daemon stop", "Stop the managed daemon");
            t.local_only = true;
            t.side_effects = vec!["shuts_down_daemon".into()];
            t.danger_level = DangerLevel::Mutates;
            t
        },
    ]
}

/// 数据库维护旁路。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn db_tools() -> Vec<ToolSpec> {
    vec![{
        let mut t = tool(
            "db.query",
            "melo db query \"<sql>\" [--limit N]",
            "Read-only SELECT against the local SQLite database (maintenance)",
        );
        t.args = vec![
            ArgSpec::new("sql", "string", true).with_summary("single SELECT only"),
            ArgSpec::new("limit", "u32", false),
        ];
        t.needs_daemon = false;
        t.local_only = true;
        t.danger_level = DangerLevel::Maintenance;
        t.side_effects = vec!["reads_sqlite_directly".into()];
        t
    }]
}

/// runtime task show/wait（与 Web/TUI 同源单槽 store）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn runtime_task_tools() -> Vec<ToolSpec> {
    vec![
        {
            let mut t = tool(
                "tasks.show",
                "melo tasks show",
                "Show current runtime task snapshot or null when idle",
            );
            t.openapi_path = Some("/api/tasks/current".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t.starts_server_audio = false;
            t.side_effects = vec!["read_only_runtime_task".into()];
            t
        },
        {
            let mut t = tool(
                "tasks.wait",
                "melo tasks wait [--timeout-ms N] [--interval-ms N] [--task-id ID]",
                "Poll until runtime task completes, fails, clears, or times out (idle default success)",
            );
            t.args = vec![
                ArgSpec::new("timeout_ms", "u64", false),
                ArgSpec::new("interval_ms", "u64", false),
                ArgSpec::new("task_id", "string", false),
            ];
            t.openapi_path = Some("/api/tasks/current".into());
            t.http_method = Some("GET".into());
            t.needs_daemon = true;
            t.starts_server_audio = false;
            t.side_effects = vec!["polls_runtime_task".into()];
            t
        },
    ]
}

/// 长连接事件订阅（NDJSON）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn watch_tools() -> Vec<ToolSpec> {
    vec![{
        let mut t = tool(
            "watch",
            "melo watch [--events library,playlists[,player]] [--max-events N]",
            "Subscribe to daemon WS events and print NDJSON lines (long-running stream)",
        );
        t.args = vec![
            ArgSpec::new("events", "string[]", false).with_summary("library,playlists,player"),
            ArgSpec::new("max_events", "u64", false).with_summary("exit after N events"),
        ];
        t.openapi_path = Some("/api/ws/library".into());
        t.http_method = Some("GET".into());
        t.needs_daemon = true;
        t.starts_server_audio = false;
        t.side_effects = vec!["long_running_stream".into()];
        t
    }]
}

/// 元命令（catalog 自身）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<ToolSpec>`
fn meta_tools() -> Vec<ToolSpec> {
    vec![{
        let mut t = tool(
            "tools",
            "melo tools [--format json]",
            "List machine-readable CLI tools catalog for Agent/MCP",
        );
        t.local_only = true;
        t.side_effects = vec!["none".into()];
        t
    }]
}

/// 按名称查找工具。
///
/// # 参数
/// - `name`：稳定工具名
///
/// # 返回值
/// - `Option<ToolSpec>`：命中项
pub fn find_tool(name: &str) -> Option<ToolSpec> {
    all_tools().into_iter().find(|tool| tool.name == name)
}

#[cfg(test)]
mod tests;
