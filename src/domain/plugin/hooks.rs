use serde::{Deserialize, Serialize};

/// 宿主支持的 hook 种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HookKind {
    /// 元数据读取扩展。
    Metadata,
    /// 智能歌单查询扩展。
    SmartQuery,
    /// organize 目标路径匹配。
    OrganizeMatch,
    /// import 后置钩子。
    Import,
}

impl HookKind {
    /// 解析 hook 名称。
    ///
    /// # 参数
    /// - `name`：清单或导出函数名
    ///
    /// # 返回值
    /// - `Option<Self>`：匹配的 hook
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim() {
            "metadata" => Some(Self::Metadata),
            "smart_query" => Some(Self::SmartQuery),
            "organize_match" => Some(Self::OrganizeMatch),
            "import_hook" | "import" => Some(Self::Import),
            _ => None,
        }
    }

    /// 返回 guest 导出函数名。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：导出符号
    pub fn export_name(self) -> &'static str {
        match self {
            Self::Metadata => "metadata",
            Self::SmartQuery => "smart_query",
            Self::OrganizeMatch => "organize_match",
            Self::Import => "import_hook",
        }
    }
}

/// `metadata` hook 输入。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MetadataHookInput {
    /// 音频文件路径。
    pub path: String,
}

/// `metadata` hook 输出。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct MetadataHookOutput {
    /// 标题。
    pub title: Option<String>,
    /// 艺术家。
    pub artist: Option<String>,
    /// 专辑。
    pub album: Option<String>,
}

/// `smart_query` hook 输入。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SmartQueryInput {
    /// 查询字符串。
    pub query: String,
}

/// `smart_query` hook 输出。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SmartQueryOutput {
    /// 命中的 song id 列表。
    pub song_ids: Vec<i64>,
}

/// `organize_match` hook 输入。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OrganizeMatchInput {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 原始路径。
    pub source_path: String,
    /// 标题。
    pub title: String,
    /// 艺术家。
    pub artist: Option<String>,
    /// 关联静态歌单。
    #[serde(default)]
    pub static_playlists: Vec<String>,
}

/// `organize_match` hook 输出。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct OrganizeMatchOutput {
    /// 目标路径（绝对或相对 organize base）。
    pub target_path: String,
    /// 可选备注。
    #[serde(default)]
    pub note: Option<String>,
}

/// `import_hook` 输入。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportHookInput {
    /// 本次导入的 song id。
    pub song_ids: Vec<i64>,
}

/// `import_hook` 输出（空对象即可）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ImportHookOutput {}
