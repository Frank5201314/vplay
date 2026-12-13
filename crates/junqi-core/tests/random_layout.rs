use junqi_core::{random_layout, random_layout_with_rules, LayoutStyle, Piece, RulesConfig};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
#[test]
fn ten_thousand_seeds_are_legal_reproducible_and_have_no_obvious_slot_bias() {
    const N: usize = 10_000;
    let mut frequencies = [[0_usize; 12]; 30];
    for seed in 0..N {
        let layout = random_layout(&mut ChaCha8Rng::seed_from_u64(seed as u64));
        layout.validate().unwrap();
        assert_eq!(
            layout,
            random_layout(&mut ChaCha8Rng::seed_from_u64(seed as u64))
        );
        for (slot, cell) in layout.cells.iter().enumerate() {
            if let Some(piece) = cell {
                frequencies[slot][*piece as usize] += 1;
            }
        }
    }
    for (slot, counts) in frequencies.iter().enumerate() {
        for piece in Piece::ALL {
            let camp = junqi_core::CAMP_INDICES.contains(&slot);
            let hq = junqi_core::HEADQUARTERS_INDICES.contains(&slot);
            let flag = if hq { 0.5 } else { 0.0 };
            let mine = if slot < 20 {
                0.0
            } else if hq {
                1.0 / 6.0
            } else {
                1.0 / 3.0
            };
            let bomb = if slot < 5 {
                0.0
            } else {
                (1.0 - flag - mine) / 8.0
            };
            let probability = if camp {
                0.0
            } else {
                match piece {
                    Piece::Flag => flag,
                    Piece::Mine => mine,
                    Piece::Bomb => bomb,
                    _ => (1.0 - flag - mine - bomb) * piece.standard_count() as f64 / 19.0,
                }
            };
            let expected = N as f64 * probability;
            let tolerance = 7.0 * (N as f64 * probability * (1.0 - probability)).sqrt() + 8.0;
            assert!(
                (counts[piece as usize] as f64 - expected).abs() <= tolerance,
                "slot {slot} {piece:?}: actual {}, expected {expected}",
                counts[piece as usize]
            );
        }
    }
}
#[test]
fn alternate_layout_switches_are_honored_and_impossible_inventory_is_rejected() {
    let mut r = RulesConfig {
        layout_camps_must_be_empty: false,
        ..RulesConfig::default()
    };
    for seed in 0..100 {
        random_layout_with_rules(
            &mut ChaCha8Rng::seed_from_u64(seed),
            &r,
            &LayoutStyle::default(),
        )
        .unwrap()
        .validate_with_rules(&r)
        .unwrap();
    }
    r.layout_headquarters_allow_other_pieces = false;
    for seed in 0..100 {
        random_layout_with_rules(
            &mut ChaCha8Rng::seed_from_u64(seed),
            &r,
            &LayoutStyle::default(),
        )
        .unwrap()
        .validate_with_rules(&r)
        .unwrap();
    }
    r.layout_camps_must_be_empty = true;
    assert!(random_layout_with_rules(
        &mut ChaCha8Rng::seed_from_u64(1),
        &r,
        &LayoutStyle::default()
    )
    .is_err());
}
