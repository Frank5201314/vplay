use junqi_core::{
    resolve_battle, BattleResult, Piece, RailBlockers, RevealScope, RulesConfig, StepCounting,
    TeamVictory, TurnDirection,
};

#[test]
fn defaults_round_trip_and_reference_every_pending_policy() {
    let rules = RulesConfig::default();
    let value = serde_json::to_value(&rules).unwrap();
    let loaded = RulesConfig::from_json(&value.to_string()).unwrap();
    assert_eq!(loaded, rules);
    assert_eq!(rules.seat_teams, [0, 1, 0, 1]);
    assert_eq!(rules.turn_direction, TurnDirection::Unconfirmed);
    assert_eq!(rules.no_capture_counting, StepCounting::Unconfirmed);
    assert_eq!(rules.flag_capture_requires_cleared_mines, None);
    assert_eq!(rules.move_timeout_seconds, None);
    assert_eq!(rules.no_capture_draw_steps, 70);
    assert_eq!(rules.surrender_min_steps, 20);
    assert_eq!(rules.two_player_no_score_steps, 30);
    assert_eq!(rules.four_player_no_score_steps, 40);
    assert_eq!(value.as_object().unwrap().len(), 35);
}

#[test]
fn partial_json_uses_documented_defaults_and_accepts_alternate_teams() {
    let rules = RulesConfig::from_json(r#"{"equal_rank_both_die":false,"seat_teams":[0,0,1,1],"turn_direction":"counter_clockwise","first_seat":3,"no_capture_counting":"global_plies"}"#).unwrap();
    assert!(!rules.equal_rank_both_die);
    assert_eq!(rules.seat_teams, [0, 0, 1, 1]);
    assert_eq!(rules.first_seat, Some(3));
    assert_eq!(
        RulesConfig::from_json(&rules.to_json().unwrap()).unwrap(),
        rules
    );
}

#[test]
fn malformed_or_incoherent_configuration_is_rejected() {
    for input in [
        "{",
        r#"{"typo":true}"#,
        r#"{"seat_teams":[0,0,0,0]}"#,
        r#"{"seat_teams":[0,1,0,2]}"#,
        r#"{"first_seat":4}"#,
        r#"{"move_timeout_seconds":0}"#,
        r#"{"setup_timeout_seconds":0}"#,
        r#"{"no_capture_draw_steps":0}"#,
    ] {
        assert!(RulesConfig::from_json(input).is_err(), "{input}");
    }
}

#[test]
fn changed_pending_switches_survive_serialization() {
    let defaults = serde_json::to_value(RulesConfig::default()).unwrap();
    let mut changed = defaults.clone();
    for value in changed.as_object_mut().unwrap().values_mut() {
        if let Some(flag) = value.as_bool() {
            *value = serde_json::json!(!flag);
        }
    }
    let rules = RulesConfig::from_json(&changed.to_string()).unwrap();
    assert_eq!(serde_json::to_value(rules).unwrap(), changed);
    assert_ne!(changed, defaults);
}

#[test]
fn standard_rules_pin_confirmed_engine_choices_without_changing_legacy_defaults() {
    let rules = RulesConfig::standard();
    assert_eq!(rules.first_seat, Some(0));
    assert_eq!(rules.turn_direction, TurnDirection::CounterClockwise);
    assert_eq!(rules.seat_teams, [0, 1, 0, 1]);
    assert_eq!(rules.commander_death_reveals_flag, Some(true));
    assert_eq!(rules.flag_capture_requires_cleared_mines, Some(false));
    assert!(rules.equal_rank_both_die);
    assert!(!rules.allow_allied_capture);
    assert_eq!(rules.defeated_pieces_remain, Some(false));
    assert_eq!(rules.defeated_pieces_passable, Some(false));
    assert_eq!(rules.defeated_pieces_capturable, Some(false));
    assert_eq!(rules.team_victory, TeamVictory::BothOpponentsDefeated);
    assert_eq!(rules.no_capture_draw_steps, 70);
    assert_eq!(rules.no_capture_counting, StepCounting::GlobalPlies);
    assert_eq!(rules.battle_reveal_scope, RevealScope::Nobody);
    assert_eq!(rules.defeated_piece_visibility, RevealScope::Nobody);
    assert!(!rules.ally_identities_visible);
    assert_eq!(rules.rail_blockers, RailBlockers::AnyPiece);
    assert!(rules.rail_capture_only_at_destination);
    assert!(rules.arc_continues_straight);
    assert!(!rules.allow_multiple_arcs);
    assert!(rules.layout_camps_must_be_empty);
    assert!(rules.layout_headquarters_allow_other_pieces);
    assert_eq!(rules.move_timeout_seconds, None);
    assert_eq!(rules.surrender_outcome, None);
    assert_eq!(
        RulesConfig::from_json(&rules.to_json().unwrap()).unwrap(),
        rules
    );

    let old = RulesConfig::default();
    assert_eq!(old.flag_capture_requires_cleared_mines, None);
    assert_eq!(old.commander_death_reveals_flag, None);
    assert_eq!(old.no_capture_counting, StepCounting::Unconfirmed);
}

#[test]
fn standard_contact_rules_preserve_the_confirmed_battle_outcomes() {
    use BattleResult::{AttackerWins, BothDie, DefenderWins};
    use Piece::{Bomb, Commander, Engineer, Flag, Mine, Platoon};

    let rules = RulesConfig::standard();
    for (attacker, defender, result) in [
        (Commander, Commander, BothDie),
        (Bomb, Commander, BothDie),
        (Bomb, Mine, BothDie),
        (Engineer, Mine, AttackerWins),
        (Platoon, Mine, DefenderWins),
        (Engineer, Flag, AttackerWins),
    ] {
        assert_eq!(resolve_battle(attacker, defender, &rules), result);
    }
}
