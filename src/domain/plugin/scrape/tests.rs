use super::{ScrapeSearchRequest, compute_match_score};
use crate::domain::plugin::contracts::PluginMetadataCandidate;

#[test]
fn match_score_ranks_exact_title_artist_duration_highest() {
    let req = ScrapeSearchRequest {
        title: "晴天".to_string(),
        artist: Some("周杰伦".to_string()),
        album: Some("叶惠美".to_string()),
        duration_seconds: Some(269.0),
        ..Default::default()
    };

    let exact = PluginMetadataCandidate {
        external_id: Some("186016".to_string()),
        title: Some("晴天".to_string()),
        artist: Some("周杰伦".to_string()),
        album: Some("叶惠美".to_string()),
        duration_seconds: Some(269.5),
        ..Default::default()
    };
    let live = PluginMetadataCandidate {
        external_id: Some("999999".to_string()),
        title: Some("晴天 (Live)".to_string()),
        artist: Some("周杰伦".to_string()),
        album: Some("演唱会".to_string()),
        duration_seconds: Some(320.0),
        ..Default::default()
    };
    let wrong = PluginMetadataCandidate {
        external_id: Some("111111".to_string()),
        title: Some("夜曲".to_string()),
        artist: Some("某翻唱".to_string()),
        album: Some("合集".to_string()),
        duration_seconds: Some(180.0),
        ..Default::default()
    };

    let s_exact = compute_match_score(&req, &exact);
    let s_live = compute_match_score(&req, &live);
    let s_wrong = compute_match_score(&req, &wrong);

    assert!(s_exact > 0.95, "exact={s_exact}");
    assert!(s_exact > s_live, "exact={s_exact} live={s_live}");
    assert!(s_live > s_wrong, "live={s_live} wrong={s_wrong}");
}
