use junqi_core::{Layout, Piece::*, RulesConfig};

fn legal() -> Layout {
    Layout {
        cells: [
            Some(Commander),
            Some(General),
            Some(Division),
            Some(Division),
            Some(Brigade),
            Some(Brigade),
            None,
            Some(Regiment),
            None,
            Some(Regiment),
            Some(Battalion),
            Some(Battalion),
            None,
            Some(Company),
            Some(Company),
            Some(Company),
            None,
            Some(Platoon),
            None,
            Some(Platoon),
            Some(Mine),
            Some(Mine),
            Some(Mine),
            Some(Bomb),
            Some(Bomb),
            Some(Engineer),
            Some(Flag),
            Some(Engineer),
            Some(Platoon),
            Some(Engineer),
        ],
    }
}

#[test]
fn legal_arrangement_and_both_flag_positions_are_accepted() {
    let mut layout = legal();
    layout.validate().unwrap();
    layout.cells.swap(26, 28);
    layout.validate().unwrap();
    let json = serde_json::to_string(&layout).unwrap();
    assert_eq!(serde_json::from_str::<Layout>(&json).unwrap(), layout);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&json)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        30
    );
}

#[test]
fn incorrect_quantity_of_each_piece_is_rejected() {
    for piece in junqi_core::Piece::ALL {
        let mut layout = legal();
        let index = layout
            .cells
            .iter()
            .position(|cell| *cell == Some(piece))
            .unwrap();
        layout.cells[index] = None;
        assert!(layout.validate().unwrap_err().to_string().contains("count"));
    }
}

#[test]
fn individual_placement_rules_have_independent_failure_cases() {
    for (from, to, message) in [
        (26, 25, "flag"),
        (20, 0, "mine"),
        (23, 0, "bomb"),
        (0, 6, "camp"),
    ] {
        let mut layout = legal();
        layout.cells.swap(from, to);
        assert!(
            layout.validate().unwrap_err().to_string().contains(message),
            "{message}"
        );
    }
}

#[test]
fn fixed_size_layout_rejects_short_long_or_unknown_json() {
    for json in [
        "[]",
        "[null]",
        &format!("[{}]", vec!["null"; 31].join(",")),
        "[\"unknown\"]",
    ] {
        assert!(serde_json::from_str::<Layout>(json).is_err());
    }
}

#[test]
fn sample_derived_policies_are_configurable() {
    let mut layout = legal();
    layout.cells.swap(0, 6);
    let rules = RulesConfig {
        layout_camps_must_be_empty: false,
        ..RulesConfig::default()
    };
    layout.validate_with_rules(&rules).unwrap();
    let rules = RulesConfig {
        layout_headquarters_allow_other_pieces: false,
        ..RulesConfig::default()
    };
    assert!(legal()
        .validate_with_rules(&rules)
        .unwrap_err()
        .to_string()
        .contains("headquarters"));
}
