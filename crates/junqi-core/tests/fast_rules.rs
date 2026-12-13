use junqi_core::{
    fast::{perft, GameResult, MoveList, Placement, Position, Topology},
    Board, Piece,
};
use std::collections::BTreeSet;

fn board() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}

fn landing() -> BTreeSet<u16> {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/board-layout.json")).unwrap();
    config["positions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|position| position["node_id"].as_u64().unwrap() as u16)
        .collect()
}

fn piece(board: &Board, seat: u8, piece: Piece, (x, y): (i32, i32)) -> Placement {
    let node = board
        .nodes
        .iter()
        .find(|node| (node.x, node.y) == (x, y))
        .unwrap()
        .id;
    Placement { node, seat, piece }
}

#[test]
fn taking_a_mined_flag_clears_the_seat_and_is_reversible() {
    let board = board();
    let topology = Topology::new(&board, &landing()).unwrap();
    let attacker = piece(&board, 0, Piece::General, (6, 0));
    let flag = piece(&board, 1, Piece::Flag, (7, 0));
    let mine = piece(&board, 1, Piece::Mine, (8, 0));
    let ally = piece(&board, 2, Piece::Regiment, (6, 6));
    let enemy = piece(&board, 3, Piece::Battalion, (10, 6));
    let pieces = [attacker, flag, mine, ally, enemy];
    let mut position = Position::new(&topology, &pieces, 0, 0, 69).unwrap();
    let before = Position::new(&topology, &pieces, 0, 0, 69).unwrap();
    let mut moves = MoveList::default();
    position.generate_captures(&mut moves);
    let mv = moves.as_slice()[0];
    assert_eq!((mv.from(), mv.to()), (attacker.node, flag.node));
    assert!(mv.captures_flag());
    assert!(mv.defender_dies());
    assert!(!mv.attacker_dies());

    position.make(mv);
    assert_eq!(position.actor(), 2);
    assert_eq!(position.defeated(), 0b0010);
    assert_eq!(position.result(), None);
    assert_eq!(position.quiet_plies(), 0);
    assert!(position.piece_at(attacker.node).is_none());
    assert!(position.piece_at(mine.node).is_none());
    let survivor = position.piece_at(flag.node).unwrap();
    assert_eq!(survivor.piece, Piece::General);
    assert_ne!(position.zobrist_key(), before.zobrist_key());
    let rebuilt = Position::new(&topology, &[survivor, ally, enemy], 2, 0b0010, 0).unwrap();
    assert_eq!(position.zobrist_key(), rebuilt.zobrist_key());
    position.unmake();
    assert!(position == before);
}

#[test]
fn a_bomb_takes_the_flag_and_finishes_if_the_other_opponent_is_already_defeated() {
    let board = board();
    let topology = Topology::new(&board, &landing()).unwrap();
    let bomb = piece(&board, 0, Piece::Bomb, (6, 0));
    let flag = piece(&board, 1, Piece::Flag, (7, 0));
    let guard = piece(&board, 1, Piece::Engineer, (8, 0));
    let pieces = [bomb, flag, guard];
    let mut position = Position::new(&topology, &pieces, 0, 0b1000, 0).unwrap();
    let before = Position::new(&topology, &pieces, 0, 0b1000, 0).unwrap();
    let mut moves = MoveList::default();
    position.generate_captures(&mut moves);
    let mv = moves.as_slice()[0];
    assert_eq!(mv.to(), flag.node);
    assert!(mv.captures_flag());
    assert!(mv.attacker_dies() && mv.defender_dies());

    position.make(mv);
    assert_eq!(position.result(), Some(GameResult::TeamWin(0)));
    assert_eq!(position.defeated() & 0b1010, 0b1010);
    for node in [bomb.node, flag.node, guard.node] {
        assert!(position.piece_at(node).is_none());
    }
    position.generate(&mut moves);
    assert!(moves.as_slice().is_empty());
    assert_eq!(perft(&position, 0), 1);
    assert_eq!(perft(&position, 1), 0);
    position.unmake();
    assert!(position == before);
}

#[test]
fn a_quiet_move_eliminates_successive_seats_without_consuming_extra_plies() {
    let board = board();
    let topology = Topology::new(&board, &landing()).unwrap();
    let active = piece(&board, 0, Piece::General, (6, 6));
    let mine = piece(&board, 1, Piece::Mine, (8, 0));
    let trapped = piece(&board, 2, Piece::Engineer, (0, 7));
    let enemy = piece(&board, 3, Piece::Battalion, (10, 6));
    let pieces = [active, mine, trapped, enemy];
    let mut position = Position::new(&topology, &pieces, 0, 0, 7).unwrap();
    let before = Position::new(&topology, &pieces, 0, 0, 7).unwrap();
    assert_eq!(position.defeated(), 0);
    let mut moves = MoveList::default();
    position.generate(&mut moves);
    let quiet = *moves
        .as_slice()
        .iter()
        .find(|mv| !mv.defender_dies() && !mv.attacker_dies())
        .unwrap();

    position.make(quiet);
    assert_eq!(position.actor(), 3);
    assert_eq!(position.defeated(), 0b0110);
    assert_eq!(position.quiet_plies(), 8);
    assert!(position.piece_at(mine.node).is_none());
    assert!(position.piece_at(trapped.node).is_none());
    assert_eq!(position.result(), None);
    position.unmake();
    assert!(position == before);
}

#[test]
fn the_seventieth_quiet_ply_draws_even_when_the_next_seat_can_move() {
    let board = board();
    let topology = Topology::new(&board, &landing()).unwrap();
    let pieces = [
        piece(&board, 0, Piece::General, (6, 6)),
        piece(&board, 1, Piece::Battalion, (4, 10)),
        piece(&board, 2, Piece::Regiment, (10, 10)),
        piece(&board, 3, Piece::Engineer, (10, 6)),
    ];
    let mut position = Position::new(&topology, &pieces, 0, 0, 69).unwrap();
    let before = Position::new(&topology, &pieces, 0, 0, 69).unwrap();
    let mut moves = MoveList::default();
    position.generate_for(1, &mut moves);
    assert!(!moves.as_slice().is_empty());
    position.generate(&mut moves);
    let quiet = *moves
        .as_slice()
        .iter()
        .find(|mv| !mv.attacker_dies() && !mv.defender_dies())
        .unwrap();
    position.make(quiet);
    assert_eq!(position.quiet_plies(), 70);
    assert_eq!(position.defeated(), 0);
    assert_eq!(position.result(), Some(GameResult::Draw));
    position.generate(&mut moves);
    assert!(moves.as_slice().is_empty());
    position.unmake();
    assert!(position == before);
}

#[test]
fn hash_includes_actor_defeat_mask_and_quiet_ply_and_is_order_independent() {
    let board = board();
    let topology = Topology::new(&board, &landing()).unwrap();
    let pieces = [
        piece(&board, 0, Piece::General, (6, 6)),
        piece(&board, 1, Piece::Battalion, (4, 10)),
        piece(&board, 3, Piece::Engineer, (10, 6)),
    ];
    let key = |pieces, actor, defeated, quiet| {
        Position::new(&topology, pieces, actor, defeated, quiet)
            .unwrap()
            .zobrist_key()
    };
    let baseline = key(&pieces, 0, 0, 0);
    assert_ne!(key(&pieces, 1, 0, 0), baseline);
    assert_ne!(key(&pieces, 0, 0b0100, 0), baseline);
    assert_ne!(key(&pieces, 0, 0, 1), baseline);
    let reversed = [pieces[2], pieces[1], pieces[0]];
    assert_eq!(key(&reversed, 0, 0, 0), baseline);
}

#[test]
fn capture_bits_and_positions_follow_the_standard_combat_table() {
    let board = board();
    let topology = Topology::new(&board, &landing()).unwrap();
    let guard = piece(&board, 1, Piece::Engineer, (4, 10));
    for (attacker, defender, attacker_dies, defender_dies) in [
        (Piece::General, Piece::General, true, true),
        (Piece::Commander, Piece::Mine, true, false),
        (Piece::Engineer, Piece::Mine, false, true),
        (Piece::Bomb, Piece::Mine, true, true),
    ] {
        let source = piece(&board, 0, attacker, (6, 0));
        let target = piece(&board, 1, defender, (7, 0));
        let pieces = [source, target, guard];
        let mut position = Position::new(&topology, &pieces, 0, 0, 18).unwrap();
        let before = Position::new(&topology, &pieces, 0, 0, 18).unwrap();
        let mut moves = MoveList::default();
        position.generate_captures(&mut moves);
        let mv = *moves
            .as_slice()
            .iter()
            .find(|mv| (mv.from(), mv.to()) == (source.node, target.node))
            .unwrap();
        assert!(!mv.captures_flag());
        assert_eq!(mv.attacker_dies(), attacker_dies);
        assert_eq!(mv.defender_dies(), defender_dies);
        position.make(mv);
        assert_eq!(position.defeated(), 0);
        assert_eq!(position.quiet_plies(), 0);
        assert!(position.piece_at(source.node).is_none());
        let occupant = position.piece_at(target.node).map(|piece| piece.piece);
        let expected = if !defender_dies {
            Some(defender)
        } else if !attacker_dies {
            Some(attacker)
        } else {
            None
        };
        assert_eq!(occupant, expected);
        position.unmake();
        assert!(position == before);
    }
}
