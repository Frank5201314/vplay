use junqi_core::{movegen::*, Board, NodeKind, RulesConfig};
use std::collections::BTreeMap;
fn board() -> Board {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/synthetic_moves_v2.json"
    ))
    .unwrap()
}
fn occupant(seat: u8, class: MoverClass) -> Occupant {
    Occupant {
        seat,
        class,
        defeated: false,
    }
}
fn targets(b: &Board, r: &RulesConfig, o: &BTreeMap<u16, Occupant>) -> Vec<(u16, MoveKind)> {
    generate_moves(b, r, o, 0)
        .unwrap()
        .into_iter()
        .filter(|m| m.from == 0)
        .map(|m| (m.to, m.kind))
        .collect()
}
#[test]
fn road_rail_engineer_through_and_immobile() {
    let b = board();
    let r = RulesConfig::default();
    let mut o = BTreeMap::from([(0, occupant(0, MoverClass::Ordinary))]);
    let moves = targets(&b, &r, &o);
    assert!(moves.contains(&(3, MoveKind::Road)));
    assert!(moves.contains(&(5, MoveKind::Rail)));
    assert!(!moves.contains(&(4, MoveKind::Rail)));
    let mut no_through = b.clone();
    no_through.nodes[1].rail_through.clear();
    assert!(!targets(&no_through, &r, &o).contains(&(2, MoveKind::Rail)));
    o.get_mut(&0).unwrap().class = MoverClass::Engineer;
    assert!(targets(&b, &r, &o).contains(&(4, MoveKind::Rail)));
    o.get_mut(&0).unwrap().class = MoverClass::Immobile;
    assert!(targets(&b, &r, &o).is_empty());
}
#[test]
fn blockers_captures_camps_and_allies() {
    let mut b = board();
    let mut r = RulesConfig::default();
    for seat in [0, 1, 2] {
        let o = BTreeMap::from([
            (0, occupant(0, MoverClass::Ordinary)),
            (1, occupant(seat, MoverClass::Ordinary)),
        ]);
        let moves = targets(&b, &r, &o);
        assert_eq!(moves.contains(&(1, MoveKind::Rail)), seat == 1);
        assert!(!moves.contains(&(2, MoveKind::Rail)));
    }
    let o = BTreeMap::from([
        (0, occupant(0, MoverClass::Ordinary)),
        (3, occupant(1, MoverClass::Ordinary)),
    ]);
    assert!(!targets(&b, &r, &o).contains(&(3, MoveKind::Road)));
    b.nodes[3].kind = NodeKind::Station;
    assert!(targets(&b, &r, &o).contains(&(3, MoveKind::Road)));
    let o = BTreeMap::from([
        (0, occupant(0, MoverClass::Ordinary)),
        (1, occupant(2, MoverClass::Ordinary)),
    ]);
    r.allow_allied_capture = true;
    assert!(targets(&b, &r, &o).contains(&(1, MoveKind::Rail)));
    b.nodes[1].kind = NodeKind::Camp;
    assert!(targets(&b, &r, &o).contains(&(1, MoveKind::Rail)));
}
#[test]
fn headquarters_is_immobile_even_if_caller_supplies_ordinary_class() {
    let b = board();
    let r = RulesConfig::default();
    let o = BTreeMap::from([(4, occupant(0, MoverClass::Ordinary))]);
    assert!(generate_moves(&b, &r, &o, 0).unwrap().is_empty());
}
#[test]
fn unsupported_policy_and_defeated_unresolved_rules_are_explicit() {
    let b = board();
    let mut r = RulesConfig::default();
    let o = BTreeMap::from([
        (0, occupant(0, MoverClass::Ordinary)),
        (
            1,
            Occupant {
                seat: 1,
                class: MoverClass::Ordinary,
                defeated: true,
            },
        ),
    ]);
    assert!(matches!(
        generate_moves(&b, &r, &o, 0),
        Err(junqi_core::RuleError::UnresolvedRule(
            "defeated_pieces_capturable"
        ))
    ));
    r.rail_blockers = junqi_core::RailBlockers::EnemiesOnly;
    assert!(matches!(
        generate_moves(&b, &r, &o, 0),
        Err(junqi_core::RuleError::Unsupported(_))
    ));
}
