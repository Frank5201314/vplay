use junqi_core::{resolve_battle, BattleResult, Piece, RulesConfig, STANDARD_COUNTS};

#[test]
fn all_144_ordered_pairs_match_the_rules_table() {
    // Columns and rows: flag, mine, bomb, commander, general, division,
    // brigade, regiment, battalion, company, platoon, engineer.
    // A = attacker wins, D = defender wins, B = both die.
    let table = [
        "B D B D D D D D D D D D",
        "A B B A A A A A A A A D",
        "B B B B B B B B B B B B",
        "A D B B A A A A A A A A",
        "A D B D B A A A A A A A",
        "A D B D D B A A A A A A",
        "A D B D D D B A A A A A",
        "A D B D D D D B A A A A",
        "A D B D D D D D B A A A",
        "A D B D D D D D D B A A",
        "A D B D D D D D D D B A",
        "A A B D D D D D D D D B",
    ];
    let mut pairs = 0;
    for (row, attacker) in Piece::ALL.into_iter().enumerate() {
        let entries: Vec<_> = table[row].split_whitespace().collect();
        assert_eq!(entries.len(), 12);
        for (col, defender) in Piece::ALL.into_iter().enumerate() {
            let expected = match entries[col] {
                "A" => BattleResult::AttackerWins,
                "D" => BattleResult::DefenderWins,
                "B" => BattleResult::BothDie,
                _ => unreachable!(),
            };
            assert_eq!(
                resolve_battle(attacker, defender, &RulesConfig::default()),
                expected,
                "attacker={attacker:?}, defender={defender:?}"
            );
            pairs += 1;
        }
    }
    assert_eq!(pairs, 144);
}

#[test]
fn disabling_equal_rank_both_die_preserves_the_defender_except_for_bombs() {
    let rules = RulesConfig {
        equal_rank_both_die: false,
        ..RulesConfig::default()
    };
    for piece in Piece::ALL {
        let expected = if piece == Piece::Bomb {
            BattleResult::BothDie
        } else {
            BattleResult::DefenderWins
        };
        assert_eq!(resolve_battle(piece, piece, &rules), expected);
    }
}

#[test]
fn standard_inventory_and_piece_names_are_stable() {
    assert_eq!(STANDARD_COUNTS, [1, 3, 2, 1, 1, 2, 2, 2, 2, 3, 3, 3]);
    assert_eq!(STANDARD_COUNTS.iter().sum::<u8>(), 25);
    let names = [
        "军旗", "地雷", "炸弹", "司令", "军长", "师长", "旅长", "团长", "营长", "连长", "排长",
        "工兵",
    ];
    for (index, piece) in Piece::ALL.into_iter().enumerate() {
        assert_eq!(piece.standard_count(), STANDARD_COUNTS[index]);
        assert_eq!(serde_json::to_value(piece).unwrap(), names[index]);
        assert_eq!(
            serde_json::from_value::<Piece>(serde_json::json!(names[index])).unwrap(),
            piece
        );
    }
}
