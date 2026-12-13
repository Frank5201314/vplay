use junqi_core::{event::Event, Board, Piece, RulesConfig};
use junqi_info::{belief::*, InfoState};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
fn fixture() -> (InfoState, RulesConfig, Determinization) {
    let board = Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_play_v2.json"
    ))
    .unwrap();
    let layouts: Vec<junqi_core::Layout> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/sample_layout_only.expected-layouts.json"
    ))
    .unwrap();
    let rules = RulesConfig::fully_resolved_for_tests();
    let events: Vec<_> = layouts
        .into_iter()
        .enumerate()
        .map(|(s, layout)| Event::Setup {
            protocol_version: 1,
            seat: s as u8,
            layout,
        })
        .collect();
    let mut info = InfoState::from_events(0, &board, &rules, &events).unwrap();
    let truth = Determinization {
        assignment: info
            .opponents
            .iter_mut()
            .map(|t| {
                let piece = match &events[t.owner_seat as usize] {
                    Event::Setup { layout, .. } => layout.cells[t.initial_slot as usize].unwrap(),
                    _ => unreachable!(),
                };
                t.known = Some(piece);
                (t.token_id, piece)
            })
            .collect(),
        log_weight: 0.0,
    };
    (info, rules, truth)
}
#[test]
fn opening_worlds_obey_inventory_slots_and_observations() {
    let (mut info, rules, truth) = fixture();
    for t in &mut info.opponents {
        t.known = None;
    }
    assert!(is_consistent(&info, &rules, &truth));
    let sampler = BeliefSampler::new(&info, &rules).unwrap();
    let mut rng = ChaCha8Rng::seed_from_u64(7);
    for _ in 0..1000 {
        let d = sampler.sample(&mut rng, &UniformModel).unwrap();
        assert!(is_consistent(&info, &rules, &d));
        assert!(d.log_weight.is_finite());
    }
    let mut inconsistent = truth.clone();
    inconsistent.assignment.pop();
    assert!(!is_consistent(&info, &rules, &inconsistent));
    let mut info = info.clone();
    info.opponents
        .iter_mut()
        .find(|t| t.initial_slot == 26)
        .unwrap()
        .moved = true;
    assert!(!is_consistent(&info, &rules, &truth));
}
fn permutations(items: &mut [Piece], start: usize, out: &mut Vec<Vec<Piece>>) {
    if start == items.len() {
        out.push(items.to_vec());
        return;
    }
    for i in start..items.len() {
        items.swap(i, start);
        permutations(items, start + 1, out);
        items.swap(i, start);
    }
}
#[test]
fn importance_weighted_small_case_matches_exact_enumeration_and_truth_has_support() {
    let (mut info, rules, truth) = fixture();
    let ids = [84, 80, 71, 65];
    for t in &mut info.opponents {
        if ids.contains(&t.token_id) {
            t.known = None;
        }
    }
    let mut pieces: Vec<_> = ids
        .iter()
        .map(|id| truth.assignment.iter().find(|(t, _)| t == id).unwrap().1)
        .collect();
    let mut candidates = Vec::new();
    permutations(&mut pieces, 0, &mut candidates);
    candidates.sort_by_key(|v| v.iter().map(|p| *p as u8).collect::<Vec<_>>());
    candidates.dedup();
    let mut exact = Vec::new();
    for permutation in candidates {
        let mut d = truth.clone();
        for (id, piece) in ids.iter().zip(&permutation) {
            d.assignment.iter_mut().find(|(t, _)| t == id).unwrap().1 = *piece;
        }
        if is_consistent(&info, &rules, &d) {
            exact.push(permutation);
        }
    }
    assert_eq!(exact.len(), 6);
    let true_key: Vec<_> = ids
        .iter()
        .map(|id| truth.assignment.iter().find(|(t, _)| t == id).unwrap().1)
        .collect();
    assert!(exact.contains(&true_key));
    assert!(1.0 / exact.len() as f64 > 0.0);
    assert!(is_consistent(&info, &rules, &truth));
    let sampler = BeliefSampler::new(&info, &rules).unwrap();
    let mut rng = ChaCha8Rng::seed_from_u64(20261107);
    let mut counts = vec![0.0; exact.len()];
    let mut weights = std::collections::BTreeSet::new();
    for _ in 0..20000 {
        let d = sampler.sample(&mut rng, &UniformModel).unwrap();
        let key: Vec<_> = ids
            .iter()
            .map(|id| d.assignment.iter().find(|(t, _)| t == id).unwrap().1)
            .collect();
        let index = exact.iter().position(|p| *p == key).unwrap();
        counts[index] += d.log_weight.exp();
        weights.insert(d.log_weight.to_bits());
    }
    let total: f64 = counts.iter().sum();
    for count in counts {
        assert!((count / total - 1.0 / 6.0).abs() < 0.015);
    }
    assert!(weights.len() > 1, "test must exercise nonuniform proposals");
}
