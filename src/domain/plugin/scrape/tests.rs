use super::{
    AutoScrapeVerdict, ScrapeMetadataItem, ScrapeSearchRequest, compute_match_score,
    evaluate_auto_scrape_decision, has_version_conflict, is_instrumental_by_heuristic,
};
use crate::domain::plugin::contracts::PluginMetadataCandidate;

fn wrap_item(req: &ScrapeSearchRequest, candidate: PluginMetadataCandidate) -> ScrapeMetadataItem {
    let match_score = compute_match_score(req, &candidate);
    ScrapeMetadataItem {
        plugin_id: "test-meta".to_string(),
        plugin_name: "Test Meta".to_string(),
        match_score,
        candidate,
    }
}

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

#[test]
fn auto_scrape_decision_enforces_corroboration_and_version_conflict_guardrails() {
    // 1. 标题 + 艺人 + 时长三方印证且无版本冲突 -> 允许 AutoApply
    let exact_req = ScrapeSearchRequest {
        title: "晴天".to_string(),
        artist: Some("周杰伦".to_string()),
        duration_seconds: Some(269.0),
        ..Default::default()
    };
    let exact_cand = PluginMetadataCandidate {
        title: Some("晴天".to_string()),
        artist: Some("周杰伦".to_string()),
        duration_seconds: Some(269.5),
        ..Default::default()
    };
    assert_eq!(
        evaluate_auto_scrape_decision(&exact_req, &wrap_item(&exact_req, exact_cand)),
        AutoScrapeVerdict::AutoApply
    );

    // 2. 仅凭单一标题命中（无艺人且无时长）-> 必须降级 NeedsReview，禁止盲目自动落盘
    let title_only_req = ScrapeSearchRequest {
        title: "晴天".to_string(),
        artist: None,
        duration_seconds: None,
        ..Default::default()
    };
    let title_only_cand = PluginMetadataCandidate {
        title: Some("晴天".to_string()),
        artist: Some("周杰伦".to_string()),
        duration_seconds: Some(269.0),
        ..Default::default()
    };
    assert_eq!(
        evaluate_auto_scrape_decision(
            &title_only_req,
            &wrap_item(&title_only_req, title_only_cand)
        ),
        AutoScrapeVerdict::NeedsReview {
            reason: "insufficient_corroboration".to_string(),
        }
    );

    // 3. 版本冲突（原曲 vs Live）-> 即使艺人时长一致也不得自动落盘，进入 NeedsReview
    assert!(has_version_conflict("晴天", "晴天 (Live)"));
    assert!(has_version_conflict("七里香", "七里香 DJ Remix"));
    assert!(!has_version_conflict("晴天 (Live)", "晴天 现场版"));
    let live_cand = PluginMetadataCandidate {
        title: Some("晴天 (Live)".to_string()),
        artist: Some("周杰伦".to_string()),
        duration_seconds: Some(269.0),
        ..Default::default()
    };
    assert_eq!(
        evaluate_auto_scrape_decision(&exact_req, &wrap_item(&exact_req, live_cand)),
        AutoScrapeVerdict::NeedsReview {
            reason: "version_conflict".to_string(),
        }
    );

    // 4. 纯音乐 L1 启发式检测
    assert!(is_instrumental_by_heuristic("夜的钢琴曲 (纯音乐)", None));
    assert!(is_instrumental_by_heuristic(
        "Main Theme (Instrumental)",
        None
    ));
    assert!(is_instrumental_by_heuristic(
        "River Flows in You",
        Some("Piano Solo")
    ));
    assert!(!is_instrumental_by_heuristic("晴天", Some("Pop")));
}
