use sea_orm::ActiveValue::Set;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseBackend, EntityTrait, IntoActiveModel,
    QueryFilter, QueryOrder, Statement,
};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::db::entities::{albums, artists, artwork_refs, songs};
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::domain::library::cover_cache::CoverCache;
use crate::domain::library::lyrics::{parse_lyrics_timeline, timed_lines_to_json};
use crate::domain::library::metadata::SongMetadata;
use crate::domain::playlist::query::SmartQuery;

/// 扫描后返回给调用方的歌曲摘要。
#[derive(Debug, Clone)]
pub struct SongRecord {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家名（可能为空）。
    pub artist: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词文本。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
}

/// 构造曲目内容快照时所需的歌曲详情记录。
#[derive(Debug, Clone)]
pub struct TrackContentRecord {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 文件路径。
    pub path: String,
    /// 标题。
    pub title: String,
    /// 艺术家名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 时长秒数。
    pub duration_seconds: Option<f64>,
    /// 原始歌词文本。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 歌词格式。
    pub lyrics_format: Option<String>,
    /// 时间轴 JSON 缓存。
    pub timed_lines_json: Option<String>,
    /// 文件修改时间戳。
    pub file_mtime: i64,
    /// 数据库更新时间文本。
    pub updated_at: String,
}

/// 封面引用记录。
#[derive(Debug, Clone)]
pub struct ArtworkRefRecord {
    /// 来源类型。
    pub source_kind: String,
    /// 来源路径。
    pub source_path: Option<String>,
    /// 缓存相对路径。
    pub cache_path: Option<String>,
    /// 内容哈希。
    pub hash: Option<String>,
    /// MIME。
    pub mime: Option<String>,
}

/// 组织文件时使用的候选歌曲上下文。
#[derive(Debug, Clone)]
pub struct OrganizeCandidate {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 原始文件路径。
    pub source_path: String,
    /// 标题。
    pub title: String,
    /// 艺术家。
    pub artist: Option<String>,
    /// 关联的静态歌单名称。
    pub static_playlists: Vec<String>,
}

/// 面向媒体库持久化的仓储。
#[derive(Clone)]
pub struct LibraryRepository {
    settings: Settings,
}

impl LibraryRepository {
    /// 创建新的仓储对象。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：仓储对象
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    /// 确保艺术家记录存在。
    ///
    /// # 参数
    /// - `connection`：数据库连接
    /// - `artist_name`：艺术家名称
    ///
    /// # 返回值
    /// - `MeloResult<Option<i64>>`：存在时返回艺术家 ID
    async fn ensure_artist(
        connection: &sea_orm::DatabaseConnection,
        artist_name: Option<&str>,
    ) -> MeloResult<Option<i64>> {
        let Some(artist_name) = artist_name.filter(|name| !name.is_empty()) else {
            return Ok(None);
        };

        let existing = artists::Entity::find()
            .filter(artists::Column::Name.eq(artist_name))
            .one(connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        if let Some(model) = existing {
            return Ok(Some(model.id));
        }

        let now = crate::core::db::now_text();
        let artist = artists::ActiveModel {
            name: Set(artist_name.to_string()),
            sort_name: Set(Some(artist_name.to_string())),
            search_name: Set(artist_name.to_lowercase()),
            created_at: Set(now.clone()),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(connection)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(Some(artist.id))
    }

    /// 确保专辑记录存在。
    ///
    /// # 参数
    /// - `connection`：数据库连接
    /// - `album_title`：专辑标题
    /// - `artist_id`：专辑艺术家 ID
    ///
    /// # 返回值
    /// - `MeloResult<Option<i64>>`：存在时返回专辑 ID
    async fn ensure_album(
        connection: &sea_orm::DatabaseConnection,
        album_title: Option<&str>,
        artist_id: Option<i64>,
    ) -> MeloResult<Option<i64>> {
        let Some(album_title) = album_title.filter(|title| !title.is_empty()) else {
            return Ok(None);
        };

        let existing = albums::Entity::find()
            .filter(albums::Column::Title.eq(album_title))
            .one(connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        if let Some(model) = existing {
            return Ok(Some(model.id));
        }

        let now = crate::core::db::now_text();
        let album = albums::ActiveModel {
            title: Set(album_title.to_string()),
            album_artist_id: Set(artist_id),
            year: Set(None),
            source_dir: Set(None),
            created_at: Set(now.clone()),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(connection)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(Some(album.id))
    }

    /// 读取文件大小和修改时间。
    ///
    /// # 参数
    /// - `path`：音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<(i64, i64)>`：文件大小与修改时间
    fn file_stats(path: &std::path::Path) -> MeloResult<(i64, i64)> {
        let metadata =
            std::fs::metadata(path).map_err(|err| MeloError::Message(err.to_string()))?;
        let file_size =
            i64::try_from(metadata.len()).map_err(|err| MeloError::Message(err.to_string()))?;
        let file_mtime = metadata
            .modified()
            .ok()
            .and_then(|mtime| mtime.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or_default();
        Ok((file_size, file_mtime))
    }
    /// 按需替换歌曲封面引用，并写入内容寻址缓存。
    ///
    /// # 参数
    /// - `connection`：数据库连接
    /// - `settings`：全局配置（用于定位 covers 目录）
    /// - `song_id`：歌曲 ID
    /// - `metadata`：歌曲元数据
    /// - `cover_path`：外置封面路径
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果
    async fn replace_artwork_ref(
        connection: &sea_orm::DatabaseConnection,
        settings: &Settings,
        song_id: i64,
        metadata: &SongMetadata,
        cover_path: Option<&std::path::Path>,
    ) -> MeloResult<()> {
        artwork_refs::Entity::delete_many()
            .filter(artwork_refs::Column::OwnerKind.eq("song"))
            .filter(artwork_refs::Column::OwnerId.eq(song_id))
            .exec(connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let now = crate::core::db::now_text();
        let cache = CoverCache::from_settings(settings);

        if let Some(cover_path) = cover_path {
            let bytes =
                std::fs::read(cover_path).map_err(|err| MeloError::Message(err.to_string()))?;
            let mime_hint = mime_guess::from_path(cover_path)
                .first_raw()
                .map(|value| value.to_string());
            let stored = cache.store_bytes(&bytes, mime_hint.as_deref())?;
            artwork_refs::ActiveModel {
                owner_kind: Set("song".to_string()),
                owner_id: Set(song_id),
                source_kind: Set("sidecar".to_string()),
                source_path: Set(Some(cover_path.to_string_lossy().into_owned())),
                embedded_song_id: Set(None),
                mime: Set(Some(stored.mime)),
                cache_path: Set(Some(stored.relative_path)),
                hash: Set(Some(stored.hash)),
                updated_at: Set(now),
                ..Default::default()
            }
            .insert(connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        } else if let Some(embedded_artwork) = &metadata.embedded_artwork {
            let stored =
                cache.store_bytes(&embedded_artwork.bytes, embedded_artwork.mime.as_deref())?;
            artwork_refs::ActiveModel {
                owner_kind: Set("song".to_string()),
                owner_id: Set(song_id),
                source_kind: Set("embedded".to_string()),
                source_path: Set(None),
                embedded_song_id: Set(Some(song_id)),
                mime: Set(Some(stored.mime)),
                cache_path: Set(Some(stored.relative_path)),
                hash: Set(Some(stored.hash)),
                updated_at: Set(now),
                ..Default::default()
            }
            .insert(connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        Ok(())
    }

    /// 将扫描到的歌曲写入数据库。
    ///
    /// # 参数
    /// - `path`：音频文件路径
    /// - `metadata`：歌曲元数据
    /// - `lyrics_source_path`：歌词 sidecar 路径
    /// - `cover_path`：封面 sidecar 路径
    ///
    /// # 返回值
    /// - `MeloResult<i64>`：写入后的歌曲 ID
    pub async fn upsert_song(
        &self,
        path: &std::path::Path,
        metadata: &SongMetadata,
        lyrics_source_path: Option<&str>,
        cover_path: Option<&std::path::Path>,
    ) -> MeloResult<i64> {
        let connection = connect(&self.settings).await?;
        let artist_id = Self::ensure_artist(&connection, metadata.artist.as_deref()).await?;
        let album_id =
            Self::ensure_album(&connection, metadata.album.as_deref(), artist_id).await?;
        let (file_size, file_mtime) = Self::file_stats(path)?;
        let path_text = path.to_string_lossy().into_owned();
        let now = crate::core::db::now_text();
        let lyrics_updated_at = metadata.lyrics.as_ref().map(|_| now.clone());
        let timed_lines_json = metadata.lyrics.as_ref().and_then(|raw| {
            let lines = parse_lyrics_timeline(raw);
            if lines.is_empty() {
                None
            } else {
                timed_lines_to_json(&lines).ok()
            }
        });

        let existing = songs::Entity::find()
            .filter(songs::Column::Path.eq(path_text.clone()))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let song_id = if let Some(existing) = existing {
            let mut active_model: songs::ActiveModel = existing.into_active_model();
            active_model.title = Set(metadata.title.clone());
            active_model.artist_id = Set(artist_id);
            active_model.album_id = Set(album_id);
            active_model.track_no = Set(metadata.track_no.map(i64::from));
            active_model.disc_no = Set(metadata.disc_no.map(i64::from));
            active_model.duration_seconds = Set(metadata.duration_seconds);
            active_model.genre = Set(metadata.genre.clone());
            active_model.lyrics = Set(metadata.lyrics.clone());
            active_model.lyrics_source_kind = Set(metadata.lyrics_source_kind.as_str().to_string());
            active_model.lyrics_source_path = Set(lyrics_source_path.map(ToString::to_string));
            active_model.lyrics_format = Set(metadata.lyrics_format.clone());
            active_model.lyrics_updated_at = Set(lyrics_updated_at.clone());
            active_model.timed_lines_json = Set(timed_lines_json.clone());
            active_model.format = Set(metadata.format.clone());
            active_model.bitrate = Set(metadata.bitrate.map(i64::from));
            active_model.sample_rate = Set(metadata.sample_rate.map(i64::from));
            active_model.bit_depth = Set(metadata.bit_depth.map(i64::from));
            active_model.channels = Set(metadata.channels.map(i64::from));
            active_model.file_size = Set(file_size);
            active_model.file_mtime = Set(file_mtime);
            active_model.scanned_at = Set(now.clone());
            active_model.updated_at = Set(now.clone());
            active_model
                .update(&connection)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
                .id
        } else {
            songs::ActiveModel {
                path: Set(path_text),
                title: Set(metadata.title.clone()),
                artist_id: Set(artist_id),
                album_id: Set(album_id),
                track_no: Set(metadata.track_no.map(i64::from)),
                disc_no: Set(metadata.disc_no.map(i64::from)),
                duration_seconds: Set(metadata.duration_seconds),
                genre: Set(metadata.genre.clone()),
                lyrics: Set(metadata.lyrics.clone()),
                lyrics_source_kind: Set(metadata.lyrics_source_kind.as_str().to_string()),
                lyrics_source_path: Set(lyrics_source_path.map(ToString::to_string)),
                lyrics_format: Set(metadata.lyrics_format.clone()),
                lyrics_updated_at: Set(lyrics_updated_at),
                timed_lines_json: Set(timed_lines_json),
                format: Set(metadata.format.clone()),
                bitrate: Set(metadata.bitrate.map(i64::from)),
                sample_rate: Set(metadata.sample_rate.map(i64::from)),
                bit_depth: Set(metadata.bit_depth.map(i64::from)),
                channels: Set(metadata.channels.map(i64::from)),
                file_size: Set(file_size),
                file_mtime: Set(file_mtime),
                added_at: Set(now.clone()),
                scanned_at: Set(now.clone()),
                organized_at: Set(None),
                last_organize_rule: Set(None),
                updated_at: Set(now.clone()),
                ..Default::default()
            }
            .insert(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .id
        };
        if cover_path.is_some() || metadata.embedded_artwork.is_some() {
            Self::replace_artwork_ref(&connection, &self.settings, song_id, metadata, cover_path)
                .await?;
        }

        Ok(song_id)
    }

    /// 列出全部歌曲摘要。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SongRecord>>`：歌曲列表
    pub async fn list_songs(&self) -> MeloResult<Vec<SongRecord>> {
        let connection = connect(&self.settings).await?;
        let models = songs::Entity::find()
            .order_by_asc(songs::Column::Id)
            .all(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        // 预取艺术家名映射，避免逐首 N+1。
        let artist_ids: Vec<i64> = models
            .iter()
            .filter_map(|m| m.artist_id)
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        let mut artist_map: std::collections::HashMap<i64, String> =
            std::collections::HashMap::new();
        if !artist_ids.is_empty() {
            let artists = artists::Entity::find()
                .filter(artists::Column::Id.is_in(artist_ids))
                .all(&connection)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            for a in artists {
                artist_map.insert(a.id, a.name);
            }
        }

        Ok(models
            .into_iter()
            .map(|model| SongRecord {
                id: model.id,
                title: model.title,
                artist: model
                    .artist_id
                    .and_then(|aid| artist_map.get(&aid).cloned()),
                duration_seconds: model.duration_seconds,
                lyrics: model.lyrics,
                lyrics_source_kind: model.lyrics_source_kind,
            })
            .collect())
    }

    /// 按文件路径顺序返回对应歌曲 ID。
    ///
    /// # 参数
    /// - `paths`：文件路径列表
    ///
    /// # 返回值
    /// - `MeloResult<Vec<i64>>`：对应歌曲 ID 列表
    pub async fn song_ids_by_paths(&self, paths: &[std::path::PathBuf]) -> MeloResult<Vec<i64>> {
        let connection = connect(&self.settings).await?;
        let mut song_ids = Vec::with_capacity(paths.len());

        for path in paths {
            let path_text = path.to_string_lossy().into_owned();
            let song = songs::Entity::find()
                .filter(songs::Column::Path.eq(path_text.clone()))
                .one(&connection)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
                .ok_or_else(|| MeloError::Message(format!("未找到歌曲: {path_text}")))?;
            song_ids.push(song.id);
        }

        Ok(song_ids)
    }

    /// 按歌曲 ID 顺序构造播放器队列项。
    ///
    /// # 参数
    /// - `song_ids`：歌曲 ID 列表
    ///
    /// # 返回值
    /// - `MeloResult<Vec<QueueItem>>`：播放器队列项列表
    pub async fn queue_items_by_song_ids(&self, song_ids: &[i64]) -> MeloResult<Vec<QueueItem>> {
        let connection = connect(&self.settings).await?;
        let mut items = Vec::with_capacity(song_ids.len());

        for song_id in song_ids {
            let song = songs::Entity::find_by_id(*song_id)
                .one(&connection)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
                .ok_or_else(|| MeloError::Message(format!("未找到歌曲: {song_id}")))?;
            items.push(QueueItem {
                song_id: song.id,
                path: song.path,
                title: song.title,
                duration_seconds: song.duration_seconds,
            });
        }

        Ok(items)
    }

    /// 按歌曲 ID 查询封面引用。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<Option<ArtworkRefRecord>>`：封面引用记录
    pub async fn artwork_for_song(&self, song_id: i64) -> MeloResult<Option<ArtworkRefRecord>> {
        let connection = connect(&self.settings).await?;
        let record = artwork_refs::Entity::find()
            .filter(artwork_refs::Column::OwnerKind.eq("song"))
            .filter(artwork_refs::Column::OwnerId.eq(song_id))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(record.map(|model| ArtworkRefRecord {
            source_kind: model.source_kind,
            source_path: model.source_path,
            cache_path: model.cache_path,
            hash: model.hash,
            mime: model.mime,
        }))
    }

    /// 解析歌曲封面字节（完整图或缩略图）。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `size`：`thumb` 或 `full`
    ///
    /// # 返回值
    /// - `MeloResult<Option<crate::domain::library::cover_cache::CoverBytes>>`：命中时返回字节
    pub async fn artwork_bytes_for_song(
        &self,
        song_id: i64,
        size: &str,
    ) -> MeloResult<Option<crate::domain::library::cover_cache::CoverBytes>> {
        let Some(record) = self.artwork_for_song(song_id).await? else {
            return Ok(None);
        };
        let cache = CoverCache::from_settings(&self.settings);
        let size = size.trim().to_ascii_lowercase();

        // 优先走内容寻址缓存；缺失时回退 sidecar 原路径并回填。
        if let Some(cache_path) = record.cache_path.as_deref() {
            let abs = cache.absolute_path(cache_path);
            if abs.exists() {
                if size == "thumb" {
                    let hash = record.hash.clone().unwrap_or_else(|| {
                        std::path::Path::new(cache_path)
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or("unknown")
                            .to_string()
                    });
                    return Ok(Some(cache.read_or_create_thumb(&hash, cache_path)?));
                }
                return Ok(Some(cache.read_full(cache_path, record.mime.as_deref())?));
            }
        }

        if let Some(source_path) = record.source_path.as_deref() {
            let bytes =
                std::fs::read(source_path).map_err(|err| MeloError::Message(err.to_string()))?;
            let stored = cache.store_bytes(&bytes, record.mime.as_deref())?;
            // 尽力回填 DB 引用；失败不阻断本次响应。
            let _ = self
                .backfill_artwork_cache(song_id, &stored.relative_path, &stored.hash, &stored.mime)
                .await;
            if size == "thumb" {
                return Ok(Some(
                    cache.read_or_create_thumb(&stored.hash, &stored.relative_path)?,
                ));
            }
            return Ok(Some(crate::domain::library::cover_cache::CoverBytes {
                bytes,
                mime: stored.mime,
                hash: Some(stored.hash),
            }));
        }

        Ok(None)
    }

    /// 回填封面缓存字段。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `cache_path`：相对缓存路径
    /// - `hash`：内容哈希
    /// - `mime`：MIME
    ///
    /// # 返回值
    /// - `MeloResult<()>`：更新结果
    async fn backfill_artwork_cache(
        &self,
        song_id: i64,
        cache_path: &str,
        hash: &str,
        mime: &str,
    ) -> MeloResult<()> {
        let connection = connect(&self.settings).await?;
        let Some(model) = artwork_refs::Entity::find()
            .filter(artwork_refs::Column::OwnerKind.eq("song"))
            .filter(artwork_refs::Column::OwnerId.eq(song_id))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
        else {
            return Ok(());
        };
        let mut active = model.into_active_model();
        active.cache_path = Set(Some(cache_path.to_string()));
        active.hash = Set(Some(hash.to_string()));
        active.mime = Set(Some(mime.to_string()));
        active.updated_at = Set(crate::core::db::now_text());
        active
            .update(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 列出库中仍被引用的封面 hash。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<String>>`：hash 列表
    pub async fn list_artwork_hashes(&self) -> MeloResult<Vec<String>> {
        let connection = connect(&self.settings).await?;
        let rows = artwork_refs::Entity::find()
            .all(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(rows.into_iter().filter_map(|row| row.hash).collect())
    }

    /// 按歌曲 ID 读取曲目内容快照所需的歌曲详情。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<Option<TrackContentRecord>>`：命中时返回歌曲详情
    pub async fn track_content(&self, song_id: i64) -> MeloResult<Option<TrackContentRecord>> {
        let connection = connect(&self.settings).await?;
        let song = songs::Entity::find_by_id(song_id)
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let Some(model) = song else {
            return Ok(None);
        };

        let artist = match model.artist_id {
            Some(artist_id) => artists::Entity::find_by_id(artist_id)
                .one(&connection)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
                .map(|artist| artist.name),
            None => None,
        };
        let album = match model.album_id {
            Some(album_id) => albums::Entity::find_by_id(album_id)
                .one(&connection)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
                .map(|album| album.title),
            None => None,
        };

        Ok(Some(TrackContentRecord {
            song_id: model.id,
            path: model.path,
            title: model.title,
            artist,
            album,
            duration_seconds: model.duration_seconds,
            lyrics: model.lyrics,
            lyrics_source_kind: model.lyrics_source_kind,
            lyrics_format: model.lyrics_format,
            timed_lines_json: model.timed_lines_json,
            file_mtime: model.file_mtime,
            updated_at: model.updated_at,
        }))
    }

    /// 更新歌曲歌词与时间轴缓存（在线抓取后回写）。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `lyrics`：原始歌词文本
    /// - `lyrics_source_kind`：来源类型字符串
    /// - `lyrics_source_path`：来源标识（如 provider 名）
    /// - `lyrics_format`：歌词格式
    /// - `timed_lines_json`：时间轴 JSON
    ///
    /// # 返回值
    /// - `MeloResult<()>`：更新结果
    pub async fn update_song_lyrics(
        &self,
        song_id: i64,
        lyrics: Option<String>,
        lyrics_source_kind: &str,
        lyrics_source_path: Option<String>,
        lyrics_format: Option<String>,
        timed_lines_json: Option<String>,
    ) -> MeloResult<()> {
        let connection = connect(&self.settings).await?;
        let song = songs::Entity::find_by_id(song_id)
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message(format!("song_not_found:{song_id}")))?;

        let now = crate::core::db::now_text();
        let mut active_model: songs::ActiveModel = song.into_active_model();
        active_model.lyrics = Set(lyrics.clone());
        active_model.lyrics_source_kind = Set(lyrics_source_kind.to_string());
        active_model.lyrics_source_path = Set(lyrics_source_path);
        active_model.lyrics_format = Set(lyrics_format);
        active_model.lyrics_updated_at = Set(lyrics.as_ref().map(|_| now.clone()));
        active_model.timed_lines_json = Set(timed_lines_json);
        active_model.updated_at = Set(now);
        active_model
            .update(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 按 smart query 统计歌曲数量。
    ///
    /// # 参数
    /// - `query`：结构化查询
    ///
    /// # 返回值
    /// - `MeloResult<usize>`：命中数量
    pub async fn count_by_query(&self, query: &SmartQuery) -> MeloResult<usize> {
        Ok(self.list_by_query(query).await?.len())
    }

    /// 按 smart query 列出歌曲。
    ///
    /// # 参数
    /// - `query`：结构化查询
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SongRecord>>`：命中的歌曲
    pub async fn list_by_query(&self, query: &SmartQuery) -> MeloResult<Vec<SongRecord>> {
        let connection = connect(&self.settings).await?;
        let (where_sql, params) = crate::domain::library::query::build_song_search_sql(query);
        let sql = format!(
            "SELECT songs.id, songs.title, songs.lyrics, songs.lyrics_source_kind,
                    songs.duration_seconds, artists.name AS artist
             FROM songs
             LEFT JOIN artists ON artists.id = songs.artist_id
             LEFT JOIN albums ON albums.id = songs.album_id
             WHERE {where_sql}
             ORDER BY songs.id ASC"
        );

        let rows = connection
            .query_all(Statement::from_sql_and_values(
                DatabaseBackend::Sqlite,
                sql,
                params.into_iter().map(Into::into).collect::<Vec<_>>(),
            ))
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(SongRecord {
                    id: row.try_get("", "id")?,
                    title: row.try_get("", "title")?,
                    artist: row.try_get("", "artist").ok(),
                    duration_seconds: row.try_get("", "duration_seconds").ok(),
                    lyrics: row.try_get("", "lyrics")?,
                    lyrics_source_kind: row.try_get("", "lyrics_source_kind")?,
                })
            })
            .collect::<Result<Vec<_>, sea_orm::DbErr>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 读取 organize 候选歌曲。
    ///
    /// # 参数
    /// - `song_id`：可选歌曲 ID 过滤
    ///
    /// # 返回值
    /// - `MeloResult<Vec<OrganizeCandidate>>`：候选列表
    pub async fn organize_candidates(
        &self,
        song_id: Option<i64>,
    ) -> MeloResult<Vec<OrganizeCandidate>> {
        let connection = connect(&self.settings).await?;
        let base_sql = if song_id.is_some() {
            "SELECT songs.id, songs.path, songs.title, artists.name
             FROM songs
             LEFT JOIN artists ON artists.id = songs.artist_id
             WHERE songs.id = ?
             ORDER BY songs.id ASC"
        } else {
            "SELECT songs.id, songs.path, songs.title, artists.name
             FROM songs
             LEFT JOIN artists ON artists.id = songs.artist_id
             ORDER BY songs.id ASC"
        };

        let rows = if let Some(song_id) = song_id {
            connection
                .query_all(Statement::from_sql_and_values(
                    DatabaseBackend::Sqlite,
                    base_sql.to_string(),
                    [song_id.into()],
                ))
                .await
        } else {
            connection
                .query_all(Statement::from_string(
                    DatabaseBackend::Sqlite,
                    base_sql.to_string(),
                ))
                .await
        }
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut candidates = Vec::new();
        for row in rows {
            let song_id: i64 = row
                .try_get("", "id")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let playlist_rows = connection
                .query_all(Statement::from_sql_and_values(
                    DatabaseBackend::Sqlite,
                    "SELECT playlists.name
                     FROM playlist_entries
                     JOIN playlists ON playlists.id = playlist_entries.playlist_id
                     WHERE playlist_entries.song_id = ?
                     ORDER BY playlist_entries.position ASC"
                        .to_string(),
                    [song_id.into()],
                ))
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let static_playlists = playlist_rows
                .into_iter()
                .map(|playlist_row| playlist_row.try_get("", "name"))
                .collect::<Result<Vec<String>, _>>()
                .map_err(|err| MeloError::Message(err.to_string()))?;

            candidates.push(OrganizeCandidate {
                song_id,
                source_path: row
                    .try_get("", "path")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                title: row
                    .try_get("", "title")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                artist: row
                    .try_get("", "name")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                static_playlists,
            });
        }

        Ok(candidates)
    }

    /// 记录 organize 后的新路径与规则名。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `target_path`：目标路径
    /// - `rule_name`：命中的规则名
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果
    pub async fn record_organized_path(
        &self,
        song_id: i64,
        target_path: &str,
        rule_name: &str,
    ) -> MeloResult<()> {
        let connection = connect(&self.settings).await?;
        let song = songs::Entity::find_by_id(song_id)
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message(format!("未找到歌曲: {song_id}")))?;
        let now = crate::core::db::now_text();
        let mut active_model: songs::ActiveModel = song.into_active_model();
        active_model.path = Set(target_path.to_string());
        active_model.last_organize_rule = Set(Some(rule_name.to_string()));
        active_model.organized_at = Set(Some(now.clone()));
        active_model.updated_at = Set(now);
        active_model
            .update(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }
}
