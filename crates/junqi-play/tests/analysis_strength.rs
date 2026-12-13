#[path = "support/strength.rs"]
mod strength;

#[test]
fn bait_is_rejected_by_real_two_ply_search_and_matches_unpruned_oracle() {
    let f = strength::load_fixtures()
        .into_iter()
        .find(|f| f["id"] == "F02")
        .unwrap();
    let result = strength::validate_fixture(&f).unwrap();
    assert!(result["success"].as_bool().unwrap(), "{result:#}");
    assert!(!result["greedy_baseline"]["correct"].as_bool().unwrap());
    assert!(result["report"]["completed_depth"].as_u64().unwrap() >= 2);
    assert!(result["report"]["stats"]["search_nodes"].as_u64().unwrap() > 0);
    let bait = result["report"]["root_scores"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["action"]["from"] == 5 && c["action"]["to"] == 7)
        .unwrap();
    assert_eq!(bait["immediate_gain"], 130);
    assert_eq!(bait["counter_capture"]["loss"], 600);
    assert_eq!(bait["pv"][1]["action"]["from"], 9);
    assert_eq!(bait["pv"][1]["action"]["to"], 7);
    let control = strength::paired_fixture(&f).unwrap();
    let changed = strength::validate_fixture(&control).unwrap();
    assert!(changed["success"].as_bool().unwrap(), "{changed:#}");
    assert_eq!(changed["report"]["candidates"][0]["action"]["from"], 5);
    assert_eq!(changed["report"]["candidates"][0]["action"]["to"], 7);
}

#[test]
fn entering_camp_avoids_the_locked_recapture_and_f10_features_match_literal_sets() {
    let fs = strength::load_fixtures();
    for id in ["F07", "F10"] {
        let f = fs.iter().find(|f| f["id"] == id).unwrap();
        let result = strength::validate_fixture(f).unwrap();
        assert!(result["success"].as_bool().unwrap(), "{result:#}");
        if let Some(control) = strength::paired_fixture(f) {
            assert!(strength::validate_fixture(&control).unwrap()["success"] == true);
        }
    }
}

#[test]
fn teammate_recapture_changes_the_correct_exchange_without_hardcoded_fixture_answers() {
    let f = strength::load_fixtures()
        .into_iter()
        .find(|f| f["id"] == "F09")
        .unwrap();
    let helped = strength::validate_fixture(&f).unwrap();
    assert!(helped["success"] == true, "{helped:#}");
    let pv = &helped["report"]["candidates"][0]["pv"];
    assert_eq!(pv[0]["material_delta"], 180);
    assert_eq!(pv[1]["material_delta"], -320);
    assert_eq!(pv[2]["material_delta"], 300);
    assert_eq!(pv[2]["action"]["seat"], 2);
    let control = strength::paired_fixture(&f).unwrap();
    let unhelped = strength::validate_fixture(&control).unwrap();
    assert!(unhelped["success"] == true, "{unhelped:#}");
    assert_ne!(unhelped["report"]["candidates"][0]["action"]["to"], 15);
}
