use junqi_core::{Board, Piece, RulesConfig};
use junqi_info::{
    belief::BeliefSampler,
    open::{
        manual_open_info, open_pieces, validate_open_info, ManualObservation, MANUAL_INITIAL_SLOT,
    },
    InfoState, KnownToken, OppToken,
};

fn board() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
fn observed(node: u16, seat: u8, piece: Piece) -> ManualObservation {
    ManualObservation {
        node,
        seat,
        piece,
        moved: false,
        entered_hq: false,
    }
}
fn partial() -> Vec<ManualObservation> {
    vec![
        observed(5, 0, Piece::General),
        observed(9, 1, Piece::Battalion),
        observed(135, 2, Piece::Engineer),
        observed(139, 3, Piece::Mine),
    ]
}

#[test]
fn manual_projection_is_partial_all_visible_and_does_not_invent_an_opening_slot() {
    let b = board();
    let info = manual_open_info(0, &b, &partial()).unwrap();
    assert_eq!(info.own.len(), 1);
    assert_eq!(info.opponents.len(), 3);
    assert!(info.opponents.iter().all(|t| t.known.is_some()));
    assert_eq!(info.own[0].initial_slot, MANUAL_INITIAL_SLOT);
    assert!(info
        .opponents
        .iter()
        .all(|t| t.initial_slot == MANUAL_INITIAL_SLOT));
    assert!(info.own[0].token_id >= 0x8000);
    assert_eq!(open_pieces(&info).unwrap().len(), 4);
    validate_open_info(&b, &info).unwrap();

    let mut reversed = partial();
    reversed.reverse();
    assert_eq!(manual_open_info(0, &b, &reversed).unwrap(), info);
    let serialized = serde_json::to_string(&info).unwrap();
    let recovered: InfoState = serde_json::from_str(&serialized).unwrap();
    assert_eq!(recovered, info);
    let mut moved = recovered;
    let id = moved.own[0].token_id;
    moved.own[0].node = 7;
    moved.own[0].moved = true;
    validate_open_info(&b, &moved).unwrap();
    assert_eq!(open_pieces(&moved).unwrap()[0].token_id, id);
}

#[test]
fn manual_source_is_explicitly_refused_by_the_hidden_layout_sampler() {
    let info = manual_open_info(0, &board(), &partial()).unwrap();
    let result = BeliefSampler::new(&info, &RulesConfig::default());
    let err = match result {
        Ok(_) => panic!("manual snapshot must not be treated as a 25-token opening"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("manual"));
}

#[test]
fn unknown_live_identity_bad_owner_and_duplicate_identity_or_position_are_rejected() {
    let b = board();
    let base = manual_open_info(0, &b, &partial()).unwrap();
    let mut bad = base.clone();
    bad.opponents[0].known = None;
    assert!(validate_open_info(&b, &bad).is_err());
    assert!(open_pieces(&bad).is_err());
    bad.opponents[0].captured = true;
    validate_open_info(&b, &bad).unwrap();

    let mut bad = base.clone();
    bad.own[0].owner_seat = 1;
    assert!(validate_open_info(&b, &bad).is_err());
    let mut bad = base.clone();
    bad.opponents[0].owner_seat = 0;
    assert!(validate_open_info(&b, &bad).is_err());
    let mut bad = base.clone();
    bad.opponents[0].node = bad.own[0].node;
    assert!(validate_open_info(&b, &bad).is_err());
    let mut bad = base.clone();
    bad.opponents[0].token_id = bad.own[0].token_id;
    assert!(validate_open_info(&b, &bad).is_err());
    let mut bad = base.clone();
    bad.opponents[0].initial_slot = 0;
    assert!(validate_open_info(&b, &bad).is_err());
    let mut bad = base;
    bad.defeated = 0x10;
    assert!(validate_open_info(&b, &bad).is_err());
}

#[test]
fn bad_manual_seats_nodes_occupancy_and_inventory_are_rejected() {
    let b = board();
    assert!(manual_open_info(4, &b, &partial()).is_err());
    assert!(manual_open_info(0, &b, &[observed(5, 4, Piece::General)]).is_err());
    assert!(manual_open_info(0, &b, &[observed(999, 1, Piece::General)]).is_err());
    assert!(manual_open_info(
        0,
        &b,
        &[
            observed(5, 0, Piece::General),
            observed(5, 1, Piece::Battalion)
        ]
    )
    .is_err());
    assert!(manual_open_info(
        0,
        &b,
        &[
            observed(5, 0, Piece::Bomb),
            observed(6, 0, Piece::Bomb),
            observed(7, 0, Piece::Bomb)
        ]
    )
    .is_err());
    let in_hq = manual_open_info(0, &b, &[observed(1, 0, Piece::Flag)]).unwrap();
    assert!(in_hq.own[0].entered_hq);
}

#[test]
fn existing_all_visible_projection_retains_its_v1_ids_and_serialization_shape() {
    let info = InfoState {
        viewer: 0,
        own: vec![KnownToken {
            token_id: 0,
            owner_seat: 0,
            initial_slot: 0,
            node: 5,
            moved: true,
            entered_hq: false,
            piece: Piece::General,
            captured: false,
        }],
        opponents: vec![OppToken {
            token_id: 31,
            owner_seat: 1,
            initial_slot: 1,
            node: 9,
            moved: true,
            entered_hq: false,
            known: Some(Piece::Battalion),
            captured: false,
        }],
        defeated: 0,
    };
    validate_open_info(&board(), &info).unwrap();
    let value = serde_json::to_value(&info).unwrap();
    assert_eq!(value.as_object().unwrap().len(), 4);
    assert_eq!(value["own"][0]["initial_slot"], 0);
    assert_eq!(open_pieces(&info).unwrap()[1].token_id, 31);
}
