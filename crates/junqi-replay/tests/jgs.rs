use junqi_replay::{parse_jgs, JgsError};

const SAMPLE: &[u8] = include_bytes!("../../../tests/fixtures/sample_layout_only.jgs");

#[test]
fn golden_layouts_match_all_120_cells_of_the_reference_script() {
    // Expected file transcribed independently from tools/parse_jgs_reference.py.
    // The importer and tests never execute that script.
    let expected: Vec<junqi_core::Layout> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/sample_layout_only.expected-layouts.json"
    ))
    .unwrap();
    let imported = parse_jgs(SAMPLE).unwrap();
    assert_eq!(imported.seats.len(), 4);
    for (seat, expected_layout) in expected.iter().enumerate() {
        assert_eq!(imported.seats[seat].seat as usize, seat);
        assert_eq!(&imported.seats[seat].layout, expected_layout);
        imported.seats[seat].layout.validate().unwrap();
    }
    let json = serde_json::to_value(&imported).unwrap();
    assert!(json["raw_unknown"].is_object());
    assert_eq!(json["seats"][0]["layout"].as_array().unwrap().len(), 30);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn every_undocumented_byte_is_preserved_without_interpretation() {
    let mut bytes = SAMPLE.to_vec();
    // Including formerly zero-filled fields and nickname padding.
    bytes[10] = 0xfd;
    bytes[36] = 0x91;
    bytes[59] = 0x92;
    bytes[90] = 0x93;
    bytes.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
    let imported = parse_jgs(&bytes).unwrap();
    assert_eq!(imported.raw_unknown.bytes_10_20, hex(&bytes[10..20]));
    for seat in 0..4 {
        let base = 20 + 88 * seat;
        let raw = &imported.raw_unknown.seat_blocks[seat];
        assert_eq!(raw.bytes_0_12, hex(&bytes[base..base + 12]));
        assert_eq!(raw.bytes_16_20, hex(&bytes[base + 16..base + 20]));
        assert_eq!(raw.nickname_bytes_20_40, hex(&bytes[base + 20..base + 40]));
        assert_eq!(raw.bytes_70_88, hex(&bytes[base + 70..base + 88]));
    }
    assert_eq!(imported.raw_unknown.bytes_372_end, hex(&bytes[372..]));
}

#[test]
fn gbk_names_decode_strictly_and_invalid_names_keep_hex() {
    let mut bytes = SAMPLE.to_vec();
    bytes[40..60].fill(0);
    bytes[40..44].copy_from_slice(&[0xd6, 0xd0, 0xce, 0xc4]);
    assert_eq!(parse_jgs(&bytes).unwrap().seats[0].nickname, "中文");
    bytes[40..60].fill(0);
    bytes[40] = 0x81; // Truncated GBK lead byte before NUL padding.
    let imported = parse_jgs(&bytes).unwrap();
    assert_eq!(imported.seats[0].nickname, "hex:81");
    assert_eq!(
        imported.raw_unknown.seat_blocks[0].nickname_bytes_20_40,
        hex(&bytes[40..60])
    );
    bytes[40..60].fill(b'a'); // A full-width field need not contain NUL.
    assert_eq!(parse_jgs(&bytes).unwrap().seats[0].nickname, "a".repeat(20));
}

#[test]
fn bad_magic_seat_codes_and_layouts_report_context() {
    let mut bytes = SAMPLE.to_vec();
    bytes[0] ^= 1;
    assert!(matches!(parse_jgs(&bytes), Err(JgsError::BadMagic)));
    for actual in [1_u32, 4, u32::MAX] {
        let mut bytes = SAMPLE.to_vec();
        bytes[32..36].copy_from_slice(&actual.to_le_bytes());
        assert!(matches!(
            parse_jgs(&bytes),
            Err(JgsError::InvalidSeat { block: 0, .. })
        ));
    }
    for code in [1, 14, 255] {
        let mut bytes = SAMPLE.to_vec();
        bytes[60] = code;
        assert!(matches!(
            parse_jgs(&bytes),
            Err(JgsError::InvalidPiece {
                seat: 0,
                index: 0,
                ..
            })
        ));
    }
    let mut bytes = SAMPLE.to_vec();
    bytes[60] = 0;
    assert!(matches!(
        parse_jgs(&bytes),
        Err(JgsError::InvalidLayout { seat: 0, .. })
    ));
    let mut bytes = SAMPLE.to_vec();
    bytes.swap(60, 67); // Bomb in front row.
    assert!(parse_jgs(&bytes).unwrap_err().to_string().contains("bomb"));
}

#[test]
fn every_truncated_prefix_is_rejected_without_panicking() {
    for length in 0..SAMPLE.len() {
        let result = std::panic::catch_unwind(|| parse_jgs(&SAMPLE[..length]));
        assert!(
            matches!(result.unwrap(), Err(JgsError::TooShort { actual, .. }) if actual == length)
        );
    }
}

fn check_no_panic(bytes: &[u8]) {
    let result = std::panic::catch_unwind(|| parse_jgs(bytes)).expect("parser must not panic");
    if let Ok(imported) = result {
        assert_eq!(imported.seats.len(), 4);
        for seat in imported.seats {
            seat.layout.validate().unwrap();
        }
    }
}

#[test]
fn every_single_bit_flip_and_seeded_random_mutation_is_panic_free() {
    for index in 0..SAMPLE.len() {
        for bit in 0..8 {
            let mut bytes = SAMPLE.to_vec();
            bytes[index] ^= 1 << bit;
            check_no_panic(&bytes);
        }
    }
    let mut seed = 0x4a47_5300_2026_1107_u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize
    };
    for _ in 0..2000 {
        let mut bytes = SAMPLE.to_vec();
        for _ in 0..(1 + next() % 16) {
            let index = next() % bytes.len();
            bytes[index] ^= next() as u8;
        }
        let length = next() % (bytes.len() + 1);
        bytes.truncate(length);
        check_no_panic(&bytes);
    }
    for _ in 0..1000 {
        let length = next() % 1025;
        let bytes: Vec<_> = (0..length).map(|_| next() as u8).collect();
        check_no_panic(&bytes);
    }
}

#[test]
fn replay_import_maps_file_seats_and_stops_at_unverified_records() {
    use junqi_core::{Board, RulesConfig};
    use junqi_replay::decode_jgs_replay;
    use std::collections::BTreeSet;

    let raw = include_bytes!("../../../materials/jgs-v2/replay1.jgs");
    let board = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    let landing: BTreeSet<_> = board.nodes.iter().map(|node| node.id).collect();
    let decoded = decode_jgs_replay(raw, &board, &landing, &RulesConfig::default()).unwrap();
    assert_eq!(decoded.total_moves, 73);
    assert_eq!(decoded.total_records, 80);
    assert_eq!(decoded.initial.len(), 100);
    let placements = |x, y| {
        let node = board.nodes.iter().find(|n| (n.x, n.y) == (x, y)).unwrap();
        decoded
            .initial
            .iter()
            .find(|piece| piece.node == node.id)
            .unwrap()
    };
    let imported = parse_jgs(raw).unwrap();
    assert_eq!(
        placements(12, 8).piece,
        imported.seats[0].layout.cells[7].unwrap()
    );
    assert_eq!(
        placements(6, 5).piece,
        imported.seats[3].layout.cells[4].unwrap()
    );
    let first = &decoded.moves[0];
    assert_eq!(first.seat, 0);
    assert_eq!(first.from, placements(12, 8).node);
    assert_eq!(first.battle, None);
    assert!(!first.engineer_only);
    let engineer_turn = &decoded.moves[10];
    let source = board.node(engineer_turn.from).unwrap();
    let target = board.node(engineer_turn.to).unwrap();
    assert_eq!((source.x, source.y, target.x, target.y), (5, 8, 6, 3));
    assert!(engineer_turn.engineer_only);

    let mut unknown = raw.to_vec();
    unknown[0x19c + 10] = 0x7e;
    let stopped = decode_jgs_replay(&unknown, &board, &landing, &RulesConfig::default()).unwrap();
    assert_eq!(stopped.moves.len(), 1);
    assert!(stopped.stop_reason.unwrap().contains("0x7e"));

    assert!(decode_jgs_replay(
        &raw[..raw.len() - 1],
        &board,
        &landing,
        &RulesConfig::default()
    )
    .is_err());
}

#[test]
fn replay_system_records_clear_the_mapped_seat_before_the_next_move() {
    use junqi_core::{Board, RulesConfig};
    use junqi_replay::decode_jgs_replay;
    use std::collections::BTreeSet;

    const START: usize = 0x19c;
    let raw = include_bytes!("../../../materials/jgs-v2/replay1.jgs");
    let board = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    let landing: BTreeSet<_> = board.nodes.iter().map(|node| node.id).collect();
    let mut replay = raw[..START].to_vec();
    replay.extend_from_slice(&[0xf5, 0x03, 1, 4, 0, 0, 0, 0, 0, 0]);
    replay.extend_from_slice(&[0xf5, 0x04, 1, 0, 0, 0, 0, 0, 0, 0]);
    replay.extend_from_slice(&raw[START..START + 10]);
    replay.extend_from_slice(&[0; 8]);
    let size = u16::try_from(replay.len() - 24).unwrap().to_le_bytes();
    replay[0x12..0x14].copy_from_slice(&size);

    let decoded = decode_jgs_replay(&replay, &board, &landing, &RulesConfig::default()).unwrap();
    assert_eq!(decoded.system_records.len(), 2);
    assert_eq!(decoded.system_records[0].removed_seat, Some(3));
    assert_eq!(decoded.system_records[0].after_move, 0);
    assert_eq!(decoded.system_records[1].removed_seat, None);
    assert_eq!(decoded.moves.len(), 1);
    assert!(decoded.stop_reason.is_none());

    // File seat 0 is East. Its first move cannot start after all its pieces have left.
    replay[START + 2] = 0;
    replay[START + 12] = 0;
    let decoded = decode_jgs_replay(&replay, &board, &landing, &RulesConfig::default()).unwrap();
    assert_eq!(decoded.system_records[0].removed_seat, Some(0));
    assert!(decoded.moves.is_empty());
    assert!(decoded.stop_reason.unwrap().contains("起点没有棋子"));

    // A status event for a different seat can't remove or otherwise change that seat.
    replay[START + 12] = 1;
    let decoded = decode_jgs_replay(&replay, &board, &landing, &RulesConfig::default()).unwrap();
    assert_eq!(decoded.system_records.len(), 1);
    assert!(decoded.stop_reason.unwrap().contains("座位状态"));
}
