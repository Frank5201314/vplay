//! A manual experiment selection does not confirm an unresolved search rule.
use junqi_core::{Board, RuleError, RulesConfig};
use junqi_play::{analysis::VisibleDomain, App, VisualLayout};
use serde_json::{json, Value};
#[test]
fn unconfirmed_multiple_arcs_are_not_silently_inherited_by_the_analysis_engine() {
    let b = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    let l = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    let rules = RulesConfig {
        allow_multiple_arcs: true,
        ..RulesConfig::default()
    };
    assert!(matches!(
        VisibleDomain::new(
            l.runtime_board(&b).unwrap(),
            rules.clone(),
            l.landing_nodes()
        ),
        Err(RuleError::UnresolvedRule("allow_multiple_arcs"))
    ));
    let mut app = App::with_layout(b, l).unwrap();
    let f: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/open-analysis/f02.json"
    ))
    .unwrap();
    app.command(
        json!({"op":"new","revision":0,"rules":rules,"pieces":f["initial_pieces"],"accepted":true}),
    )
    .unwrap();
    let before = app.save().unwrap();
    let result=app.command(json!({"op":"analysis_start","revision":1,"root_seat":0,"order":[0,1,2,3],"max_depth":2,"node_budget":20000}));
    assert!(matches!(
        result,
        Err(RuleError::UnresolvedRule("allow_multiple_arcs"))
    ));
    assert_eq!(app.save().unwrap(), before);
    assert_eq!(app.state()["rules"]["allow_multiple_arcs"], true);
}
