use junqi_core::Board;
use junqi_play::{Drawing, VisualLayout};
use std::collections::BTreeSet;
fn pair(a: u16, b: u16) -> (u16, u16) {
    (a.min(b), a.max(b))
}
#[test]
fn rendered_rail_chains_cover_exactly_the_rust_runtime_edges_and_four_arcs() {
    let source = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    let layout = VisualLayout::from_json(include_str!(
        "../../../tests/fixtures/vplay-central-only-layout.json"
    ))
    .unwrap();
    let runtime = layout.runtime_board(&source).unwrap();
    let drawing = Drawing::build(&source, &layout).unwrap();
    let expected: BTreeSet<_> = runtime
        .nodes
        .iter()
        .flat_map(|n| n.rails.iter().map(|e| pair(n.id, e.to)))
        .collect();
    let covered: Vec<_> = drawing
        .rails
        .iter()
        .flat_map(|e| e.source_edges.iter().map(|[a, b]| pair(*a, *b)))
        .collect();
    assert_eq!(covered.len(), 96);
    assert_eq!(covered.iter().copied().collect::<BTreeSet<_>>(), expected);
    assert_eq!(
        drawing
            .rails
            .iter()
            .filter(|e| e.arc && e.control_point.is_some())
            .count(),
        4
    );
    assert!(drawing.rails.iter().all(
        |e| layout.landing_nodes().contains(&e.from) && layout.landing_nodes().contains(&e.to)
    ));
    let expected_roads: BTreeSet<_> = runtime
        .nodes
        .iter()
        .flat_map(|n| n.roads.iter().map(|to| pair(n.id, *to)))
        .collect();
    assert_eq!(
        drawing
            .roads
            .iter()
            .map(|e| pair(e.from, e.to))
            .collect::<BTreeSet<_>>(),
        expected_roads
    );
    assert_eq!(source.nodes.len(), 145);
    assert_eq!(layout.positions.len(), 129);
}
