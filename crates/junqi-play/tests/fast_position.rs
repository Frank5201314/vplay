#[path = "support/e1.rs"]
mod support;

use junqi_core::{
    fast::{perft, GameResult, MoveList, Placement, Position, Topology},
    movegen::{MoverClass, Occupant},
    random_layout, Board, Piece,
};
use junqi_sim::{PlacedPiece, PlaySession};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::Deserialize;
use std::{hint::black_box, time::Instant};

fn random_opening(board: &Board, rng: &mut ChaCha8Rng) -> Vec<Placement> {
    let layouts = std::array::from_fn::<_, 4, _>(|_| random_layout(rng));
    board
        .nodes
        .iter()
        .filter_map(|node| {
            let seat = node.seat?;
            let slot = usize::from(node.layout_slot?);
            Some(Placement {
                node: node.id,
                seat,
                piece: layouts[usize::from(seat)].cells[slot]?,
            })
        })
        .collect()
}

#[test]
fn fast_opening_can_generate_and_undo() {
    let v3 = support::board();
    let runtime = v3.runtime_board();
    let topology = Topology::new(&runtime, &v3.landing_nodes()).unwrap();
    let opening = random_opening(&runtime, &mut ChaCha8Rng::seed_from_u64(17));
    let mut pos = Position::new(&topology, &opening, 0, 0, 0).unwrap();
    let mut moves = MoveList::default();
    pos.generate(&mut moves);
    assert!(!moves.as_slice().is_empty());
    assert_eq!(perft(&pos, 1), moves.as_slice().len() as u64);
    let start = pos.clone();
    pos.make(moves.as_slice()[0]);
    pos.unmake();
    assert!(pos == start);
}

fn compare_legal_moves(
    topology: &Topology,
    fast: &Position<'_>,
    oracle: &PlaySession,
    label: &str,
) {
    let mut generated = MoveList::default();
    let visible: std::collections::BTreeMap<_, _> = fast
        .placements()
        .map(|p| {
            let class = match p.piece {
                Piece::Flag | Piece::Mine => MoverClass::Immobile,
                Piece::Engineer => MoverClass::Engineer,
                _ => MoverClass::Ordinary,
            };
            (
                p.node,
                Occupant {
                    seat: p.seat,
                    class,
                    defeated: false,
                },
            )
        })
        .collect();
    let mut routes: [_; 4] = std::array::from_fn(|_| Vec::new());
    topology
        .visit_routes(&visible, |seat, mv| routes[usize::from(seat)].push(mv))
        .unwrap();
    for seat in 0..4 {
        fast.generate_for(seat, &mut generated);
        let mut actual: Vec<_> = generated
            .as_slice()
            .iter()
            .map(|m| (m.from(), m.to()))
            .collect();
        actual.sort_unstable();
        assert!(
            actual.windows(2).all(|pair| pair[0] != pair[1]),
            "{label}, seat {seat}: duplicate move"
        );
        let legal = oracle.legal_moves(seat).unwrap();
        assert_eq!(
            routes[usize::from(seat)],
            legal,
            "{label}, seat {seat}: road and rail routes"
        );
        let mut expected: Vec<_> = legal.iter().map(|m| (m.from, m.to)).collect();
        expected.sort_unstable();
        expected.dedup();
        assert_eq!(actual, expected, "{label}, seat {seat}");
        if seat == fast.actor() && fast.result().is_none() {
            fast.generate_captures(&mut generated);
            let captures = generated.as_slice();
            assert!(
                captures
                    .windows(2)
                    .all(|pair| { pair[0].captures_flag() || !pair[1].captures_flag() }),
                "{label}: flag captures must lead"
            );
            let mut contact: Vec<_> = captures.iter().map(|m| (m.from(), m.to())).collect();
            contact.sort_unstable();
            expected.retain(|&(_, to)| fast.piece_at(to).is_some());
            assert_eq!(contact, expected, "{label}, seat {seat}: captures");
        }
    }
}

fn compare_board(fast: &Position<'_>, oracle: &PlaySession, label: &str) {
    let status = oracle.practice_status().unwrap();
    if let Some(active) = status.active_seat {
        assert_eq!(fast.actor(), active, "{label}");
    }
    let result = status.finished.then(|| {
        status
            .winner_team
            .map_or(GameResult::Draw, GameResult::TeamWin)
    });
    assert_eq!(fast.result(), result, "{label}");
    assert_eq!(fast.quiet_plies(), status.quiet_plies, "{label}");
    let defeated = oracle
        .position()
        .defeated()
        .into_iter()
        .enumerate()
        .fold(0, |mask, (seat, lost)| mask | (u8::from(lost) << seat));
    assert_eq!(fast.defeated(), defeated, "{label}");
    let actual: Vec<_> = oracle
        .board()
        .nodes
        .iter()
        .filter_map(|node| fast.piece_at(node.id))
        .map(|p| PlacedPiece {
            node: p.node,
            seat: p.seat,
            piece: p.piece,
        })
        .collect();
    assert_eq!(actual, oracle.position().pieces(), "{label}");
}

fn placements(pieces: &[PlacedPiece]) -> Vec<Placement> {
    pieces
        .iter()
        .map(|p| Placement {
            node: p.node,
            seat: p.seat,
            piece: p.piece,
        })
        .collect()
}

fn seeded_lifecycle(target_positions: usize) {
    const SEED: u64 = 0x56_50_4c_41_59;
    let mut rng = ChaCha8Rng::seed_from_u64(SEED);
    let v3 = support::board();
    let runtime = v3.runtime_board();
    let landing = v3.landing_nodes();
    let topology = Topology::new(&runtime, &landing).unwrap();
    let began = Instant::now();
    let mut checked = 0;
    let mut games = 0;
    let mut terminal = 0;
    let mut battles = 0;
    let mut eliminated_positions = 0;
    while checked < target_positions {
        let opening = random_opening(&runtime, &mut rng);
        let first_seat = (games % 4) as u8;
        let mut fast = Position::new(&topology, &opening, first_seat, 0, 0).unwrap();
        let oracle_opening = opening
            .iter()
            .map(|p| PlacedPiece {
                node: p.node,
                seat: p.seat,
                piece: p.piece,
            })
            .collect();
        let mut oracle = support::session(&runtime, &landing, oracle_opening, first_seat, 0);
        let mut generated = MoveList::default();
        games += 1;
        for ply in 0.. {
            let label = format!("seed {SEED:#x}, game {games}, ply {ply}");
            compare_board(&fast, &oracle, &label);
            compare_legal_moves(&topology, &fast, &oracle, &label);
            checked += 1;
            eliminated_positions += usize::from(fast.defeated() != 0);
            if checked == target_positions {
                break;
            }
            if fast.result().is_some() {
                terminal += 1;
                break;
            }
            let actor = fast.actor();
            let rebuilt = Position::new(
                &topology,
                &placements(oracle.position().pieces()),
                actor,
                fast.defeated(),
                fast.quiet_plies(),
            )
            .unwrap();
            assert_eq!(fast.zobrist_key(), rebuilt.zobrist_key(), "{label}");
            fast.generate(&mut generated);
            // Detach the RNG sequence from any particular move enumeration order.
            let mut actions = generated.as_slice().to_vec();
            actions.sort_unstable_by_key(|m| (m.from(), m.to()));
            let selected = actions[rng.gen_range(0..actions.len())];
            let before = fast.clone();
            fast.make(selected);
            let after_key = fast.zobrist_key();
            fast.unmake();
            assert!(fast == before, "{label}: make/unmake changed the position");
            assert_eq!(fast.zobrist_key(), before.zobrist_key(), "{label}");
            fast.make(selected);
            assert_eq!(fast.zobrist_key(), after_key, "{label}: retry key");
            let effect = oracle.play(actor, selected.from(), selected.to()).unwrap();
            battles += usize::from(effect.battle.is_some());
        }
    }
    println!(
        "{checked} positions, {} seat comparisons, {games} games, {terminal} finals, \
         {battles} contacts, {eliminated_positions} positions with a defeated seat, {:.3}s, seed {SEED:#x}",
        checked * 4,
        began.elapsed().as_secs_f64(),
    );
}

#[test]
fn seeded_self_play_agrees_with_the_old_oracle() {
    seeded_lifecycle(256);
}

#[test]
#[ignore = "full E1 release acceptance benchmark"]
fn seeded_self_play_100k_agrees_with_the_old_oracle() {
    seeded_lifecycle(100_000);
}

#[test]
fn fast_flag_capture_with_live_mines_and_global_draw_can_be_undone() {
    let v3 = support::board();
    let board = v3.runtime_board();
    let topology = Topology::new(&board, &v3.landing_nodes()).unwrap();
    let mut pieces = Vec::new();
    for (node, seat, piece) in [
        (2, 0, Piece::Division),
        (1, 1, Piece::Flag),
        (3, 1, Piece::Mine),
        (64, 2, Piece::Platoon),
        (142, 3, Piece::Regiment),
    ] {
        pieces.push(Placement { node, seat, piece });
    }
    let mut pos = Position::new(&topology, &pieces, 0, 0, 69).unwrap();
    let before = pos.clone();
    let mut moves = MoveList::default();
    pos.generate_captures(&mut moves);
    let flag = moves.as_slice()[0];
    assert_eq!((flag.from(), flag.to()), (2, 1));
    assert!(flag.captures_flag() && flag.defender_dies() && !flag.attacker_dies());
    assert!(moves
        .as_slice()
        .iter()
        .all(|m| pos.piece_at(m.to()).is_some()));
    pos.make(flag);
    assert_eq!(pos.defeated(), 1 << 1);
    assert!(pos.piece_at(3).is_none());
    assert_eq!(pos.actor(), 2);
    assert_eq!(pos.quiet_plies(), 0);
    pos.unmake();
    assert!(pos == before);

    // Give seat one a move so the 70th quiet halfmove cannot adjudicate it away.
    pieces.push(Placement {
        node: 5,
        seat: 1,
        piece: Piece::Engineer,
    });
    let mut pos = Position::new(&topology, &pieces, 0, 0, 69).unwrap();
    let before = pos.clone();
    pos.generate(&mut moves);
    let quiet = *moves
        .as_slice()
        .iter()
        .find(|m| pos.piece_at(m.to()).is_none())
        .unwrap();
    pos.make(quiet);
    assert_eq!(pos.defeated(), 0);
    assert_eq!(pos.quiet_plies(), 70);
    assert_eq!(pos.result(), Some(GameResult::Draw));
    assert_eq!(perft(&pos, 0), 1);
    assert_eq!(perft(&pos, 1), 0);
    pos.unmake();
    assert!(pos == before);
}

// Original generator and PlaySession adjudication, with duplicate paths collapsed by endpoint.
const GOLDEN_PERFT: [[u64; 3]; 21] = [
    [42, 1757, 92042],
    [42, 1798, 62465],
    [70, 4047, 201506],
    [79, 4260, 189205],
    [79, 7519, 413446],
    [34, 2927, 192604],
    [22, 3342, 271774],
    [54, 2850, 146055],
    [46, 2071, 59596],
    [53, 1902, 90526],
    [39, 2819, 171469],
    [72, 5563, 220211],
    [44, 2873, 93168],
    [30, 1436, 80639],
    [53, 2269, 96921],
    [56, 3117, 133573],
    [39, 1453, 66845],
    [11, 670, 40819],
    [31, 3084, 139122],
    [55, 1870, 62425],
    [19, 616, 13491],
];

#[test]
fn fast_perft_matches_21_real_jgs_snapshots() {
    let v3 = support::board();
    let runtime = v3.runtime_board();
    let landing = v3.landing_nodes();
    let topology = Topology::new(&runtime, &landing).unwrap();
    let cases = support::samples();
    assert_eq!(cases.len(), GOLDEN_PERFT.len());
    for (snapshot, expected) in cases.into_iter().zip(GOLDEN_PERFT) {
        let fast = Position::new(
            &topology,
            &placements(&snapshot.pieces),
            snapshot.actor,
            snapshot.defeated,
            snapshot.quiet,
        )
        .unwrap();
        let oracle = support::session(
            &runtime,
            &landing,
            snapshot.pieces,
            snapshot.actor,
            snapshot.defeated,
        );
        let label = format!("{} cursor {}", snapshot.name, snapshot.cursor);
        compare_legal_moves(&topology, &fast, &oracle, &label);
        assert_eq!(
            [1, 2, 3].map(|depth| perft(&fast, depth)),
            expected,
            "{label}"
        );
    }
}

#[test]
#[ignore = "independently regenerates golden counts with the original move generator"]
fn old_movegen_real_perft_reference() {
    let board = support::board();
    let runtime = board.runtime_board();
    let landing = board.landing_nodes();
    for (snapshot, expected) in support::samples().into_iter().zip(GOLDEN_PERFT) {
        let pieces = snapshot.pieces.len();
        let mut oracle = support::session(
            &runtime,
            &landing,
            snapshot.pieces,
            snapshot.actor,
            snapshot.defeated,
        );
        let counts = [1, 2, 3].map(|depth| support::old_perft(&mut oracle, depth, snapshot.quiet));
        println!(
            "{} {} {} {:?}",
            snapshot.name, snapshot.cursor, pieces, counts
        );
        assert_eq!(counts, expected);
    }
}

#[derive(Deserialize)]
struct AppendixAnchor {
    file: String,
    cursor: usize,
    actor: u8,
    counts: [u64; 3],
    pieces: Vec<(u16, u8, Piece)>,
}

#[test]
fn fast_perft_matches_supplied_appendix_e_anchors() {
    let v3 = support::board();
    let topology = Topology::new(&v3.runtime_board(), &v3.landing_nodes()).unwrap();
    let anchors: Vec<AppendixAnchor> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/fast-perft-anchors.json"
    ))
    .unwrap();
    assert_eq!(anchors.len(), 3);
    for anchor in anchors {
        let pieces: Vec<_> = anchor
            .pieces
            .into_iter()
            .map(|(node, seat, piece)| Placement { node, seat, piece })
            .collect();
        let fast = Position::new(&topology, &pieces, anchor.actor, 0, 0).unwrap();
        assert_eq!(
            [1, 2, 3].map(|depth| perft(&fast, depth)),
            anchor.counts,
            "{} cursor {}",
            anchor.file,
            anchor.cursor
        );
    }
}

#[test]
#[ignore = "single-threaded release throughput benchmark"]
fn fast_perft_real_throughput() {
    let v3 = support::board();
    let topology = Topology::new(&v3.runtime_board(), &v3.landing_nodes()).unwrap();
    let positions: Vec<_> = support::samples()
        .into_iter()
        .map(|s| {
            Position::new(
                &topology,
                &placements(&s.pieces),
                s.actor,
                s.defeated,
                s.quiet,
            )
            .unwrap()
        })
        .collect();
    let expected = GOLDEN_PERFT.iter().map(|count| count[2]).sum::<u64>();
    let once = || {
        positions
            .iter()
            .map(|p| perft(black_box(p), 3))
            .sum::<u64>()
    };
    assert_eq!(once(), expected);
    let start = Instant::now();
    let count = (0..10).map(|_| once()).sum::<u64>();
    let elapsed = start.elapsed().as_secs_f64();
    println!("{count} perft(3) leaf sequences over 10 repetitions, {elapsed:.3}s, {:.0} leaf sequences/s", count as f64 / elapsed);
    assert_eq!(count, expected * 10);
}
