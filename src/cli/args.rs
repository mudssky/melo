use clap::{Args, Parser, Subcommand, ValueEnum};

/// 顶层全局日志与输出参数。
#[derive(Debug, Clone, Args, Default)]
pub struct GlobalLogArgs {
    /// 启用当前命令的详细日志输出。
    #[arg(long)]
    pub verbose: bool,
    /// 显式覆盖当前 CLI 的日志等级。
    #[arg(long)]
    pub log_level: Option<String>,
    /// 关闭终端输出前缀。
    #[arg(long)]
    pub no_log_prefix: bool,
    /// 显式覆盖当前命令拉起的 daemon 日志等级。
    #[arg(long)]
    pub daemon_log_level: Option<String>,
    /// 输出格式：human | pretty | json（交互终端默认 human，管道/脚本默认 pretty）。
    #[arg(long, value_name = "FORMAT", global = true)]
    pub format: Option<String>,
}

/// Melo 顶层命令行参数。
#[derive(Debug, Parser)]
#[command(
    name = "melo",
    version,
    about = "Daemon-backed local music library manager",
    long_about = "Daemon-backed local music library manager for scanning, organizing, querying, and remotely controlling local playback.",
    after_help = "Examples:\n  melo\n  melo D:/Music\n  melo daemon\n  melo status\n  melo playlist cleanup"
)]
pub struct CliArgs {
    /// 顶层日志参数。
    #[command(flatten)]
    pub logging: GlobalLogArgs,
    /// 顶层子命令。
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// 播放队列相关子命令。
#[derive(Debug, Subcommand)]
pub enum QueueCommand {
    #[command(about = "Append songs to the end of the queue by song id")]
    Add {
        /// 待追加的歌曲 ID 列表。
        song_ids: Vec<i64>,
    },
    #[command(about = "Print the current queue snapshot")]
    Show,
    #[command(about = "Remove a queue item by index")]
    Remove { index: usize },
    #[command(about = "Move a queue item to a new index")]
    Move { from: usize, to: usize },
    #[command(about = "Clear the entire queue")]
    Clear,
    #[command(about = "Play a queue item by index (starts server audio)")]
    Play { index: usize },
    #[command(about = "Select a queue item by index without starting server audio")]
    Select { index: usize },
}

/// 曲目内容相关子命令。
#[derive(Debug, Subcommand)]
pub enum TrackCommand {
    #[command(about = "Fetch lyrics/artwork content snapshot for a song id")]
    Content {
        /// 歌曲 ID（库内 songs.id）。
        #[arg(long = "song-id")]
        song_id: i64,
    },
}

/// 异步 runtime task 相关子命令。
#[derive(Debug, Subcommand)]
pub enum TasksCommand {
    #[command(about = "Show the current runtime task snapshot (or null when idle)")]
    Show,
    #[command(
        about = "Wait until the current runtime task finishes or the daemon is idle",
        long_about = "Poll GET /api/tasks/current until phase is completed/failed, the task slot clears, or timeout. Default: already-idle is success (reason=idle) so agents do not hang after scan ends. Optional --task-id fails if another task is active."
    )]
    Wait {
        /// 最长等待毫秒；超时 exit 1。
        #[arg(long = "timeout-ms", default_value_t = 120_000)]
        timeout_ms: u64,
        /// 轮询间隔毫秒。
        #[arg(long = "interval-ms", default_value_t = 300)]
        interval_ms: u64,
        /// 仅等待指定 task_id；与当前任务不一致时失败。
        #[arg(long = "task-id")]
        task_id: Option<String>,
    },
}

/// 播放模式相关子命令。
#[derive(Debug, Subcommand)]
pub enum PlayerModeCommand {
    #[command(about = "Print the current repeat/shuffle mode snapshot")]
    Show,
    #[command(about = "Set the repeat mode to off/one/all")]
    Repeat { mode: String },
    #[command(about = "Enable or disable shuffle with true/false or on/off")]
    Shuffle { enabled: String },
}

/// 播放器控制相关子命令。
#[derive(Debug, Subcommand)]
pub enum PlayerCommand {
    #[command(about = "Set the player volume percentage")]
    Volume { value: u8 },
    #[command(about = "Mute the player")]
    Mute,
    #[command(about = "Unmute the player")]
    Unmute,
    #[command(about = "Seek to an absolute or relative position")]
    Seek {
        /// 目标位置：纯数字为绝对秒，`+5s` / `-10s` / `+1m` 为相对偏移。
        target: String,
    },
    #[command(about = "Inspect or update repeat/shuffle mode")]
    Mode {
        #[command(subcommand)]
        command: PlayerModeCommand,
    },
    #[command(
        name = "skip-next",
        about = "Skip to the next queue item without starting server audio"
    )]
    SkipNext,
    #[command(
        name = "skip-prev",
        about = "Skip to the previous queue item without starting server audio"
    )]
    SkipPrev,
}

/// Daemon 生命周期相关子命令。
#[derive(Debug, Subcommand)]
pub enum DaemonCommand {
    #[command(about = "Start the managed Melo daemon")]
    Start,
    #[command(about = "Print daemon state")]
    Status {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        verbose: bool,
    },
    #[command(about = "Gracefully stop the running Melo daemon")]
    Stop,
    #[command(about = "Restart the managed Melo daemon")]
    Restart,
    #[command(about = "Read the daemon log file tail")]
    Logs {
        #[arg(long, default_value_t = 100)]
        tail: usize,
        #[arg(long, default_value_t = false)]
        snapshot: bool,
    },
    #[command(about = "Open or print daemon API docs")]
    Docs {
        #[arg(long, default_value_t = false)]
        print: bool,
        #[arg(long, default_value_t = false)]
        openapi: bool,
    },
    #[command(about = "Diagnose the managed daemon")]
    Doctor {
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Compare registration and live process state")]
    Ps,
    #[command(hide = true)]
    Run,
}

/// 播放列表管理子命令。
#[derive(Debug, Subcommand)]
pub enum PlaylistCommand {
    /// 列出 static + smart + visible ephemeral 歌单。
    #[command(about = "List static, smart, and visible ephemeral playlists")]
    List,
    /// 显示歌单详情与曲目预览。
    #[command(about = "Show playlist detail and song preview")]
    Show {
        /// 歌单名。
        name: String,
    },
    /// 创建静态歌单。
    #[command(about = "Create a static playlist")]
    Create {
        /// 歌单名。
        name: String,
        /// 可选描述。
        #[arg(long)]
        desc: Option<String>,
    },
    /// 创建或更新持久化于 SQLite 的动态智能歌单。
    #[command(
        name = "create-smart",
        about = "Create or update a persistent dynamic smart playlist"
    )]
    CreateSmart {
        /// 智能歌单名称。
        name: String,
        /// SmartQuery 规则表达式（如 "tag:语言/日语 -tag:形式/伴奏 bpm>=140"）。
        #[arg(long)]
        query: String,
        /// 可选描述。
        #[arg(long)]
        desc: Option<String>,
    },
    /// 删除静态歌单。
    #[command(about = "Delete a static playlist")]
    Delete {
        /// 歌单名。
        name: String,
    },
    /// 重命名静态歌单。
    #[command(about = "Rename a static playlist")]
    Rename {
        /// 原名称。
        old: String,
        /// 新名称。
        new: String,
    },
    /// 向静态歌单添加歌曲。
    #[command(about = "Add songs to a static playlist")]
    Add {
        /// 歌单名。
        name: String,
        /// 歌曲 ID 列表。
        song_ids: Vec<i64>,
    },
    /// 从静态歌单移除歌曲。
    #[command(about = "Remove songs from a static playlist")]
    Remove {
        /// 歌单名。
        name: String,
        /// 歌曲 ID 列表。
        song_ids: Vec<i64>,
    },
    /// 将歌单载入播放队列。
    #[command(about = "Load a playlist into the playback queue")]
    Load {
        /// 歌单名。
        name: String,
        /// 追加到队尾。
        #[arg(long, conflicts_with = "replace")]
        append: bool,
        /// 替换整个队列（默认）。
        #[arg(long, conflicts_with = "append")]
        replace: bool,
        /// 载入后立即播放。
        #[arg(long)]
        play: bool,
    },
    /// 预览歌单曲目。
    #[command(about = "Preview songs in a playlist")]
    Preview {
        /// 歌单名。
        name: String,
    },
    /// 同步 smart 歌单成员（按规则物化）。
    #[command(about = "Sync smart playlists by materializing rule matches")]
    Sync {
        /// 可选歌单名。
        name: Option<String>,
    },
    /// 将临时歌单提升为可见静态歌单。
    #[command(about = "Promote an ephemeral playlist into a visible static playlist")]
    Promote {
        source_key: String,
        new_name: String,
    },
    /// 清理过期临时歌单。
    #[command(about = "Delete expired ephemeral playlists")]
    Cleanup {
        #[arg(long, default_value_t = true)]
        expired: bool,
    },
}

/// 路径整理重名冲突消歧策略 CLI 参数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum OrganizeConflictArg {
    /// 自动追加 ` (2)`、` (3)` 后缀消歧（默认）。
    #[default]
    Suffix,
    /// 命中重名冲突时跳过不移动。
    Skip,
}

/// 打包旁置 Sidecar 后原文件的处置方式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum SidecarAfterPackArg {
    /// 保留原旁置文件不动（默认）。
    #[default]
    Keep,
    /// 安全移入系统回收站（严禁永久硬删，共享目录封面自动保护）。
    Trash,
}

/// 封面压缩目标图片格式 CLI 参数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum CoverFormatArg {
    /// 自动选择（默认）：存在真实透明像素保留 PNG，否则转为高画质 JPEG。
    #[default]
    Auto,
    /// 统一转为 JPEG（透明像素白底合成）。
    Jpeg,
    /// 仅缩尺寸并保持 PNG 无损编码。
    Png,
}

/// `melo library covers` 子命令。
#[derive(Debug, Subcommand)]
pub enum LibraryCoversCommand {
    /// 统计曲库封面格式、体积分档与超大封面 Top 列表（默认自动回填存量体积/分辨率元数据）。
    #[command(about = "Inspect cover format, byte size, and resolution stats across the library")]
    Stats {
        /// 判定为超大封面的最低体积门槛（如 `1M`、`2MB`、`500K`，默认 `1M`）。
        #[arg(long = "min-bytes", default_value = "1M")]
        min_bytes: String,
        /// 可选曲库根目录 ID 过滤。
        #[arg(long = "root-id")]
        root_id: Option<i64>,
        /// 跳过为存量缺失记录自动回填体积与分辨率。
        #[arg(long = "no-backfill", default_value_t = false)]
        no_backfill: bool,
        /// Top 超大封面返回上限（默认 20）。
        #[arg(long = "top-limit", default_value_t = 20)]
        top_limit: usize,
    },
    /// 预览或批量原子压缩音频内嵌超大封面（默认仅预览，加 `--apply` 才会写回音频）。
    #[command(
        about = "Preview or atomically compress oversized embedded album covers (dry-run by default)"
    )]
    Compress {
        /// 仅压缩内嵌封面不小于该体积的曲目（如 `1M`、`2MB`、`500K`，默认 `1M`）。
        #[arg(long = "min-bytes", default_value = "1M")]
        min_bytes: String,
        /// 封面最长边像素上限（默认 1200，等比缩小且绝不放大）。
        #[arg(long = "max-dim", default_value_t = 1200)]
        max_dim: u32,
        /// JPEG 编码质量（50..=98，默认 88）。
        #[arg(long, default_value_t = 88)]
        quality: u8,
        /// 目标图片格式：auto（默认，无真透明转 JPEG）/ jpeg / png。
        #[arg(long = "image-format", value_enum, default_value_t = CoverFormatArg::Auto)]
        image_format: CoverFormatArg,
        /// 可选曲库根目录 ID 过滤。
        #[arg(long = "root-id")]
        root_id: Option<i64>,
        /// 可选指定歌曲 ID（可重复传递或逗号分隔）。
        #[arg(long = "song-id", value_delimiter = ',')]
        song_id: Vec<i64>,
        /// 最多处理的候选曲目数量（可选）。
        #[arg(long)]
        limit: Option<usize>,
        /// 正式执行原子写回（不传此开关时默认只做只读预览）。
        #[arg(long, default_value_t = false)]
        apply: bool,
    },
}

/// `melo library sidecars` 子命令。
#[derive(Debug, Subcommand)]
pub enum LibrarySidecarsCommand {
    /// 扫描曲库中存在外置封面或歌词的待内嵌候选曲目。
    #[command(about = "Scan tracks that have external sidecar covers or lyrics")]
    Scan {
        /// 可选曲库根目录 ID 过滤。
        #[arg(long = "root-id")]
        root_id: Option<i64>,
        /// 最多检查的已索引曲目数（默认 5000）。
        #[arg(long)]
        limit: Option<usize>,
    },
    /// 将外置封面与歌词批量原子内嵌进音频本体（支持 --dry-run 与 --after keep|trash）。
    #[command(about = "Atomically pack external sidecar covers/lyrics into audio files")]
    Pack {
        /// 可选曲库根目录 ID 过滤。
        #[arg(long = "root-id")]
        root_id: Option<i64>,
        /// 指定要打包的歌曲 ID（可重复传递或逗号分隔）；留空处理全部可写候选。
        #[arg(long = "song-id", value_delimiter = ',')]
        song_id: Vec<i64>,
        /// 仅演练预览待内嵌清单，不修改任何磁盘文件或回收站。
        #[arg(long = "dry-run", default_value_t = false)]
        dry_run: bool,
        /// 打包完成后的原旁置文件处理方式：keep（保留，默认）或 trash（安全移入回收站）。
        #[arg(long, value_enum, default_value_t = SidecarAfterPackArg::Keep)]
        after: SidecarAfterPackArg,
        /// 跳过内嵌旁置歌词（仅处理封面）。
        #[arg(long = "no-lyrics", default_value_t = false)]
        no_lyrics: bool,
        /// 跳过内嵌旁置封面（仅处理歌词）。
        #[arg(long = "no-cover", default_value_t = false)]
        no_cover: bool,
        /// 允许覆盖音频本体已有的内嵌歌词/封面（默认跳过已有项）。
        #[arg(long = "overwrite-embedded", default_value_t = false)]
        overwrite_embedded: bool,
    },
}

/// `melo library overlays` 子命令。
#[derive(Debug, Subcommand)]
pub enum LibraryOverlaysCommand {
    /// 列出所有待同步的 SQLite 本地覆盖层（基础元数据、封面与歌词）。
    #[command(about = "List active SQLite local overlays pending writeback")]
    List,
    /// 按需将本地覆盖层中的基础元数据/封面/歌词原子写回音频本体（支持 --dry-run 预览）。
    #[command(about = "Atomically write local overlays back into audio files")]
    Writeback {
        /// 指定写回的歌曲 ID（可重复传递或逗号分隔）；留空处理全部可写覆盖层。
        #[arg(long = "song-id", value_delimiter = ',')]
        song_id: Vec<i64>,
        /// 仅演练预览待写回清单，不修改任何音频文件或数据库。
        #[arg(long = "dry-run", default_value_t = false)]
        dry_run: bool,
        /// 写回完成后不自动清理因此释放的孤儿 Blob。
        #[arg(long = "no-gc", default_value_t = false)]
        no_gc: bool,
    },
}

/// 媒体库管理子命令。
#[derive(Debug, Subcommand)]
pub enum LibraryCommand {
    /// 扫描指定目录并入库。
    #[command(about = "Scan a directory into the library")]
    Scan {
        /// 待扫描根路径。
        path: String,
    },
    /// 分页列出歌曲。
    #[command(about = "List songs in the library")]
    List {
        /// 返回条数上限。
        #[arg(long)]
        limit: Option<u32>,
        /// 跳过条数。
        #[arg(long)]
        offset: Option<u32>,
    },
    /// SmartQuery 搜索。
    #[command(about = "Search the library with a smart query")]
    Search {
        /// 查询字符串。
        query: String,
    },
    /// 查看单曲详情。
    #[command(about = "Show a single song by id")]
    Show {
        /// 歌曲 ID。
        id: i64,
    },
    /// 输出库统计。
    #[command(about = "Print library statistics")]
    Stats,
    /// 检测与批量原子内嵌外置 Sidecar（封面/歌词）。
    #[command(about = "Scan and pack external sidecar covers/lyrics")]
    Sidecars {
        #[command(subcommand)]
        command: LibrarySidecarsCommand,
    },
    /// 统计曲库封面格式/体积分布与批量原子压缩超大内嵌封面。
    #[command(about = "Inspect cover stats and compress oversized embedded covers")]
    Covers {
        #[command(subcommand)]
        command: LibraryCoversCommand,
    },
    /// 预览与批量原子写回 SQLite 本地覆盖层（元数据/封面/歌词）。
    #[command(about = "Inspect and write back SQLite local overlays")]
    Overlays {
        #[command(subcommand)]
        command: LibraryOverlaysCommand,
    },
    /// 查看声学指纹覆盖率与启动/取消后台 Chromaprint 指纹计算。
    #[command(about = "Inspect and compute Chromaprint acoustic fingerprints")]
    Fingerprint {
        #[command(subcommand)]
        command: LibraryFingerprintCommand,
    },
    /// 本地曲库离线听歌识曲与 Landmark 星座图索引管理（零外网依赖）。
    #[command(about = "Offline audio recognition and Landmark constellation index management")]
    Recognize {
        #[command(subcommand)]
        command: LibraryRecognizeCommand,
    },
    /// 执行曲库跨格式查重（综合音频体哈希、AcoustID 与 Chromaprint 声学指纹）。
    #[command(about = "Detect exact and cross-format duplicate tracks in the library")]
    Duplicates {
        /// 声学指纹最低相似度阈值（0.70..=0.99，默认 0.90）。
        #[arg(long, default_value_t = 0.90)]
        min_similarity: f64,
        /// 是否包含用户已标记忽略的分组。
        #[arg(long, default_value_t = false)]
        include_dismissed: bool,
    },
    /// 按路径模板整理曲库目录（默认 --dry-run 预览 Diff，显式 --apply 才会成组原子移动）。
    #[command(about = "Organize library file paths by template with preview diff and atomic apply")]
    Organize {
        /// 列出内置预设模板与可用变量说明并退出。
        #[arg(long, default_value_t = false)]
        presets: bool,
        /// 路径模板（不含扩展名，例如 "{{album_artist}}/{{album}}/{{track_number}} - {{title}}"）。
        #[arg(long)]
        template: Option<String>,
        /// 仅整理指定源曲库根目录 ID 下的曲目。
        #[arg(long = "root-id")]
        root_id: Option<i64>,
        /// 可选指定目标曲库根目录 ID（省略则在各自原根目录内整理）。
        #[arg(long = "target-root-id")]
        target_root_id: Option<i64>,
        /// 仅整理指定歌曲 ID（可重复传入或逗号分隔）。
        #[arg(long = "song-id", value_delimiter = ',')]
        song_id: Vec<i64>,
        /// 重名冲突处理策略：suffix（追加编号，默认）或 skip（跳过）。
        #[arg(long, value_enum, default_value_t = OrganizeConflictArg::Suffix)]
        conflict: OrganizeConflictArg,
        /// 在目标专辑目录无封面时顺手复制源目录共享封面（原文件不动）。
        #[arg(long = "copy-dir-cover", default_value_t = false)]
        copy_dir_cover: bool,
        /// 移动后清理源曲库根内彻底变空的目录（默认关闭）。
        #[arg(long = "prune-empty-dirs", default_value_t = false)]
        prune_empty_dirs: bool,
        /// 预览模式（默认行为，不修改任何磁盘文件与数据库）。
        #[arg(long = "dry-run", default_value_t = false, conflicts_with = "apply")]
        dry_run: bool,
        /// 显式确认执行成组原子移动与数据库同步（受只读保护限制）。
        #[arg(long, default_value_t = false, conflicts_with = "dry_run")]
        apply: bool,
        /// 预览返回的最大 Diff 条目数（默认 5000）。
        #[arg(long)]
        limit: Option<usize>,
    },
    /// 类 `beet ls` 增强曲库查询（支持 tag:/-tag:/bpm/lang/grouping/field.<k> 组合、排序与字段投影）。
    #[command(
        alias = "query",
        about = "Query tracks with SmartQuery (tags, BPM, grouping, custom fields) and sorting"
    )]
    Ls {
        /// 可选 SmartQuery 查询表达式（省略返回全部曲目）。
        query: Option<String>,
        /// 排序字段：default | added_at | file_mtime | title | artist | rating | duration | path | bpm。
        #[arg(long)]
        sort: Option<String>,
        /// 降序排列。
        #[arg(long, default_value_t = false)]
        desc: bool,
        /// 返回条数上限（默认 60）。
        #[arg(long)]
        limit: Option<u32>,
        /// 跳过条数（默认 0）。
        #[arg(long)]
        offset: Option<u32>,
        /// 可选逗号分隔投影字段（如 id,title,artist,bpm,tags,path）。
        #[arg(long, value_delimiter = ',')]
        fields: Vec<String>,
    },
    /// 类 `beet modify` 批量修改曲目标准字段、自定义标签与自定义 KV 字段（默认 --dry-run 预览）。
    #[command(
        about = "Batch modify track metadata, tags, and custom fields by SmartQuery (dry-run by default)"
    )]
    Modify {
        /// 可选 SmartQuery 筛选表达式。
        query: Option<String>,
        /// 可选指定歌曲 ID 列表（可重复传入或逗号分隔）。
        #[arg(long = "song-id", value_delimiter = ',')]
        song_id: Vec<i64>,
        /// 设置标准字段（KEY=VALUE，可重复传入，如 --set grouping=Vtuber/AZKi --set bpm=158）。
        #[arg(long = "set")]
        set: Vec<String>,
        /// 追加自定义标签（可重复传入，如 --add-tag 语言/日语）。
        #[arg(long = "add-tag")]
        add_tag: Vec<String>,
        /// 移除自定义标签（可重复传入）。
        #[arg(long = "remove-tag")]
        remove_tag: Vec<String>,
        /// 设置自定义 KV 字段（KEY=VALUE，可重复传入，如 --set-field vtubername=AZKi）。
        #[arg(long = "set-field")]
        set_field: Vec<String>,
        /// 移除自定义 KV 字段键（可重复传入）。
        #[arg(long = "unset-field")]
        unset_field: Vec<String>,
        /// 同步将全部字段与标签原子嵌入音频文件本体（受只读保护限制）。
        #[arg(long, default_value_t = false)]
        embed: bool,
        /// 预览模式（默认行为，不写入数据库与磁盘）。
        #[arg(long = "dry-run", default_value_t = false, conflicts_with = "apply")]
        dry_run: bool,
        /// 显式确认执行批量修改。
        #[arg(long, default_value_t = false, conflicts_with = "dry_run")]
        apply: bool,
        /// 返回明细条数上限（默认 200）。
        #[arg(long)]
        limit: Option<usize>,
    },
    /// 查看与维护歌曲自定义 KV 灵活字段。
    #[command(about = "Inspect and edit custom key-value fields on tracks")]
    Fields {
        #[command(subcommand)]
        command: LibraryFieldsCommand,
    },
    /// 将单首曲目在 SQLite 中的全部标准扩展字段、自定义标签与自定义 KV 字段原子嵌入音频文件本体。
    #[command(
        about = "Atomically embed all SQLite metadata, tags, and custom fields into audio file"
    )]
    Embed {
        /// 歌曲 ID。
        id: i64,
    },
    /// 只读解析 beets `musiclibrary.db` 并将历史灵活属性迁入 Melo 自定义字段（默认 --dry-run 预览）。
    #[command(
        name = "import-beets",
        about = "Read-only import custom attributes from beets musiclibrary.db into Melo (dry-run by default)"
    )]
    ImportBeets {
        /// beets `musiclibrary.db` 文件路径（严格只读打开）。
        db_path: std::path::PathBuf,
        /// 预览模式（默认行为，不写入数据库）。
        #[arg(long = "dry-run", default_value_t = false, conflicts_with = "apply")]
        dry_run: bool,
        /// 显式确认执行幂等落库（仅写入 Melo SQLite，不修改磁盘音频文件）。
        #[arg(long, default_value_t = false, conflicts_with = "dry_run")]
        apply: bool,
        /// 自定义键名映射（SRC=DST，可重复传入；默认 vtubername=vtuber, singername=singer, llgroupname=group, groupname=group, data_source=source）。
        #[arg(long = "map")]
        map: Vec<String>,
        /// 仅迁移指定源键名（可重复传入或逗号分隔）。
        #[arg(long = "include-key", value_delimiter = ',')]
        include_key: Vec<String>,
        /// 额外跳过的源键名（可重复传入或逗号分隔；默认已跳过 lyrics_language）。
        #[arg(long = "exclude-key", value_delimiter = ',')]
        exclude_key: Vec<String>,
        /// 同步将 `playlist` 属性创建/追加为 Melo 静态歌单（默认关闭）。
        #[arg(long = "create-playlists", default_value_t = false)]
        create_playlists: bool,
        /// 覆盖 Melo 中已存在的同名自定义字段（默认保留既有值）。
        #[arg(long, default_value_t = false)]
        overwrite: bool,
        /// 可选显式剥离的源路径前缀（如 `D:/BaiduSyncdisk/MusicLibrary`）。
        #[arg(long = "strip-prefix")]
        strip_prefix: Option<String>,
    },
}

/// `melo library fields` 子命令定义。
#[derive(Debug, Subcommand)]
pub enum LibraryFieldsCommand {
    /// 列出曲库已发现的所有自定义字段键及高频示例值。
    #[command(about = "List discovered custom field keys and top values")]
    Keys,
    /// 查看指定歌曲的全部自定义 KV 字段。
    #[command(about = "Get custom key-value fields for a song")]
    Get {
        /// 歌曲 ID。
        song_id: i64,
    },
    /// 为指定歌曲设置一个或多个自定义 KV 字段（KEY=VALUE）。
    #[command(about = "Set custom key-value fields on a song")]
    Set {
        /// 歌曲 ID。
        song_id: i64,
        /// 键值对列表（KEY=VALUE）。
        pairs: Vec<String>,
    },
    /// 删除指定歌曲上的一个或多个自定义 KV 字段键。
    #[command(about = "Remove custom field keys from a song")]
    Unset {
        /// 歌曲 ID。
        song_id: i64,
        /// 待删除的字段键列表。
        keys: Vec<String>,
    },
}

/// `melo tags` 标签词典与打标子命令定义。
#[derive(Debug, Subcommand)]
pub enum TagsCommand {
    /// 列出或搜索可复用的标签词典（按引用曲目数倒序）。
    #[command(about = "List or search reusable tags with song counts")]
    List {
        /// 可选关键词模糊搜索。
        #[arg(long, short = 'q')]
        q: Option<String>,
    },
    /// 创建标签词典条目。
    #[command(about = "Create a reusable tag")]
    Create {
        /// 标签名（支持层级写法如 Vtuber/AZKi）。
        name: String,
        /// 可选颜色（如 #b57420）。
        #[arg(long)]
        color: Option<String>,
        /// 可选备注说明。
        #[arg(long)]
        desc: Option<String>,
    },
    /// 重命名已有标签。
    #[command(about = "Rename an existing tag")]
    Rename {
        /// 原标签名。
        old: String,
        /// 新标签名。
        new: String,
    },
    /// 将源标签无损合并进目标标签并删除源标签。
    #[command(about = "Merge source tag into target tag losslessly")]
    Merge {
        /// 被合并并移除的源标签名。
        source: String,
        /// 保留的目标标签名。
        target: String,
    },
    /// 删除标签词典条目（不改动歌曲本体）。
    #[command(about = "Delete a tag from the dictionary")]
    Delete {
        /// 标签名。
        name: String,
    },
    /// 批量给歌曲追加标签。
    #[command(about = "Assign one or more tags to songs")]
    Add {
        /// 歌曲 ID 列表。
        song_ids: Vec<i64>,
        /// 要追加的标签名（可重复传入）。
        #[arg(long = "tag", required = true)]
        tags: Vec<String>,
    },
    /// 批量从歌曲移除标签。
    #[command(about = "Remove one or more tags from songs")]
    Remove {
        /// 歌曲 ID 列表。
        song_ids: Vec<i64>,
        /// 要移除的标签名（可重复传入）。
        #[arg(long = "tag", required = true)]
        tags: Vec<String>,
    },
}

/// `melo library recognize` 子命令定义。
#[derive(Debug, Subcommand)]
pub enum LibraryRecognizeCommand {
    /// 查看 Landmark 星座图识曲索引覆盖率与后台构建状态。
    #[command(about = "Show Landmark constellation index coverage and job status")]
    Status,
    /// 启动后台 Landmark 星座图索引构建任务（只读打开原文件，仅写本地 SQLite）。
    #[command(about = "Build Landmark constellation index for offline recognition")]
    Index {
        /// 强制重算已有索引的曲目。
        #[arg(long, default_value_t = false)]
        force: bool,
        /// 仅构建指定曲库根目录 ID 下的曲目。
        #[arg(long)]
        root_id: Option<i64>,
        /// 最多处理的曲目数量。
        #[arg(long)]
        limit: Option<usize>,
    },
    /// 取消正在进行的后台 Landmark 索引构建任务。
    #[command(about = "Cancel running Landmark index build job")]
    Cancel,
    /// 列出本机可用于实时听歌识曲的麦克风与系统音频环回设备。
    #[command(about = "List local capture and loopback devices for live recognition")]
    Devices,
    /// 上传本地音频片段文件并在曲库内执行纯离线识曲。
    #[command(about = "Recognize a local audio clip against the library offline")]
    File {
        /// 音频片段文件路径（支持 WAV/MP3/FLAC/M4A/OGG/AAC）。
        path: String,
        /// 最多返回候选曲目数（默认 5）。
        #[arg(long, default_value_t = 5)]
        top_k: usize,
    },
}

/// `melo library fingerprint` 子命令定义。
#[derive(Debug, Subcommand)]
pub enum LibraryFingerprintCommand {
    /// 查看声学指纹覆盖率统计与当前后台计算进度。
    #[command(about = "Show acoustic fingerprint coverage and background job status")]
    Status,
    /// 启动后台按需 Chromaprint 声学指纹计算任务（只读打开原文件，结果仅写 SQLite）。
    #[command(about = "Start background Chromaprint fingerprint computation")]
    Run {
        /// 强制重算已有指纹曲目（默认仅补算缺失和过期文件）。
        #[arg(long, default_value_t = false)]
        force: bool,
        /// 仅计算指定曲库根目录 ID 下的曲目。
        #[arg(long)]
        root_id: Option<i64>,
        /// 最多处理的曲目数量。
        #[arg(long)]
        limit: Option<usize>,
    },
    /// 取消当前正在运行的后台声学指纹计算任务。
    #[command(about = "Cancel an active background fingerprint job")]
    Cancel,
}

/// Melo 第一层命令定义。
#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(about = "Ask the daemon to start playback")]
    Play,
    #[command(about = "Ask the daemon to pause playback")]
    Pause,
    #[command(about = "Toggle the current playback state")]
    Toggle,
    #[command(about = "Skip to the next queue item")]
    Next,
    #[command(about = "Return to the previous queue item")]
    Prev,
    #[command(about = "Stop the active playback session")]
    Stop,
    #[command(
        about = "Fetch the current player snapshot from the daemon",
        long_about = "Fetch the current player snapshot from the daemon. For full client session restore (runtime + default mode), use `melo bootstrap` instead."
    )]
    Status,
    #[command(
        about = "Fetch the client bootstrap snapshot for session restore",
        long_about = "Fetch the low-frequency client bootstrap package (runtime playback state, default mode, source ref). Read-only: does not play, mutate queue, or start server audio. Prefer this over `db query` for restoring scene context.",
        after_help = "Examples:\n  melo bootstrap --format json\n  melo --json bootstrap | jq '.runtime'"
    )]
    Bootstrap,
    #[command(
        about = "Inspect track-level content such as lyrics and artwork metadata",
        long_about = "Inspect track-level content (lyrics timeline, artwork summary). Read-only and does not start server audio.",
        after_help = "Examples:\n  melo track content --song-id 1 --format json"
    )]
    Track {
        #[command(subcommand)]
        command: TrackCommand,
    },
    #[command(about = "Launch the terminal UI client")]
    Tui,
    #[command(
        about = "Run or manage the Melo daemon",
        long_about = "Run or manage the Melo daemon.",
        after_help = "Examples:\n  melo daemon start\n  melo daemon status --json\n  melo daemon status --verbose\n  melo daemon doctor --json\n  melo daemon logs --tail 50\n  melo daemon logs --snapshot --tail 50\n  melo daemon docs --print"
    )]
    Daemon {
        #[command(subcommand)]
        command: Option<DaemonCommand>,
    },
    #[command(
        about = "Inspect or control advanced player state",
        long_about = "Inspect or control advanced player state such as volume, mute, repeat, and shuffle."
    )]
    Player {
        #[command(subcommand)]
        command: PlayerCommand,
    },
    #[command(
        about = "Scan and inspect library content",
        long_about = "Scan, search, and inspect local music library metadata, lyrics, and artwork.",
        after_help = "Examples:\n  melo library scan D:/Music\n  melo library search Aimer\n  melo library stats"
    )]
    Library {
        #[command(subcommand)]
        command: LibraryCommand,
    },
    #[command(
        about = "Manage reusable custom tags (search, create, rename, merge, assign)",
        after_help = "Examples:\n  melo tags list --q Vtuber\n  melo tags add 1 2 --tag 语言/日语 --tag 情绪/高燃\n  melo tags merge vtb Vtuber"
    )]
    Tags {
        #[command(subcommand)]
        command: TagsCommand,
    },
    #[command(
        about = "Inspect or manipulate the in-memory playback queue",
        long_about = "Inspect or manipulate the in-memory playback queue exposed by the daemon."
    )]
    Queue {
        #[command(subcommand)]
        command: QueueCommand,
    },
    #[command(
        about = "Maintain direct-open ephemeral playlists and manage static/smart playlists",
        long_about = "Maintain direct-open ephemeral playlists, including promotion into visible static playlists and cleanup of expired ephemeral records. Also manage static and smart playlists: create, delete, rename, add/remove songs, load into the queue, and sync.",
        after_help = "Examples:\n  melo playlist create Favorites\n  melo playlist load Favorites --play\n  melo playlist promote D:/Music/blue-bird.mp3 Favorites\n  melo playlist cleanup"
    )]
    Playlist {
        #[command(subcommand)]
        command: PlaylistCommand,
    },
    #[command(
        about = "Inspect and maintain the Melo database",
        long_about = "Inspect and maintain the Melo database, including path discovery, health checks, backups, read-only queries, and low-level maintenance tasks.",
        after_help = "Examples:\n  melo db doctor\n  melo db backup ./backup/melo.db\n  melo db query \"SELECT id, title FROM songs\" --limit 20\n  melo db import-beets --src ./beets.db"
    )]
    Db {
        #[command(subcommand)]
        command: DbCommand,
    },
    #[command(
        about = "Inspect, edit, or validate effective configuration",
        long_about = "Inspect, edit, or validate effective configuration. `melo config show` prints the redacted runtime config."
    )]
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    #[command(
        about = "List machine-readable CLI tools for Agent/MCP discovery",
        long_about = "Print the static tools catalog (name, args, openapi_path, playback semantics). Agents should call `melo tools --format json` before inventing commands. Prefer global `--format json` over ad-hoc flags.",
        after_help = "Examples:\n  melo tools --format json\n  melo --json tools\n  melo tools --format json | jq '.tools[] | select(.name==\"next\") | .starts_server_audio'"
    )]
    Tools,
    #[command(
        about = "Inspect or wait on daemon runtime tasks",
        long_about = "Inspect or wait on the single-slot runtime task store (e.g. library scan). Prefer `melo tasks wait` over blind sleep after long operations.",
        after_help = "Examples:\n  melo tasks show --format json\n  melo tasks wait --timeout-ms 60000 --format json\n  melo tasks wait --task-id <id> --interval-ms 200"
    )]
    Tasks {
        #[command(subcommand)]
        command: TasksCommand,
    },
    #[command(
        about = "Subscribe to daemon WebSocket events as NDJSON on stdout",
        long_about = "Subscribe to library/playlists/(optional)player WebSocket streams and print one compact NDJSON line per event: {\"ok\":true,\"stream\":\"library\",\"event\":{...}}. Forces stream mode (ignores --format pretty). Prefer this over polling/sleep for library changes. Ctrl+C exits 0. Daemon down/disconnect exits 3.",
        after_help = "Examples:\n  melo watch\n  melo watch --events library,playlists\n  melo watch --events library,player --max-events 1\n  melo watch --events library  # then run library scan in another terminal"
    )]
    Watch {
        /// 事件种类：library,playlists,player（逗号分隔）。
        #[arg(long, value_delimiter = ',', default_value = "library,playlists")]
        events: Vec<String>,
        /// 收到 N 条事件后退出（脚本/测试）；默认持续到 Ctrl+C。
        #[arg(long = "max-events")]
        max_events: Option<u64>,
    },
    #[command(
        about = "Run stdio MCP server (JSON-RPC over stdin/stdout)",
        long_about = "Start the official rmcp-based stdio MCP server exposing Melo's 10 cohesive control tools. All logs are forced to stderr so stdout carries pure JSON-RPC frames.",
        after_help = "Examples:\n  melo mcp\n  MELO_BASE_URL=http://127.0.0.1:38123 melo mcp"
    )]
    Mcp,
    #[command(
        about = "Check or self-update melo from GitHub Releases",
        long_about = "Verify SHA256SUMS.txt and atomically replace melo from GitHub Releases. Supports --check, --version, and --mirror without killing externally managed daemons.",
        after_help = "Examples:\n  melo update --check\n  melo update\n  melo update --version v2.0.1 --mirror https://gh-proxy.org/"
    )]
    Update {
        /// 仅检查是否有新版本，不执行下载替换。
        #[arg(long)]
        check: bool,
        /// 指定目标版本号或 Tag（留空自动获取最新 Release）。
        #[arg(long)]
        version: Option<String>,
        /// 可选下载镜像/代理前缀（也可通过 MELO_UPDATE_MIRROR 环境变量配置）。
        #[arg(long)]
        mirror: Option<String>,
    },
}

/// 配置维护子命令。
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    #[command(
        about = "Print the effective configuration with secrets redacted",
        long_about = "Print the effective configuration with secrets redacted. By default, queries a running daemon when reachable so server-side MELO_DATA_DIR and SQLite runtime overrides are visible; pass --local to inspect local CLI file resolution only."
    )]
    Show {
        /// 强制查询运行中的服务端生效配置（不可达时返回错误）。
        #[arg(long, conflicts_with = "local")]
        server: bool,
        /// 仅解析并展示当前终端本地的配置文件与环境变量，不连接服务端。
        #[arg(long, conflicts_with = "server")]
        local: bool,
    },
    #[command(about = "Open the configuration file in $EDITOR")]
    Edit,
    #[command(about = "Validate the configuration file")]
    Validate,
}

/// 数据库维护子命令。
#[derive(Debug, Subcommand)]
pub enum DbCommand {
    #[command(about = "Print the current SQLite database path")]
    Path,
    #[command(about = "Initialize the database schema")]
    Init,
    #[command(about = "Apply pending database migrations")]
    Migrate,
    #[command(about = "Run database health checks")]
    Doctor,
    #[command(about = "Run SQLite VACUUM")]
    Vacuum,
    #[command(about = "Create a database backup at the given destination")]
    Backup { dest: Option<String> },
    /// 只读 SQL 查询，解析器拒绝非 SELECT / DDL / DML。
    #[command(about = "Run a read-only SELECT against the Melo database")]
    Query {
        /// 仅允许单条 SELECT 语句。
        sql: String,
        /// 最大返回行数（默认 100，硬上限 10000）。
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
    /// 包装 `scripts/beets_to_melo.py` 导入 beets 库。
    #[command(
        name = "import-beets",
        about = "Import a beets SQLite library via scripts/beets_to_melo.py"
    )]
    ImportBeets {
        /// beets SQLite 数据库路径。
        #[arg(long)]
        src: String,
        /// 目标 Melo 数据库；默认使用生效配置中的路径。
        #[arg(long)]
        dest: Option<String>,
        /// 仅打印计划，不执行迁移。
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
}
