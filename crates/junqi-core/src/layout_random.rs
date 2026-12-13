use crate::{Layout, Piece, RuleError, RulesConfig, CAMP_INDICES, HEADQUARTERS_INDICES};
use rand::seq::SliceRandom;
use rand_chacha::ChaCha8Rng;

#[derive(Debug, Clone, Default)]
pub struct LayoutStyle {
    pub flag_preference: Option<u8>,
    pub front_rank_bias: f32,
}

pub fn random_layout(rng: &mut ChaCha8Rng) -> Layout {
    random_layout_with_rules(rng, &RulesConfig::default(), &LayoutStyle::default())
        .expect("default constraints have legal layouts")
}
/// Uniform over distinct legal layouts: flag, mine subset, bomb subset, then a
/// multiset shuffle. Candidate-set sizes are constant for each preceding choice.
pub fn random_layout_with_rules(
    rng: &mut ChaCha8Rng,
    rules: &RulesConfig,
    style: &LayoutStyle,
) -> Result<Layout, RuleError> {
    rules
        .validate()
        .map_err(|e| RuleError::Invalid(e.to_string()))?;
    if style.flag_preference.is_some() || style.front_rank_bias != 0.0 {
        return Err(RuleError::Unsupported("nonuniform layout style"));
    }
    let mut layout = Layout { cells: [None; 30] };
    let flag = *HEADQUARTERS_INDICES.choose(rng).expect("two headquarters");
    let available: Vec<_> = (0..30)
        .filter(|slot| {
            (!rules.layout_camps_must_be_empty || !CAMP_INDICES.contains(slot))
                && (rules.layout_headquarters_allow_other_pieces
                    || !HEADQUARTERS_INDICES.contains(slot)
                    || *slot == flag)
        })
        .collect();
    if available.len() < 25 {
        return Err(RuleError::Invalid(
            "layout switches leave fewer than 25 usable slots".into(),
        ));
    }
    layout.cells[flag] = Some(Piece::Flag);
    let candidates: Vec<_> = available
        .iter()
        .copied()
        .filter(|&slot| slot >= 20 && layout.cells[slot].is_none())
        .collect();
    if candidates.len() < 3 {
        return Err(RuleError::Invalid("not enough mine slots".into()));
    }
    for &slot in candidates.choose_multiple(rng, 3) {
        layout.cells[slot] = Some(Piece::Mine);
    }
    let candidates: Vec<_> = available
        .iter()
        .copied()
        .filter(|&slot| slot >= 5 && layout.cells[slot].is_none())
        .collect();
    if candidates.len() < 2 {
        return Err(RuleError::Invalid("not enough bomb slots".into()));
    }
    for &slot in candidates.choose_multiple(rng, 2) {
        layout.cells[slot] = Some(Piece::Bomb);
    }
    let remaining: Vec<_> = available
        .into_iter()
        .filter(|&slot| layout.cells[slot].is_none())
        .collect();
    let mut bag = Vec::new();
    for piece in Piece::ALL {
        if !matches!(piece, Piece::Flag | Piece::Mine | Piece::Bomb) {
            bag.extend(std::iter::repeat_n(
                Some(piece),
                piece.standard_count() as usize,
            ));
        }
    }
    bag.resize(remaining.len(), None);
    bag.shuffle(rng);
    for (slot, piece) in remaining.into_iter().zip(bag) {
        layout.cells[slot] = piece;
    }
    layout
        .validate_with_rules(rules)
        .map_err(|e| RuleError::Invalid(e.to_string()))?;
    Ok(layout)
}
