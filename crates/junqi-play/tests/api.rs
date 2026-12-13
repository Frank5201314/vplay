use junqi_core::Board;
use junqi_play::App;
use serde_json::json;
fn app() -> App {
    App::new(Board::from_json(include_str!("../../../data/board.json")).unwrap())
}
#[test]
fn consent_revision_and_bad_load_leave_current_session_untouched() {
    let mut a = app();
    let rules = a.state()["rules"].clone();
    assert!(a
        .command(json!({"op":"new","revision":0,"accepted":false,"rules":rules,"pieces":[]}))
        .is_err());
    a.command(json!({"op":"new","revision":0,"accepted":true,"rules":rules,"pieces":[]}))
        .unwrap();
    let before = a.state();
    assert!(a.command(json!({"op":"reset","revision":0})).is_err());
    assert!(a
        .command(json!({"op":"load","revision":1,"json":"{}"}))
        .is_err());
    assert_eq!(before, a.state());
}
#[test]
fn editor_validation_calls_rust_inventory_checks() {
    let mut a = app();
    let node = a.state()["board"]["nodes"][0]["id"].clone();
    let result = a
        .command(json!({"op":"check_position","pieces":[{"node":node,"seat":0,"piece":"军长"}]}))
        .unwrap();
    assert_eq!(result["pieces"].as_array().unwrap().len(), 1);
    assert!(a.command(json!({"op":"check_position","pieces":[{"node":node,"seat":0,"piece":"军长"},{"node":node,"seat":1,"piece":"军旗"}]})).is_err());
}
