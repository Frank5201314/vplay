use junqi_core::Board;
use junqi_play::VisualLayout;
fn source() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
#[test]
fn all_145_ids_have_exactly_one_tracked_role_and_129_visible_positions() {
    let l = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    l.validate_inventory(&source()).unwrap();
    assert_eq!(l.positions.len(), 129);
    assert_eq!(l.internal_nodes.len(), 16);
}
#[test]
fn duplicate_or_overlapping_mapping_and_wrong_orientation_fail() {
    let mut l = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    l.positions[1].node_id = l.positions[0].node_id;
    assert!(l.validate_inventory(&source()).is_err());
    let mut l = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    l.positions[1].x = l.positions[0].x;
    l.positions[1].y = l.positions[0].y;
    assert!(l.validate_inventory(&source()).is_err());
    let mut l = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    l.positions
        .iter_mut()
        .find(|p| p.region == "left")
        .unwrap()
        .orientation = 0;
    assert!(l.validate_inventory(&source()).is_err());
}

#[test]
fn unresolved_landing_roles_cannot_enable_play_and_source_changes_fail() {
    let mut l = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    l.ruling_status = "approved_vplay_only".into();
    l.internal_nodes[0].allows_landing = None;
    assert!(l.validate_for_play(&source()).is_err());
    let mut changed = source();
    changed.nodes[0].roads.clear();
    assert!(l.validate_inventory(&changed).is_err());
}
