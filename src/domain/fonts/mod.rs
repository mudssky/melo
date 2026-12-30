use std::io::{Cursor, Read};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use utoipa::ToSchema;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::storage::{BlobKind, BlobRecord, BlobStore};

/// 允许上传或拉取的单个自定义字体体积上限（32 MiB，覆盖完整 CJK 字体文件）。
pub const MAX_CUSTOM_FONT_BYTES: usize = 32 * 1024 * 1024;

/// 通用用户偏好 JSON 载荷体积上限（128 KiB）。
pub const MAX_USER_PREFERENCE_BYTES: usize = 128 * 1024;

/// 已识别并通过魔数校验的字体格式信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedFontFormat {
    /// 规范格式后缀（`woff2` / `ttf` / `otf`）。
    pub format: &'static str,
    /// HTTP 响应 MIME 类型。
    pub mime: &'static str,
}

/// 已入库的自定义字体元数据记录。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CustomFontRecord {
    /// 自增 ID。
    pub id: i64,
    /// 用户可读字体名称（如 `霞鹜文楷`）。
    pub name: String,
    /// 动态注册到 `FontFace` 时使用的稳定字体族名。
    pub family: String,
    /// 字体文件格式（`woff2` / `ttf` / `otf`）。
    pub format: String,
    /// 来源类别（`upload` / `catalog`）。
    pub source: String,
    /// 若来自精选开源目录，对应稳定目录键。
    pub catalog_key: Option<String>,
    /// 内容寻址 SHA-256 摘要（同时作为强 `ETag`）。
    pub blob_sha256: String,
    /// 文件字节大小。
    pub size_bytes: u64,
    /// 创建时间（RFC3339）。
    pub created_at: String,
    /// 更新时间（RFC3339）。
    pub updated_at: String,
}

/// 精选免费商用开源字体目录条目（安装包不内嵌大体积字体，按需一键拉取并存入本地 `BlobStore`）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CatalogFontItem {
    /// 稳定目录标识键。
    pub key: String,
    /// 展示名称。
    pub name: String,
    /// 风格简介与适用曲风。
    pub description: String,
    /// 开源许可证名称（如 `OFL-1.1`）。
    pub license: String,
    /// 预计下载体积说明。
    pub approx_size: String,
    /// 是否已拉取并存入本机 `BlobStore`。
    pub installed: bool,
    /// 已安装时对应的自定义字体 ID。
    pub installed_font_id: Option<i64>,
}

/// `GET /api/fonts` 返回体：已入库字体列表 + 精选开源字体目录。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CustomFontListResponse {
    /// 已上传或已拉取的自定义字体列表。
    pub fonts: Vec<CustomFontRecord>,
    /// 可按需拉取的精选免费商用开源字体目录。
    pub catalog: Vec<CatalogFontItem>,
}

/// 通用跨端用户偏好记录（按命名空间存储 JSON）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UserPreferenceRecord {
    /// 偏好命名空间（如 `player_skin`）。
    pub namespace: String,
    /// 结构化偏好 JSON 载荷。
    pub payload: serde_json::Value,
    /// 最近更新时间（RFC3339）。
    pub updated_at: String,
}

/// 精选开源字体白名单定义（仅允许服务端从受控官方源或用户显式配置的镜像前缀拉取）。
struct BuiltinCatalogSpec {
    key: &'static str,
    name: &'static str,
    description: &'static str,
    license: &'static str,
    approx_size: &'static str,
    download_url: &'static str,
    /// 若官方发布包为 `.zip`，指定优先提取的包内字体文件名（留空则按 `.woff2 > .ttf > .otf` 自动挑选）。
    zip_entry: Option<&'static str>,
}

const BUILTIN_FONT_CATALOG: &[BuiltinCatalogSpec] = &[
    BuiltinCatalogSpec {
        key: "lxgw-wenkai",
        name: "霞鹜文楷",
        description: "温润手写仿楷体，适配民谣、古风与抒情歌词",
        license: "OFL-1.1",
        approx_size: "~12 MB",
        download_url: "https://github.com/lxgw/LxgwWenKai/releases/download/v1.520/LXGWWenKai-Regular.ttf",
        zip_entry: None,
    },
    BuiltinCatalogSpec {
        key: "noto-serif-sc",
        name: "思源宋体",
        description: "典雅人文衬线体，适配古典、爵士与电影原声",
        license: "OFL-1.1",
        approx_size: "~23 MB",
        download_url: "https://github.com/notofonts/noto-cjk/raw/main/Serif/OTF/SimplifiedChinese/NotoSerifCJKsc-Regular.otf",
        zip_entry: None,
    },
    BuiltinCatalogSpec {
        key: "smiley-sans",
        name: "得意黑",
        description: "利落斜切现代美术黑体，适配 ACG、电子与流行",
        license: "OFL-1.1",
        approx_size: "~6.8 MB",
        download_url: "https://github.com/atelier-anchor/smiley-sans/releases/download/v2.0.1/smiley-sans-v2.0.1.zip",
        zip_entry: Some("SmileySans-Oblique.ttf.woff2"),
    },
];

/// 通过文件头魔数严格校验字体字节并识别规范格式（绝不信任文件名后缀）。
///
/// # 参数
/// - `bytes`：待校验字体原始字节
///
/// # 返回值
/// - `MeloResult<DetectedFontFormat>`：识别出的字体格式与 MIME 类型
pub fn detect_and_validate_font(bytes: &[u8]) -> MeloResult<DetectedFontFormat> {
    if bytes.is_empty() {
        return Err(MeloError::Message("font_file_empty".to_string()));
    }
    if bytes.len() > MAX_CUSTOM_FONT_BYTES {
        return Err(MeloError::Message(format!(
            "font_file_too_large: max {} MiB",
            MAX_CUSTOM_FONT_BYTES / (1024 * 1024)
        )));
    }
    if bytes.len() < 4 {
        return Err(MeloError::Message("unsupported_font_format".to_string()));
    }
    let magic = &bytes[..4];
    if magic == b"wOF2" {
        return Ok(DetectedFontFormat {
            format: "woff2",
            mime: "font/woff2",
        });
    }
    if magic == [0x00, 0x01, 0x00, 0x00] || magic == b"true" {
        return Ok(DetectedFontFormat {
            format: "ttf",
            mime: "font/ttf",
        });
    }
    if magic == b"OTTO" {
        return Ok(DetectedFontFormat {
            format: "otf",
            mime: "font/otf",
        });
    }
    Err(MeloError::Message(
        "unsupported_font_format: 仅支持 .woff2 / .ttf / .otf 字体文件".to_string(),
    ))
}

/// 从文件名或用户输入推导干净的字体展示名称。
///
/// # 参数
/// - `name`：可选用户自定义名称
/// - `filename`：可选上传文件名
/// - `fallback`：兜底名称
///
/// # 返回值
/// - `String`：规整后的非空字体展示名（最多 80 字符）
pub fn normalize_font_display_name(
    name: Option<&str>,
    filename: Option<&str>,
    fallback: &str,
) -> String {
    let raw = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            filename
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|file| {
                    std::path::Path::new(file)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                })
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(fallback);
    raw.chars().take(80).collect()
}

/// 从原始下载载荷提取实际字体字节：若输入为 ZIP 归档（`PK\x03\x04`），按偏好文件名或
/// `.woff2 > .ttf > .otf` 优先级安全解压单个字体（严格限制解压体积防 zip bomb）；否则原样返回。
///
/// # 参数
/// - `raw_bytes`：下载得到的原始字节
/// - `preferred_entry`：可选优先提取的包内文件名
///
/// # 返回值
/// - `MeloResult<Vec<u8>>`：提取后的原始字体文件字节
pub fn extract_font_payload(
    raw_bytes: &[u8],
    preferred_entry: Option<&str>,
) -> MeloResult<Vec<u8>> {
    if raw_bytes.len() < 4 || &raw_bytes[..4] != b"PK\x03\x04" {
        return Ok(raw_bytes.to_vec());
    }

    let mut archive = zip::ZipArchive::new(Cursor::new(raw_bytes))
        .map_err(|err| MeloError::Message(format!("font_zip_invalid: {err}")))?;

    let mut chosen_index: Option<(u8, usize)> = None;
    for idx in 0..archive.len() {
        let entry = archive
            .by_index(idx)
            .map_err(|err| MeloError::Message(format!("font_zip_entry_error: {err}")))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|err| MeloError::Message(format!("font_zip_entry_error: {err}")))?;
        let file_name = name.rsplit('/').next().unwrap_or(name.as_ref());
        if preferred_entry.is_some_and(|want| file_name.eq_ignore_ascii_case(want)) {
            chosen_index = Some((0, idx));
            break;
        }
        let lower = file_name.to_ascii_lowercase();
        let rank = if lower.ends_with(".woff2") {
            Some(1)
        } else if lower.ends_with(".ttf") {
            Some(2)
        } else if lower.ends_with(".otf") {
            Some(3)
        } else {
            None
        };
        if let Some(r) = rank
            && chosen_index.is_none_or(|(best_rank, _)| r < best_rank)
        {
            chosen_index = Some((r, idx));
        }
    }

    let Some((_, target_idx)) = chosen_index else {
        return Err(MeloError::Message("font_zip_no_font_found".to_string()));
    };

    let entry = archive
        .by_index(target_idx)
        .map_err(|err| MeloError::Message(format!("font_zip_entry_error: {err}")))?;
    if entry.size() as usize > MAX_CUSTOM_FONT_BYTES {
        return Err(MeloError::Message(format!(
            "font_file_too_large: max {} MiB",
            MAX_CUSTOM_FONT_BYTES / (1024 * 1024)
        )));
    }

    let mut extracted = Vec::new();
    entry
        .take((MAX_CUSTOM_FONT_BYTES as u64) + 1)
        .read_to_end(&mut extracted)
        .map_err(|err| MeloError::Message(format!("font_zip_read_error: {err}")))?;
    if extracted.len() > MAX_CUSTOM_FONT_BYTES {
        return Err(MeloError::Message(format!(
            "font_file_too_large: max {} MiB",
            MAX_CUSTOM_FONT_BYTES / (1024 * 1024)
        )));
    }
    Ok(extracted)
}

/// 校验用户偏好命名空间格式（仅允许小写字母、数字、下划线与短横线，长度 1..=64）。
///
/// # 参数
/// - `namespace`：待校验的命名空间名
///
/// # 返回值
/// - `MeloResult<String>`：校验通过的规范命名空间
pub fn validate_preference_namespace(namespace: &str) -> MeloResult<String> {
    let trimmed = namespace.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(MeloError::Message(
            "invalid_preference_namespace".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

/// 歌词自定义字体与通用跨端偏好仓储。
#[derive(Clone)]
pub struct FontRepository {
    settings: Settings,
    blobs: BlobStore,
}

impl FontRepository {
    /// 基于应用配置与共享 `BlobStore` 构造字体仓储。
    ///
    /// # 参数
    /// - `settings`：全局配置
    /// - `blobs`：共享内容寻址 `BlobStore`
    ///
    /// # 返回值
    /// - `Self`：字体仓储实例
    pub fn new(settings: Settings, blobs: BlobStore) -> Self {
        Self { settings, blobs }
    }

    /// 列出所有已入库的自定义字体及内置精选开源字体目录状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<CustomFontListResponse>`：已安装字体与目录列表
    pub async fn list_fonts(&self) -> MeloResult<CustomFontListResponse> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT id, name, family, format, source, catalog_key, blob_sha256, size_bytes, created_at, updated_at
             FROM custom_fonts
             ORDER BY created_at DESC, id DESC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut fonts = Vec::with_capacity(rows.len());
        for row in rows {
            fonts.push(map_font_row(&row)?);
        }

        let catalog = BUILTIN_FONT_CATALOG
            .iter()
            .map(|spec| {
                let installed_item = fonts
                    .iter()
                    .find(|font| font.catalog_key.as_deref() == Some(spec.key));
                CatalogFontItem {
                    key: spec.key.to_string(),
                    name: spec.name.to_string(),
                    description: spec.description.to_string(),
                    license: spec.license.to_string(),
                    approx_size: spec.approx_size.to_string(),
                    installed: installed_item.is_some(),
                    installed_font_id: installed_item.map(|item| item.id),
                }
            })
            .collect();

        Ok(CustomFontListResponse { fonts, catalog })
    }

    /// 校验并入库一份用户上传的自定义字体（内容寻址去重存入 `BlobStore`）。
    ///
    /// # 参数
    /// - `name`：可选字体显示名
    /// - `filename`：可选原始文件名
    /// - `bytes`：字体原始字节
    ///
    /// # 返回值
    /// - `MeloResult<CustomFontRecord>`：已保存的字体记录
    pub async fn upload_font(
        &self,
        name: Option<&str>,
        filename: Option<&str>,
        bytes: &[u8],
    ) -> MeloResult<CustomFontRecord> {
        let display_name = normalize_font_display_name(name, filename, "自定义字体");
        self.store_font_bytes(&display_name, "upload", None, bytes)
            .await
    }

    /// 从白名单开源字体目录按需拉取字体并写入本地 `BlobStore`（重复安装幂等返回已有记录）。
    ///
    /// # 参数
    /// - `catalog_key`：白名单目录键（如 `lxgw-wenkai`）
    /// - `override_url`：测试用可选下载覆盖地址（生产调用传 `None`）
    ///
    /// # 返回值
    /// - `MeloResult<CustomFontRecord>`：已入库的字体记录
    pub async fn install_catalog_font(
        &self,
        catalog_key: &str,
        override_url: Option<&str>,
    ) -> MeloResult<CustomFontRecord> {
        let spec = BUILTIN_FONT_CATALOG
            .iter()
            .find(|item| item.key == catalog_key)
            .ok_or_else(|| MeloError::Message(format!("catalog_font_not_found: {catalog_key}")))?;

        let pool = connect(&self.settings).await?;
        if let Some(existing_row) = sqlx::query(
            "SELECT id, name, family, format, source, catalog_key, blob_sha256, size_bytes, created_at, updated_at
             FROM custom_fonts
             WHERE catalog_key = ?",
        )
        .bind(spec.key)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        {
            return map_font_row(&existing_row);
        }

        let download_url = if let Some(url) = override_url {
            url.to_string()
        } else if let Ok(mirror) = std::env::var("MELO_FONT_CATALOG_MIRROR")
            && !mirror.trim().is_empty()
        {
            format!("{}/{}", mirror.trim_end_matches('/'), spec.download_url)
        } else {
            spec.download_url.to_string()
        };

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(90))
            .user_agent("Melo/2.2 (CustomFontCatalog)")
            .build()
            .map_err(|err| MeloError::Message(format!("font_http_client_error: {err}")))?;

        let resp = client.get(&download_url).send().await.map_err(|err| {
            MeloError::Message(format!(
                "font_catalog_download_failed: 无法拉取「{}」，请检查网络或手动下载后上传（{err}）",
                spec.name
            ))
        })?;
        if !resp.status().is_success() {
            return Err(MeloError::Message(format!(
                "font_catalog_download_failed: 拉取「{}」返回 HTTP {}，可手动下载后上传",
                spec.name,
                resp.status()
            )));
        }

        if let Some(content_len) = resp.content_length()
            && content_len as usize > MAX_CUSTOM_FONT_BYTES
        {
            return Err(MeloError::Message(format!(
                "font_file_too_large: max {} MiB",
                MAX_CUSTOM_FONT_BYTES / (1024 * 1024)
            )));
        }

        let mut bytes = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|err| {
                MeloError::Message(format!("font_catalog_download_failed: 读取流失败 ({err})"))
            })?;
            if bytes.len().saturating_add(chunk.len()) > MAX_CUSTOM_FONT_BYTES {
                return Err(MeloError::Message(format!(
                    "font_file_too_large: max {} MiB",
                    MAX_CUSTOM_FONT_BYTES / (1024 * 1024)
                )));
            }
            bytes.extend_from_slice(&chunk);
        }

        let font_bytes = extract_font_payload(&bytes, spec.zip_entry)?;
        self.store_font_bytes(spec.name, "catalog", Some(spec.key), &font_bytes)
            .await
    }

    async fn store_font_bytes(
        &self,
        display_name: &str,
        source: &str,
        catalog_key: Option<&str>,
        bytes: &[u8],
    ) -> MeloResult<CustomFontRecord> {
        let detected = detect_and_validate_font(bytes)?;
        let blob = self
            .blobs
            .put_blob(BlobKind::CustomFont, detected.mime, bytes)
            .await?;

        let pool = connect(&self.settings).await?;
        // 若同一内容 SHA-256 已有自定义字体记录，直接更新展示名并幂等复用，避免重复条目
        if let Some(existing) = sqlx::query(
            "SELECT id, name, family, format, source, catalog_key, blob_sha256, size_bytes, created_at, updated_at
             FROM custom_fonts
             WHERE blob_sha256 = ?
             LIMIT 1",
        )
        .bind(&blob.sha256)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        {
            return map_font_row(&existing);
        }

        let short_hash: String = blob.sha256.chars().take(12).collect();
        let family = format!("MeloCustomFont-{short_hash}");
        let now = crate::core::db::now_text();
        let size_i64 = i64::try_from(blob.size_bytes).unwrap_or(i64::MAX);

        let inserted = sqlx::query(
            "INSERT INTO custom_fonts (name, family, format, source, catalog_key, blob_sha256, size_bytes, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(display_name)
        .bind(&family)
        .bind(detected.format)
        .bind(source)
        .bind(catalog_key)
        .bind(&blob.sha256)
        .bind(size_i64)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let id = inserted.last_insert_rowid();
        Ok(CustomFontRecord {
            id,
            name: display_name.to_string(),
            family,
            format: detected.format.to_string(),
            source: source.to_string(),
            catalog_key: catalog_key.map(ToString::to_string),
            blob_sha256: blob.sha256,
            size_bytes: blob.size_bytes,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// 按 ID 查询单条自定义字体元数据。
    pub async fn get_font(&self, id: i64) -> MeloResult<Option<CustomFontRecord>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT id, name, family, format, source, catalog_key, blob_sha256, size_bytes, created_at, updated_at
             FROM custom_fonts
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        row.as_ref().map(map_font_row).transpose()
    }

    /// 读取指定字体的元数据与完整字节内容（用于不可变缓存分发）。
    pub async fn read_font_file(
        &self,
        id: i64,
    ) -> MeloResult<Option<(CustomFontRecord, BlobRecord, Vec<u8>)>> {
        let Some(font) = self.get_font(id).await? else {
            return Ok(None);
        };
        let Some((blob, bytes)) = self.blobs.read_blob(&font.blob_sha256).await? else {
            return Ok(None);
        };
        Ok(Some((font, blob, bytes)))
    }

    /// 删除指定自定义字体记录（底层无引用 Blob 由孤儿 GC 安全回收）。
    pub async fn delete_font(&self, id: i64) -> MeloResult<bool> {
        let pool = connect(&self.settings).await?;
        let result = sqlx::query("DELETE FROM custom_fonts WHERE id = ?")
            .bind(id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(result.rows_affected() > 0)
    }

    /// 读取指定命名空间的通用跨端用户偏好 JSON。
    ///
    /// # 参数
    /// - `namespace`：偏好命名空间（如 `player_skin`）
    ///
    /// # 返回值
    /// - `MeloResult<Option<UserPreferenceRecord>>`：找到时返回偏好快照
    pub async fn get_user_preference(
        &self,
        namespace: &str,
    ) -> MeloResult<Option<UserPreferenceRecord>> {
        let ns = validate_preference_namespace(namespace)?;
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT namespace, payload_json, updated_at FROM user_preferences WHERE namespace = ?",
        )
        .bind(&ns)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let Some(row) = row else {
            return Ok(None);
        };
        let payload_json: String = row
            .try_get("payload_json")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let updated_at: String = row
            .try_get("updated_at")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let payload: serde_json::Value = serde_json::from_str(&payload_json)
            .map_err(|err| MeloError::Message(format!("invalid_stored_preference_json: {err}")))?;

        Ok(Some(UserPreferenceRecord {
            namespace: ns,
            payload,
            updated_at,
        }))
    }

    /// 保存或更新指定命名空间的通用跨端用户偏好 JSON。
    ///
    /// # 参数
    /// - `namespace`：偏好命名空间（如 `player_skin`）
    /// - `payload`：任意 JSON 对象载荷（最大 128 KiB）
    ///
    /// # 返回值
    /// - `MeloResult<UserPreferenceRecord>`：保存后的偏好记录
    pub async fn upsert_user_preference(
        &self,
        namespace: &str,
        payload: serde_json::Value,
    ) -> MeloResult<UserPreferenceRecord> {
        let ns = validate_preference_namespace(namespace)?;
        if !payload.is_object() {
            return Err(MeloError::Message(
                "preference_payload_must_be_object".to_string(),
            ));
        }
        let serialized = serde_json::to_string(&payload)
            .map_err(|err| MeloError::Message(format!("serialize_preference_failed: {err}")))?;
        if serialized.len() > MAX_USER_PREFERENCE_BYTES {
            return Err(MeloError::Message(
                "preference_payload_too_large".to_string(),
            ));
        }

        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO user_preferences (namespace, payload_json, updated_at)
             VALUES (?, ?, ?)
             ON CONFLICT(namespace) DO UPDATE SET
                 payload_json = excluded.payload_json,
                 updated_at = excluded.updated_at",
        )
        .bind(&ns)
        .bind(&serialized)
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(UserPreferenceRecord {
            namespace: ns,
            payload,
            updated_at: now,
        })
    }
}

fn map_font_row(row: &sqlx::sqlite::SqliteRow) -> MeloResult<CustomFontRecord> {
    Ok(CustomFontRecord {
        id: row
            .try_get("id")
            .map_err(|e| MeloError::Message(e.to_string()))?,
        name: row
            .try_get("name")
            .map_err(|e| MeloError::Message(e.to_string()))?,
        family: row
            .try_get("family")
            .map_err(|e| MeloError::Message(e.to_string()))?,
        format: row
            .try_get("format")
            .map_err(|e| MeloError::Message(e.to_string()))?,
        source: row
            .try_get("source")
            .map_err(|e| MeloError::Message(e.to_string()))?,
        catalog_key: row
            .try_get("catalog_key")
            .map_err(|e| MeloError::Message(e.to_string()))?,
        blob_sha256: row
            .try_get("blob_sha256")
            .map_err(|e| MeloError::Message(e.to_string()))?,
        size_bytes: u64::try_from(
            row.try_get::<i64, _>("size_bytes")
                .map_err(|e| MeloError::Message(e.to_string()))?,
        )
        .unwrap_or(0),
        created_at: row
            .try_get("created_at")
            .map_err(|e| MeloError::Message(e.to_string()))?,
        updated_at: row
            .try_get("updated_at")
            .map_err(|e| MeloError::Message(e.to_string()))?,
    })
}

#[cfg(test)]
mod tests;
