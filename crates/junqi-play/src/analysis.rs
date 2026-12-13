//! Pure bridge: the engine receives only an immutable, fully visible InfoState.
use junqi_core::{
    movegen::{Move, VerifiedMove},
    BattleResult, Board, Piece, RuleError, RulesConfig,
};
use junqi_engine::open::{
    piece_value, Action, AnalysisDomain, ImmediateGainPreview, MobilityFeatures, PreparedSearch,
};
use junqi_info::InfoState;
use junqi_sim::{OpenContact, OpenDomain, OpenMobility};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

#[derive(Clone)]
pub struct VisibleDomain {
    inner: OpenDomain,
    teams: [u8; 4],
    standard: bool,
}
impl VisibleDomain {
    pub fn new(
        board: Board,
        rules: RulesConfig,
        landing: BTreeSet<u16>,
    ) -> Result<Self, RuleError> {
        // The manual board may retain this experimental setting, but its
        // checkbox is not confirmation of the unresolved multi-arc rule.
        if rules.allow_multiple_arcs {
            return Err(RuleError::UnresolvedRule("allow_multiple_arcs"));
        }
        let teams = rules.seat_teams;
        Ok(Self {
            inner: OpenDomain::new(board, rules, landing)?,
            teams,
            standard: false,
        })
    }
    pub(crate) fn using_standard_rules(mut self) -> Self {
        self.inner = self.inner.using_standard_rules();
        self.standard = true;
        self
    }
    pub fn using_configured_contacts(mut self) -> Self {
        self.inner = self.inner.using_configured_contacts();
        self
    }

    pub fn raw(&self) -> &OpenDomain {
        &self.inner
    }

    fn summarize_mobility(&self, m: &OpenMobility, root_team: u8) -> MobilityFeatures {
        let mut rail: [BTreeSet<u16>; 2] = std::array::from_fn(|_| BTreeSet::new());
        let mut members: [Vec<usize>; 2] = std::array::from_fn(|_| Vec::new());
        let mut camp = [0i32; 2];
        for seat in 0..4 {
            let team = self.teams[seat] as usize;
            rail[team].extend(m.rail_empty[seat].iter().copied());
            members[team].push(seat);
            camp[team] += m.camp_counts[seat];
        }
        let common = std::array::from_fn::<_, 2, _>(|t| {
            m.common_empty[members[t][0]]
                .intersection(&m.common_empty[members[t][1]])
                .count() as i32
        });
        let own = root_team as usize;
        let enemy = 1 - own;
        MobilityFeatures {
            rail_mobility: rail[own].len() as i32 - rail[enemy].len() as i32,
            cooperation: common[own] - common[enemy],
            camps: camp[own] - camp[enemy],
            movegen_calls: m.movegen_calls,
            ..MobilityFeatures::default()
        }
    }
}
impl AnalysisDomain for VisibleDomain {
    fn validate(&self, info: &InfoState) -> Result<(), RuleError> {
        self.inner.validate_info(info)
    }
    fn actions(&self, info: &InfoState, seat: u8) -> Result<Vec<Action>, RuleError> {
        Ok(visible_actions(self.inner.actions(info, seat)?, seat))
    }
    fn actions_with_preview<'a>(
        &'a self,
        info: &'a InfoState,
        seat: u8,
    ) -> Result<(Vec<Action>, ImmediateGainPreview<'a>), RuleError> {
        let (actions, previews) = self.inner.actions_with_previews(info, seat)?;
        Ok((
            visible_actions(actions, seat),
            Box::new(move |action| {
                previews
                    .contact(action.seat, &core_move(action))
                    .map(material_gain)
            }),
        ))
    }
    fn prepare_search<'a>(
        &'a self,
        info: &'a InfoState,
        seat: u8,
    ) -> Result<PreparedSearch<'a>, RuleError> {
        let (actions, batch) = self.inner.actions_with_previews(info, seat)?;
        let batch = Rc::new(batch);
        let for_preview = Rc::clone(&batch);
        Ok(PreparedSearch {
            actions: visible_actions(actions, seat),
            preview: Box::new(move |action| {
                for_preview
                    .contact(action.seat, &core_move(action))
                    .map(material_gain)
            }),
            transition: Some(Box::new(move |action| {
                batch.advance(action.seat, &core_move(action))
            })),
        })
    }
    fn immediate_gain(&self, info: &InfoState, action: &Action) -> Result<i32, RuleError> {
        self.inner
            .preview_contact(info, action.seat, &core_move(action))
            .map(material_gain)
    }
    fn captured_piece(
        &self,
        info: &InfoState,
        action: &Action,
    ) -> Result<Option<Piece>, RuleError> {
        // A contact exists only when the destination holds an enemy piece, so
        // this reports a real capture and not a move into an empty point.
        Ok(self
            .inner
            .preview_contact(info, action.seat, &core_move(action))?
            .map(|contact| contact.defender))
    }
    fn advance(&self, info: &InfoState, action: &Action) -> Result<InfoState, RuleError> {
        self.inner.advance(info, action.seat, &core_move(action))
    }
    fn standard_draw_limit(&self) -> Option<u16> {
        self.standard
            .then(|| RulesConfig::standard().no_capture_draw_steps)
    }
    fn adjudicate_turn(&self, info: &mut InfoState, seat: u8) -> Result<Option<u8>, RuleError> {
        if self.standard {
            self.inner.normalize_standard_turn(info, seat)
        } else {
            Ok(Some(seat))
        }
    }
    fn mobility(&self, info: &InfoState, root_team: u8) -> Result<MobilityFeatures, RuleError> {
        Ok(self.summarize_mobility(&self.inner.mobility(info)?, root_team))
    }
    fn enhanced_mobility(
        &self,
        info: &InfoState,
        root_team: u8,
        next_seat: u8,
    ) -> Result<MobilityFeatures, RuleError> {
        let (mobility, pressure) = self.inner.mobility_including_pressure(info)?;
        let mut threats: [BTreeMap<u16, i32>; 2] = std::array::from_fn(|_| BTreeMap::new());
        let mut center_reachable: [BTreeSet<u16>; 2] = std::array::from_fn(|_| BTreeSet::new());
        let mut center_occupied = [0; 2];
        for seat in 0..4 {
            let team = usize::from(self.teams[seat]);
            for capture in &pressure.contacts[seat] {
                let gain = match capture.result {
                    BattleResult::AttackerWins => piece_value(capture.defender),
                    BattleResult::BothDie => {
                        piece_value(capture.defender) - piece_value(capture.attacker)
                    }
                    BattleResult::DefenderWins => 0,
                };
                if gain > 0 {
                    // Later seats' threats may disappear before they can act.
                    let adjusted = if seat == usize::from(next_seat) {
                        gain
                    } else {
                        gain * 3 / 4
                    };
                    threats[team]
                        .entry(capture.target)
                        .and_modify(|best| *best = (*best).max(adjusted))
                        .or_insert(adjusted);
                }
            }
            center_reachable[team].extend(&pressure.center_reachable[seat]);
            center_occupied[team] += pressure.center_occupied[seat];
        }
        // Value distinct targets with diminishing returns. Several opportunities
        // do not imply they can all be collected on the same turn.
        let threat_score = |team: usize| {
            let mut gains: Vec<_> = threats[team].values().copied().collect();
            gains.sort_unstable_by(|a, b| b.cmp(a));
            gains
                .into_iter()
                .zip([1, 2, 4])
                .map(|(gain, divisor)| gain / divisor)
                .sum::<i32>()
        };
        let center_score =
            |team: usize| 2 * center_occupied[team] + center_reachable[team].len() as i32;
        let own = usize::from(root_team);
        let enemy = 1 - own;
        Ok(MobilityFeatures {
            tactical_pressure: threat_score(own) - threat_score(enemy),
            center_control: center_score(own) - center_score(enemy),
            ..self.summarize_mobility(&mobility, root_team)
        })
    }
}

fn visible_actions(actions: Vec<VerifiedMove>, seat: u8) -> Vec<Action> {
    actions
        .into_iter()
        .map(|m| Action {
            seat,
            from: m.action.from,
            to: m.action.to,
            kind: m.action.kind,
            path: m.path,
        })
        .collect()
}

fn core_move(action: &Action) -> Move {
    Move {
        from: action.from,
        to: action.to,
        kind: action.kind,
    }
}

fn material_gain(contact: Option<OpenContact>) -> i32 {
    let Some(c) = contact else {
        return 0;
    };
    match c.result {
        BattleResult::AttackerWins => piece_value(c.defender),
        BattleResult::DefenderWins => -piece_value(c.attacker),
        BattleResult::BothDie => piece_value(c.defender) - piece_value(c.attacker),
    }
}

pub fn fixtures() -> serde_json::Value {
    let text = [
        include_str!("../../../tests/fixtures/open-analysis/f01.json"),
        include_str!("../../../tests/fixtures/open-analysis/f02.json"),
        include_str!("../../../tests/fixtures/open-analysis/f03.json"),
        include_str!("../../../tests/fixtures/open-analysis/f04.json"),
        include_str!("../../../tests/fixtures/open-analysis/f05.json"),
        include_str!("../../../tests/fixtures/open-analysis/f06.json"),
        include_str!("../../../tests/fixtures/open-analysis/f07.json"),
        include_str!("../../../tests/fixtures/open-analysis/f08.json"),
        include_str!("../../../tests/fixtures/open-analysis/f09.json"),
        include_str!("../../../tests/fixtures/open-analysis/f10.json"),
    ];
    let deep_example: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/open-analysis-performance/depth_10_endgame.json"
    ))
    .expect("validated deep analysis example JSON");
    serde_json::json!({
        "fixtures": text.iter().map(|s| serde_json::from_str::<serde_json::Value>(s)
            .expect("frozen fixture JSON")).collect::<Vec<_>>(),
        "deep_example": deep_example,
    })
}
