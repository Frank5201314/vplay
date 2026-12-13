use crate::ValidationError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnDirection {
    Unconfirmed,
    Clockwise,
    CounterClockwise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepCounting {
    Unconfirmed,
    GlobalPlies,
    PerPlayerMoves,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevealScope {
    Unconfirmed,
    Participants,
    ParticipantsAndAllies,
    Everyone,
    Nobody,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RailBlockers {
    AnyPiece,
    EnemiesOnly,
    EnemiesAndAllies,
    EnemiesAndOwnPieces,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamVictory {
    Unconfirmed,
    BothOpponentsDefeated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeoutCounting {
    Unconfirmed,
    Total,
    Consecutive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupTimeoutAction {
    Unconfirmed,
    Eliminate,
    AutoArrange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurrenderOutcome {
    TeamLoss,
    NoScore,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Assumption {
    pub field: String,
    pub value: serde_json::Value,
    pub rules_section: String,
}

/// Pending choices are data only. `None`/`Unconfirmed` means no rule has been
/// selected. Consumers must resolve such choices before simulating games.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RulesConfig {
    /// RULES.md §5: post-threshold surrender outcome is unspecified.
    pub surrender_outcome: Option<SurrenderOutcome>,
    /// RULES.md §4: false provisionally preserves the defender.
    pub equal_rank_both_die: bool,
    /// RULES.md §4: whether flag capture requires removing every defending mine.
    pub flag_capture_requires_cleared_mines: Option<bool>,
    /// RULES.md §4: commander death reveals the flag.
    pub commander_death_reveals_flag: Option<bool>,
    /// RULES.md §§5,7: physical direction, not a file-order inference.
    pub turn_direction: TurnDirection,
    /// RULES.md §5: starting seat 0..3, if confirmed.
    pub first_seat: Option<u8>,
    /// RULES.md §§5,7: team labels 0/1; provisional opposite-seat assignment.
    pub seat_teams: [u8; 4],
    /// RULES.md §2: which pieces block rail passage.
    pub rail_blockers: RailBlockers,
    /// RULES.md §2: rail captures allowed only at the destination.
    pub rail_capture_only_at_destination: bool,
    /// RULES.md §2: arcs continue non-engineer straight travel.
    pub arc_continues_straight: bool,
    /// RULES.md §2: successive arcs may be traversed.
    pub allow_multiple_arcs: bool,
    /// RULES.md §4: capturing a teammate's piece.
    pub allow_allied_capture: bool,
    /// RULES.md §4: recipients of battle identity reveals.
    pub battle_reveal_scope: RevealScope,
    /// RULES.md §5: defeated player's pieces remain.
    pub defeated_pieces_remain: Option<bool>,
    /// RULES.md §5: passage through defeated player's occupied points.
    pub defeated_pieces_passable: Option<bool>,
    /// RULES.md §5: capturing defeated player's pieces.
    pub defeated_pieces_capturable: Option<bool>,
    /// RULES.md §§5,7: recipients of defeated player identity reveals.
    pub defeated_piece_visibility: RevealScope,
    /// RULES.md §5: when the surviving team wins.
    pub team_victory: TeamVictory,
    /// RULES.md §5: per-turn deadline, None until confirmed.
    pub move_timeout_seconds: Option<u32>,
    /// RULES.md §5: whether a timeout automatically moves a piece.
    pub auto_move_on_timeout: Option<bool>,
    /// RULES.md §5: total or consecutive timeout count.
    pub timeout_counting: TimeoutCounting,
    /// RULES.md §5: confirmed five-timeout elimination threshold.
    pub timeout_limit: u8,
    /// RULES.md §3: arrangement deadline.
    pub setup_timeout_seconds: Option<u32>,
    /// RULES.md §3: consequence of arrangement timeout.
    pub setup_timeout_action: SetupTimeoutAction,
    /// RULES.md §5: confirmed draw threshold.
    pub no_capture_draw_steps: u16,
    /// RULES.md §5: interpretation of those 70 steps.
    pub no_capture_counting: StepCounting,
    /// RULES.md §5: confirmed surrender threshold.
    pub surrender_min_steps: u16,
    /// RULES.md §5: interpretation of those 20 steps.
    pub surrender_counting: StepCounting,
    /// RULES.md §6: two-player no-score threshold.
    pub two_player_no_score_steps: u16,
    /// RULES.md §§5,6: interpretation of those 30 steps.
    pub two_player_score_counting: StepCounting,
    /// RULES.md §6: four-player no-score threshold.
    pub four_player_no_score_steps: u16,
    /// RULES.md §§5,6: interpretation of those 40 steps.
    pub four_player_score_counting: StepCounting,
    /// RULES.md §7: teammate can see own identities.
    pub ally_identities_visible: bool,
    /// RULES.md §3: sample-derived, default arrangement camps are empty.
    pub layout_camps_must_be_empty: bool,
    /// RULES.md §3: sample-derived, other pieces may occupy headquarters.
    pub layout_headquarters_allow_other_pieces: bool,
}

impl Default for RulesConfig {
    fn default() -> Self {
        Self {
            surrender_outcome: None, // RULES.md §5: unresolved outcome, distinct from escape.
            equal_rank_both_die: true, // §4: provisional common rule.
            flag_capture_requires_cleared_mines: None, // §4: unresolved.
            commander_death_reveals_flag: None, // §4: unresolved.
            turn_direction: TurnDirection::Unconfirmed, // §§5,7.
            first_seat: None,        // §5: unresolved.
            seat_teams: [0, 1, 0, 1], // §§5,7: 待确认.
            rail_blockers: RailBlockers::AnyPiece, // §2: provisional default.
            rail_capture_only_at_destination: true, // §2: provisional default.
            arc_continues_straight: true, // §2: provisional default.
            allow_multiple_arcs: true, // §2: provisional default.
            allow_allied_capture: false, // §4: provisional default.
            battle_reveal_scope: RevealScope::Unconfirmed, // §4.
            defeated_pieces_remain: None, // §5: unresolved.
            defeated_pieces_passable: None, // §5: unresolved.
            defeated_pieces_capturable: None, // §5: unresolved.
            defeated_piece_visibility: RevealScope::Unconfirmed, // §§5,7.
            team_victory: TeamVictory::BothOpponentsDefeated, // §5: provisional.
            move_timeout_seconds: None, // §5: unresolved.
            auto_move_on_timeout: None, // §5: unresolved.
            timeout_counting: TimeoutCounting::Unconfirmed, // §5.
            timeout_limit: 5,        // §5: confirmed threshold.
            setup_timeout_seconds: None, // §3: unresolved.
            setup_timeout_action: SetupTimeoutAction::Unconfirmed, // §3.
            no_capture_draw_steps: 70, // §5: confirmed threshold.
            no_capture_counting: StepCounting::Unconfirmed, // §5.
            surrender_min_steps: 20, // §5: confirmed threshold.
            surrender_counting: StepCounting::Unconfirmed, // §5.
            two_player_no_score_steps: 30, // §6: confirmed threshold.
            two_player_score_counting: StepCounting::Unconfirmed, // §§5,6.
            four_player_no_score_steps: 40, // §6: confirmed threshold.
            four_player_score_counting: StepCounting::Unconfirmed, // §§5,6.
            ally_identities_visible: false, // §7: provisional default.
            layout_camps_must_be_empty: true, // §3: single-sample evidence.
            layout_headquarters_allow_other_pieces: true, // §3: single-sample evidence.
        }
    }
}

impl RulesConfig {
    /// Confirmed V-Play analysis and arena rules from RULES.md v4.
    /// The caller may take the initial seat from a replay. Match deadlines,
    /// surrender and settlement policies are outside this profile's scope.
    pub fn standard() -> Self {
        Self {
            equal_rank_both_die: true,
            flag_capture_requires_cleared_mines: Some(false),
            commander_death_reveals_flag: Some(true),
            turn_direction: TurnDirection::CounterClockwise,
            first_seat: Some(0),
            seat_teams: [0, 1, 0, 1],
            rail_blockers: RailBlockers::AnyPiece,
            rail_capture_only_at_destination: true,
            arc_continues_straight: true,
            allow_multiple_arcs: false,
            allow_allied_capture: false,
            battle_reveal_scope: RevealScope::Nobody,
            defeated_pieces_remain: Some(false),
            defeated_pieces_passable: Some(false),
            defeated_pieces_capturable: Some(false),
            defeated_piece_visibility: RevealScope::Nobody,
            team_victory: TeamVictory::BothOpponentsDefeated,
            no_capture_draw_steps: 70,
            no_capture_counting: StepCounting::GlobalPlies,
            ally_identities_visible: false,
            layout_camps_must_be_empty: true,
            layout_headquarters_allow_other_pieces: true,
            ..Self::default()
        }
    }

    /// Explicit simulation assumptions; not confirmed QQ rules. Deadlines remain unresolved.
    pub fn provisional_v1() -> Self {
        Self {
            commander_death_reveals_flag: Some(false),
            flag_capture_requires_cleared_mines: Some(false),
            turn_direction: TurnDirection::CounterClockwise,
            first_seat: Some(0),
            defeated_pieces_remain: Some(true),
            defeated_pieces_passable: Some(false),
            defeated_pieces_capturable: Some(false),
            battle_reveal_scope: RevealScope::Participants,
            defeated_piece_visibility: RevealScope::Nobody,
            no_capture_counting: StepCounting::GlobalPlies,
            surrender_counting: StepCounting::GlobalPlies,
            two_player_score_counting: StepCounting::GlobalPlies,
            four_player_score_counting: StepCounting::GlobalPlies,
            timeout_counting: TimeoutCounting::Total,
            auto_move_on_timeout: Some(false),
            ..Self::default()
        }
    }

    /// **不代表 QQ 实际规则**。Only compiled for tests / explicit test-util feature.
    #[cfg(any(test, feature = "test-util"))]
    pub fn fully_resolved_for_tests() -> Self {
        Self {
            move_timeout_seconds: Some(30),
            setup_timeout_seconds: Some(120),
            setup_timeout_action: SetupTimeoutAction::Eliminate,
            surrender_outcome: Some(SurrenderOutcome::TeamLoss),
            ..Self::provisional_v1()
        }
    }

    pub fn assumptions(&self) -> Vec<Assumption> {
        let fields = [
            ("commander_death_reveals_flag", "4"),
            ("flag_capture_requires_cleared_mines", "4"),
            ("turn_direction", "5,7"),
            ("first_seat", "5"),
            ("seat_teams", "5,7"),
            ("defeated_pieces_remain", "5"),
            ("defeated_pieces_passable", "5"),
            ("defeated_pieces_capturable", "5"),
            ("battle_reveal_scope", "4"),
            ("defeated_piece_visibility", "5,7"),
            ("no_capture_counting", "5"),
            ("surrender_counting", "5"),
            ("two_player_score_counting", "5,6"),
            ("four_player_score_counting", "5,6"),
            ("timeout_counting", "5"),
            ("auto_move_on_timeout", "5"),
            ("equal_rank_both_die", "4"),
            ("rail_blockers", "2"),
            ("rail_capture_only_at_destination", "2"),
            ("arc_continues_straight", "2"),
            ("allow_multiple_arcs", "2"),
            ("allow_allied_capture", "4"),
            ("team_victory", "5"),
            ("ally_identities_visible", "7"),
            ("layout_camps_must_be_empty", "3"),
            ("layout_headquarters_allow_other_pieces", "3"),
        ];
        let value = serde_json::to_value(self).expect("RulesConfig serialization is infallible");
        fields
            .into_iter()
            .map(|(field, section)| Assumption {
                field: field.into(),
                value: value[field].clone(),
                rules_section: format!("RULES.md §{section}"),
            })
            .collect()
    }
    pub fn from_json(json: &str) -> Result<Self, ValidationError> {
        let rules: Self =
            serde_json::from_str(json).map_err(|e| ValidationError(format!("rules JSON: {e}")))?;
        rules.validate()?;
        Ok(rules)
    }

    pub fn to_json(&self) -> Result<String, ValidationError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| ValidationError(format!("rules JSON: {e}")))
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.seat_teams.iter().filter(|&&team| team == 0).count() != 2
            || self.seat_teams.iter().filter(|&&team| team == 1).count() != 2
        {
            return Err(ValidationError(
                "seat_teams must contain two 0s and two 1s".into(),
            ));
        }
        if self.first_seat.is_some_and(|seat| seat >= 4) {
            return Err(ValidationError("first_seat must be 0..3".into()));
        }
        if self.move_timeout_seconds == Some(0)
            || self.setup_timeout_seconds == Some(0)
            || self.timeout_limit == 0
            || self.no_capture_draw_steps == 0
        {
            return Err(ValidationError(
                "timeouts and no-capture draw threshold must be positive".into(),
            ));
        }
        Ok(())
    }
}
