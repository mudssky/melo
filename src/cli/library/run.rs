use std::collections::BTreeMap;

use crate::api::library::{
    CustomFieldKeysResponse, DeleteTagResponse, FingerprintCancelResponse,
    FingerprintStatusResponse, LibraryScanRequest, LibraryScanResponse, LibrarySongDetail,
    LibrarySongPage, LibraryStatsResponse, RecognizeCancelResponse, RecognizeStatusResponse,
    SetSongCustomFieldsRequest, SongCustomFieldsResponse, TagListResponse,
};
use crate::cli::args::{
    CoverFormatArg, LibraryCommand, LibraryCoversCommand, LibraryFieldsCommand,
    LibraryFingerprintCommand, LibraryOverlaysCommand, LibraryRecognizeCommand,
    LibrarySidecarsCommand, OrganizeConflictArg, SidecarAfterPackArg, TagsCommand,
};
use crate::cli::client::ApiClient;
use crate::cli::human::{
    render_cover_compress, render_cover_stats, render_duplicates_report, render_fingerprint_status,
    render_library_stats, render_recognize_status, render_sidecar_pack, render_sidecar_preview,
    render_song_detail, render_song_page,
};
use crate::cli::output::{emit_success, emit_with_human};
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::audio_capture::CaptureDevicesResponse;
use crate::domain::library::cover_compress::{
    CompressCoversInput, CompressCoversResult, CoverCompressFormat, CoverLibraryStatsResponse,
    parse_byte_size_spec,
};
use crate::domain::library::fingerprint::{
    DuplicatesReport, FingerprintComputeOptions, FingerprintJobSnapshot,
};
use crate::domain::library::landmark::{
    LandmarkIndexOptions, LandmarkJobSnapshot, RecognizeAudioResponse,
};
use crate::domain::library::organize::{
    OrganizeApplyRequest, OrganizeApplyResponse, OrganizeConflictPolicy, OrganizePresetsResponse,
    OrganizePreviewRequest, OrganizePreviewResponse,
};
use crate::domain::library::sidecar::{
    PackSidecarsInput, PackSidecarsResult, SidecarAfterPackAction, SidecarPackPreview,
};
use crate::domain::library::tags::{
    BatchAssignTagsRequest, BatchAssignTagsResponse, CreateTagRequest, EmbedSongAllResult,
    EnrichedSongQueryResponse, MergeTagsRequest, MergeTagsResponse, ModifySongsRequest,
    ModifySongsResponse, TagSummary, UpdateTagRequest,
};
use crate::domain::storage::{
    OverlayWritebackInput, OverlayWritebackResult, SongOverlayListResponse,
};

/// 执行 library 子命令，统一经 daemon HTTP 面落地。
///
/// # 参数
/// - `command`：library 子命令
/// - `client`：已发现 / 已拉起的 daemon 客户端
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub async fn run_library_command(command: LibraryCommand, client: &ApiClient) -> MeloResult<()> {
    match command {
        LibraryCommand::Scan { path } => {
            let response: LibraryScanResponse = client
                .post_json_data(
                    "/api/library/scan",
                    serde_json::json!(LibraryScanRequest { path }),
                )
                .await?;
            emit_success(&response)?;
        }
        LibraryCommand::List { limit, offset } => {
            let mut path = "/api/library/songs".to_string();
            append_page_query(&mut path, limit, offset);
            let response: LibrarySongPage = client.get_json(&path).await?;
            emit_with_human(&response, render_song_page)?;
        }
        LibraryCommand::Search { query } => {
            let mut url = reqwest::Url::parse(&format!("{}/api/library/search", client.base_url()))
                .map_err(|err| MeloError::Message(err.to_string()))?;
            url.query_pairs_mut().append_pair("query", &query);
            let response: LibrarySongPage = client
                .get_json(&format!(
                    "/api/library/search?{}",
                    url.query().unwrap_or_default()
                ))
                .await?;
            emit_with_human(&response, render_song_page)?;
        }
        LibraryCommand::Show { id } => {
            let response: LibrarySongDetail =
                client.get_json(&format!("/api/library/songs/{id}")).await?;
            emit_with_human(&response, render_song_detail)?;
        }
        LibraryCommand::Stats => {
            let response: LibraryStatsResponse = client.get_json("/api/library/stats").await?;
            emit_with_human(&response, render_library_stats)?;
        }
        LibraryCommand::Covers { command } => match command {
            LibraryCoversCommand::Stats {
                min_bytes,
                root_id,
                no_backfill,
                top_limit,
            } => {
                let parsed_min = parse_byte_size_spec(&min_bytes).map_err(MeloError::Message)?;
                let mut pairs = vec![
                    format!("min_bytes={parsed_min}"),
                    format!("backfill_metadata={}", !no_backfill),
                    format!("top_limit={top_limit}"),
                ];
                if let Some(rid) = root_id {
                    pairs.push(format!("root_id={rid}"));
                }
                let path = format!("/api/library/covers/stats?{}", pairs.join("&"));
                let response: CoverLibraryStatsResponse = client.get_json(&path).await?;
                emit_with_human(&response, render_cover_stats)?;
            }
            LibraryCoversCommand::Compress {
                min_bytes,
                max_dim,
                quality,
                image_format,
                root_id,
                song_id,
                limit,
                apply,
            } => {
                let parsed_min = parse_byte_size_spec(&min_bytes).map_err(MeloError::Message)?;
                let input = CompressCoversInput {
                    min_bytes: parsed_min,
                    max_dim,
                    quality,
                    format: match image_format {
                        CoverFormatArg::Auto => CoverCompressFormat::Auto,
                        CoverFormatArg::Jpeg => CoverCompressFormat::Jpeg,
                        CoverFormatArg::Png => CoverCompressFormat::Png,
                    },
                    root_id,
                    song_ids: (!song_id.is_empty()).then_some(song_id),
                    limit,
                    dry_run: !apply,
                };
                let response: CompressCoversResult = client
                    .post_json_data("/api/library/covers/compress", serde_json::json!(input))
                    .await?;
                emit_with_human(&response, render_cover_compress)?;
            }
        },
        LibraryCommand::Sidecars { command } => match command {
            LibrarySidecarsCommand::Scan { root_id, limit } => {
                let mut path = "/api/library/sidecars/scan".to_string();
                let mut pairs = Vec::new();
                if let Some(root_id) = root_id {
                    pairs.push(format!("root_id={root_id}"));
                }
                if let Some(limit) = limit {
                    pairs.push(format!("limit={limit}"));
                }
                if !pairs.is_empty() {
                    path.push('?');
                    path.push_str(&pairs.join("&"));
                }
                let response: SidecarPackPreview = client.get_json(&path).await?;
                emit_with_human(&response, render_sidecar_preview)?;
            }
            LibrarySidecarsCommand::Pack {
                root_id,
                song_id,
                dry_run,
                after,
                no_lyrics,
                no_cover,
                overwrite_embedded,
            } => {
                let input = PackSidecarsInput {
                    song_ids: (!song_id.is_empty()).then_some(song_id),
                    root_id,
                    pack_lyrics: !no_lyrics,
                    pack_cover: !no_cover,
                    overwrite_embedded,
                    after_pack: match after {
                        SidecarAfterPackArg::Keep => SidecarAfterPackAction::Keep,
                        SidecarAfterPackArg::Trash => SidecarAfterPackAction::Trash,
                    },
                    dry_run,
                };
                let response: PackSidecarsResult = client
                    .post_json_data("/api/library/sidecars/pack", serde_json::json!(input))
                    .await?;
                emit_with_human(&response, render_sidecar_pack)?;
            }
        },
        LibraryCommand::Overlays { command } => match command {
            LibraryOverlaysCommand::List => {
                let response: SongOverlayListResponse =
                    client.get_json("/api/storage/overlays").await?;
                emit_success(&response)?;
            }
            LibraryOverlaysCommand::Writeback {
                song_id,
                dry_run,
                no_gc,
            } => {
                let input = OverlayWritebackInput {
                    song_ids: (!song_id.is_empty()).then_some(song_id),
                    gc_orphans: !no_gc,
                    dry_run,
                };
                let response: OverlayWritebackResult = client
                    .post_json_data("/api/storage/overlays/writeback", serde_json::json!(input))
                    .await?;
                emit_success(&response)?;
            }
        },
        LibraryCommand::Fingerprint { command } => match command {
            LibraryFingerprintCommand::Status => {
                let response: FingerprintStatusResponse =
                    client.get_json("/api/library/fingerprints/status").await?;
                emit_with_human(&response, render_fingerprint_status)?;
            }
            LibraryFingerprintCommand::Run {
                force,
                root_id,
                limit,
            } => {
                let input = FingerprintComputeOptions {
                    force,
                    root_id,
                    limit,
                };
                let response: FingerprintJobSnapshot = client
                    .post_json_data(
                        "/api/library/fingerprints/compute",
                        serde_json::json!(input),
                    )
                    .await?;
                emit_success(&response)?;
            }
            LibraryFingerprintCommand::Cancel => {
                let response: FingerprintCancelResponse = client
                    .post_json_data("/api/library/fingerprints/cancel", serde_json::json!({}))
                    .await?;
                emit_success(&response)?;
            }
        },
        LibraryCommand::Recognize { command } => match command {
            LibraryRecognizeCommand::Status => {
                let response: RecognizeStatusResponse =
                    client.get_json("/api/library/recognize/status").await?;
                emit_with_human(&response, render_recognize_status)?;
            }
            LibraryRecognizeCommand::Index {
                force,
                root_id,
                limit,
            } => {
                let input = LandmarkIndexOptions {
                    force,
                    root_id,
                    limit,
                };
                let response: LandmarkJobSnapshot = client
                    .post_json_data("/api/library/recognize/index", serde_json::json!(input))
                    .await?;
                emit_success(&response)?;
            }
            LibraryRecognizeCommand::Cancel => {
                let response: RecognizeCancelResponse = client
                    .post_json_data("/api/library/recognize/index/cancel", serde_json::json!({}))
                    .await?;
                emit_success(&response)?;
            }
            LibraryRecognizeCommand::Devices => {
                let response: CaptureDevicesResponse =
                    client.get_json("/api/library/recognize/devices").await?;
                emit_success(&response)?;
            }
            LibraryRecognizeCommand::File { path, top_k } => {
                let file_path = std::path::PathBuf::from(&path);
                let bytes = tokio::fs::read(&file_path).await.map_err(|err| {
                    MeloError::Message(format!("读取音频片段失败 ({path}): {err}"))
                })?;
                let file_name = file_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("clip.wav");
                let mut url = reqwest::Url::parse("http://localhost/api/library/recognize/audio")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                {
                    let mut pairs = url.query_pairs_mut();
                    pairs.append_pair("filename", file_name);
                    pairs.append_pair("top_k", &top_k.clamp(1, 20).to_string());
                }
                let endpoint = match url.query() {
                    Some(q) if !q.is_empty() => format!("/api/library/recognize/audio?{q}"),
                    _ => "/api/library/recognize/audio".to_string(),
                };
                let response: RecognizeAudioResponse = client
                    .post_bytes_data(&endpoint, "application/octet-stream", bytes)
                    .await?;
                emit_success(&response)?;
            }
        },
        LibraryCommand::Duplicates {
            min_similarity,
            include_dismissed,
        } => {
            let path = format!(
                "/api/library/duplicates?min_similarity={min_similarity}&include_dismissed={include_dismissed}"
            );
            let response: DuplicatesReport = client.get_json(&path).await?;
            emit_with_human(&response, render_duplicates_report)?;
        }
        LibraryCommand::Organize {
            presets,
            template,
            root_id,
            target_root_id,
            song_id,
            conflict,
            copy_dir_cover,
            prune_empty_dirs,
            dry_run: _,
            apply,
            limit,
        } => {
            if presets {
                let response: OrganizePresetsResponse =
                    client.get_json("/api/library/organize/presets").await?;
                emit_success(&response)?;
                return Ok(());
            }
            let Some(template) = template
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            else {
                return Err(MeloError::Message(
                    "必须提供 --template <模板>（或先用 --presets 查看内置预设）".to_string(),
                ));
            };
            let conflict_policy = match conflict {
                OrganizeConflictArg::Suffix => OrganizeConflictPolicy::Suffix,
                OrganizeConflictArg::Skip => OrganizeConflictPolicy::Skip,
            };
            let song_ids = (!song_id.is_empty()).then_some(song_id);
            if apply {
                let preview: OrganizePreviewResponse = client
                    .post_json_data(
                        "/api/library/organize/preview",
                        serde_json::json!(OrganizePreviewRequest {
                            template: template.clone(),
                            rules: Vec::new(),
                            root_id,
                            song_ids: song_ids.clone(),
                            target_root_id,
                            conflict_policy,
                            copy_dir_cover,
                            prune_empty_dirs,
                            limit: Some(1),
                        }),
                    )
                    .await?;
                let response: OrganizeApplyResponse = client
                    .post_json_data(
                        "/api/library/organize/apply",
                        serde_json::json!(OrganizeApplyRequest {
                            template,
                            rules: Vec::new(),
                            root_id,
                            song_ids,
                            target_root_id,
                            conflict_policy,
                            copy_dir_cover,
                            prune_empty_dirs,
                            expected_plan_hash: Some(preview.plan_hash),
                        }),
                    )
                    .await?;
                emit_success(&response)?;
            } else {
                let response: OrganizePreviewResponse = client
                    .post_json_data(
                        "/api/library/organize/preview",
                        serde_json::json!(OrganizePreviewRequest {
                            template,
                            rules: Vec::new(),
                            root_id,
                            song_ids,
                            target_root_id,
                            conflict_policy,
                            copy_dir_cover,
                            prune_empty_dirs,
                            limit,
                        }),
                    )
                    .await?;
                emit_success(&response)?;
            }
        }
        LibraryCommand::Ls {
            query,
            sort,
            desc,
            limit,
            offset,
            fields,
        } => {
            let mut url = reqwest::Url::parse(&format!("{}/api/library/query", client.base_url()))
                .map_err(|err| MeloError::Message(err.to_string()))?;
            {
                let mut pairs = url.query_pairs_mut();
                if let Some(q) = query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    pairs.append_pair("query", q);
                }
                if let Some(s) = sort.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    pairs.append_pair("sort_by", s);
                }
                if desc {
                    pairs.append_pair("sort_order", "desc");
                }
                if let Some(l) = limit {
                    pairs.append_pair("limit", &l.to_string());
                }
                if let Some(o) = offset {
                    pairs.append_pair("offset", &o.to_string());
                }
            }
            let api_path = match url.query() {
                Some(q) if !q.is_empty() => format!("/api/library/query?{q}"),
                _ => "/api/library/query".to_string(),
            };
            let response: EnrichedSongQueryResponse = client.get_json(&api_path).await?;
            if fields.is_empty() {
                emit_success(&response)?;
            } else {
                let projected: Vec<serde_json::Value> = response
                    .items
                    .iter()
                    .map(|item| project_enriched_song(item, &fields))
                    .collect();
                emit_success(&serde_json::json!({
                    "query": response.query,
                    "total": response.total,
                    "total_duration_seconds": response.total_duration_seconds,
                    "average_bpm": response.average_bpm,
                    "items": projected,
                }))?;
            }
        }
        LibraryCommand::Modify {
            query,
            song_id,
            set,
            add_tag,
            remove_tag,
            set_field,
            unset_field,
            embed,
            dry_run: _,
            apply,
            limit,
        } => {
            let set_fields = parse_kv_pairs(&set, "--set")?;
            let set_custom_fields = parse_kv_pairs(&set_field, "--set-field")?;
            let input = ModifySongsRequest {
                query,
                song_ids: (!song_id.is_empty()).then_some(song_id),
                set_fields,
                add_tags: add_tag,
                remove_tags: remove_tag,
                set_custom_fields,
                unset_custom_fields: unset_field,
                embed,
                dry_run: !apply,
                limit,
            };
            let response: ModifySongsResponse = client
                .post_json_data("/api/library/modify", serde_json::json!(input))
                .await?;
            emit_success(&response)?;
        }
        LibraryCommand::Fields { command } => match command {
            LibraryFieldsCommand::Keys => {
                let response: CustomFieldKeysResponse =
                    client.get_json("/api/library/custom-fields/keys").await?;
                emit_success(&response)?;
            }
            LibraryFieldsCommand::Get { song_id } => {
                let response: SongCustomFieldsResponse = client
                    .get_json(&format!("/api/library/songs/{song_id}/custom-fields"))
                    .await?;
                emit_success(&response)?;
            }
            LibraryFieldsCommand::Set { song_id, pairs } => {
                let existing: SongCustomFieldsResponse = client
                    .get_json(&format!("/api/library/songs/{song_id}/custom-fields"))
                    .await?;
                let mut merged: BTreeMap<String, String> = existing
                    .items
                    .into_iter()
                    .map(|f| (f.key, f.value))
                    .collect();
                let updates = parse_kv_pairs(&pairs, "fields set")?;
                merged.extend(updates);
                let response: SongCustomFieldsResponse = client
                    .put_json_data(
                        &format!("/api/library/songs/{song_id}/custom-fields"),
                        serde_json::json!(SetSongCustomFieldsRequest { fields: merged }),
                    )
                    .await?;
                emit_success(&response)?;
            }
            LibraryFieldsCommand::Unset { song_id, keys } => {
                let existing: SongCustomFieldsResponse = client
                    .get_json(&format!("/api/library/songs/{song_id}/custom-fields"))
                    .await?;
                let mut merged: BTreeMap<String, String> = existing
                    .items
                    .into_iter()
                    .map(|f| (f.key, f.value))
                    .collect();
                for k in keys {
                    merged.remove(&k.trim().to_ascii_lowercase());
                }
                let response: SongCustomFieldsResponse = client
                    .put_json_data(
                        &format!("/api/library/songs/{song_id}/custom-fields"),
                        serde_json::json!(SetSongCustomFieldsRequest { fields: merged }),
                    )
                    .await?;
                emit_success(&response)?;
            }
        },
        LibraryCommand::Embed { id } => {
            let response: EmbedSongAllResult = client
                .post_json_data(
                    &format!("/api/library/songs/{id}/embed-all"),
                    serde_json::json!({}),
                )
                .await?;
            emit_success(&response)?;
        }
        LibraryCommand::ImportBeets { .. } => {}
    }

    Ok(())
}

/// 执行 `melo tags` 子命令，统一经 daemon HTTP 面落地。
///
/// # 参数
/// - `command`：tags 子命令
/// - `client`：已发现 / 已拉起的 daemon 客户端
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub async fn run_tags_command(command: TagsCommand, client: &ApiClient) -> MeloResult<()> {
    match command {
        TagsCommand::List { q } => {
            let api_path = if let Some(kw) = q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let mut url =
                    reqwest::Url::parse(&format!("{}/api/library/tags", client.base_url()))
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                url.query_pairs_mut().append_pair("q", kw);
                format!("/api/library/tags?{}", url.query().unwrap_or_default())
            } else {
                "/api/library/tags".to_string()
            };
            let response: TagListResponse = client.get_json(&api_path).await?;
            emit_success(&response)?;
        }
        TagsCommand::Create { name, color, desc } => {
            let response: TagSummary = client
                .post_json_data(
                    "/api/library/tags",
                    serde_json::json!(CreateTagRequest {
                        name,
                        color,
                        description: desc,
                    }),
                )
                .await?;
            emit_success(&response)?;
        }
        TagsCommand::Rename { old, new } => {
            let tag_id = resolve_tag_id_via_api(client, &old).await?;
            let response: TagSummary = client
                .patch_json_data(
                    &format!("/api/library/tags/{tag_id}"),
                    serde_json::json!(UpdateTagRequest {
                        name: Some(new),
                        ..Default::default()
                    }),
                )
                .await?;
            emit_success(&response)?;
        }
        TagsCommand::Merge { source, target } => {
            let source_tag_id = resolve_tag_id_via_api(client, &source).await?;
            let target_tag_id = resolve_tag_id_via_api(client, &target).await?;
            let response: MergeTagsResponse = client
                .post_json_data(
                    "/api/library/tags/merge",
                    serde_json::json!(MergeTagsRequest {
                        source_tag_id,
                        target_tag_id,
                    }),
                )
                .await?;
            emit_success(&response)?;
        }
        TagsCommand::Delete { name } => {
            let tag_id = resolve_tag_id_via_api(client, &name).await?;
            let response: DeleteTagResponse = client
                .delete_json(&format!("/api/library/tags/{tag_id}"))
                .await?;
            emit_success(&response)?;
        }
        TagsCommand::Add { song_ids, tags } => {
            let response: BatchAssignTagsResponse = client
                .post_json_data(
                    "/api/library/tags/batch-assign",
                    serde_json::json!(BatchAssignTagsRequest {
                        song_ids,
                        add_tags: tags,
                        remove_tags: Vec::new(),
                    }),
                )
                .await?;
            emit_success(&response)?;
        }
        TagsCommand::Remove { song_ids, tags } => {
            let response: BatchAssignTagsResponse = client
                .post_json_data(
                    "/api/library/tags/batch-assign",
                    serde_json::json!(BatchAssignTagsRequest {
                        song_ids,
                        add_tags: Vec::new(),
                        remove_tags: tags,
                    }),
                )
                .await?;
            emit_success(&response)?;
        }
    }
    Ok(())
}

/// 按名称通过 `/api/library/tags` 解析标签 ID。
async fn resolve_tag_id_via_api(client: &ApiClient, raw_name: &str) -> MeloResult<i64> {
    let target = raw_name.trim().trim_start_matches('#').to_lowercase();
    let list: TagListResponse = client.get_json("/api/library/tags").await?;
    list.items
        .into_iter()
        .find(|t| t.normalized_name == target)
        .map(|t| t.id)
        .ok_or_else(|| MeloError::Message(format!("tag_not_found:{raw_name}")))
}

/// 解析 `KEY=VALUE` 参数列表。
fn parse_kv_pairs(raw: &[String], flag_name: &str) -> MeloResult<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for item in raw {
        let Some((k, v)) = item.split_once('=') else {
            return Err(MeloError::Message(format!(
                "{flag_name} 参数必须是 KEY=VALUE 格式，收到: {item}"
            )));
        };
        map.insert(k.trim().to_string(), v.trim().to_string());
    }
    Ok(map)
}

/// 按 `--fields` 列表对增强歌曲条目做 JSON 字段投影。
fn project_enriched_song(
    item: &crate::domain::library::tags::EnrichedSongItem,
    fields: &[String],
) -> serde_json::Value {
    let full = serde_json::to_value(item).unwrap_or_default();
    let Some(obj) = full.as_object() else {
        return full;
    };
    let mut out = serde_json::Map::new();
    for f in fields {
        let key = f.trim();
        if key.is_empty() {
            continue;
        }
        if let Some(val) = obj.get(key) {
            out.insert(key.to_string(), val.clone());
        } else if let Some(cf_key) = key.strip_prefix("field.") {
            let val = item
                .custom_fields
                .get(cf_key)
                .cloned()
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null);
            out.insert(key.to_string(), val);
        }
    }
    serde_json::Value::Object(out)
}

/// 向 path 追加分页 query。
///
/// # 参数
/// - `path`：可变路径缓冲
/// - `limit`：可选 limit
/// - `offset`：可选 offset
///
/// # 返回值
/// - 无
fn append_page_query(path: &mut String, limit: Option<u32>, offset: Option<u32>) {
    let mut pairs = Vec::new();
    if let Some(limit) = limit {
        pairs.push(format!("limit={limit}"));
    }
    if let Some(offset) = offset {
        pairs.push(format!("offset={offset}"));
    }
    if !pairs.is_empty() {
        path.push('?');
        path.push_str(&pairs.join("&"));
    }
}
