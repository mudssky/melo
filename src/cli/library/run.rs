use crate::api::library::{
    FingerprintCancelResponse, FingerprintStatusResponse, LibraryScanRequest, LibraryScanResponse,
    LibrarySongDetail, LibrarySongPage, LibraryStatsResponse,
};
use crate::cli::args::{
    LibraryCommand, LibraryFingerprintCommand, LibraryOverlaysCommand, LibrarySidecarsCommand,
    OrganizeConflictArg, SidecarAfterPackArg,
};
use crate::cli::client::ApiClient;
use crate::cli::output::emit_success;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::fingerprint::{
    DuplicatesReport, FingerprintComputeOptions, FingerprintJobSnapshot,
};
use crate::domain::library::organize::{
    OrganizeApplyRequest, OrganizeApplyResponse, OrganizeConflictPolicy, OrganizePresetsResponse,
    OrganizePreviewRequest, OrganizePreviewResponse,
};
use crate::domain::library::sidecar::{
    PackSidecarsInput, PackSidecarsResult, SidecarAfterPackAction, SidecarPackPreview,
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
            emit_success(&response)?;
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
            emit_success(&response)?;
        }
        LibraryCommand::Show { id } => {
            let response: LibrarySongDetail =
                client.get_json(&format!("/api/library/songs/{id}")).await?;
            emit_success(&response)?;
        }
        LibraryCommand::Stats => {
            let response: LibraryStatsResponse = client.get_json("/api/library/stats").await?;
            emit_success(&response)?;
        }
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
                emit_success(&response)?;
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
                emit_success(&response)?;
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
                emit_success(&response)?;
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
        LibraryCommand::Duplicates {
            min_similarity,
            include_dismissed,
        } => {
            let path = format!(
                "/api/library/duplicates?min_similarity={min_similarity}&include_dismissed={include_dismissed}"
            );
            let response: DuplicatesReport = client.get_json(&path).await?;
            emit_success(&response)?;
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
    }

    Ok(())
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
