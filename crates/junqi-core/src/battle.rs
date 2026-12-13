use crate::{Piece, RulesConfig};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BattleResult {
    AttackerWins,
    DefenderWins,
    BothDie,
}

/// Pure contact outcome (RULES.md §4), without movement, teams, flag-capture
/// eligibility, elimination, or information reveal. Bombs always destroy both.
/// Non-bomb capture of a flag returns AttackerWins, not game-over.
///
/// To keep the 12×12 domain total, immobile attacking mines/flags use the same
/// contact ordering as defense. These entries do not authorize an actual move.
/// With `equal_rank_both_die = false`, ties preserve the defender (provisional).
pub fn resolve_battle(attacker: Piece, defender: Piece, rules: &RulesConfig) -> BattleResult {
    use BattleResult::*;
    use Piece::*;
    if attacker == Bomb || defender == Bomb {
        return BothDie;
    }
    if attacker == defender {
        return if rules.equal_rank_both_die {
            BothDie
        } else {
            DefenderWins
        };
    }
    let attacker_wins = match (attacker, defender) {
        (_, Flag) => true,
        (Flag, _) => false,
        (Engineer, Mine) => true,
        (_, Mine) => false,
        (Mine, Engineer) => false,
        (Mine, _) => true,
        _ => attacker.rank() > defender.rank(),
    };
    if attacker_wins {
        AttackerWins
    } else {
        DefenderWins
    }
}
