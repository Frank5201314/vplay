//! Approved V-Play branch. Every position entering search is an InfoState.
use junqi_core::{movegen::MoveKind, Piece, RuleError};
use junqi_info::{
    open::{open_pieces, visit_open_pieces},
    InfoState,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub const ANALYSIS_VERSION: u32 = 1;
pub const EVALUATION_VERSION: &str = "open-material-rail-coop-v1";
pub const PRESSURE_EVALUATION_VERSION: &str = "open-center-pressure-v2";
pub const MAX_PRESSURE_DEPTH: u8 = 10;
pub const MAX_PRESSURE_NODES: u64 = 5_000_000;
/// Extra plies spent resolving a capture chain below the search horizon.
pub const QUIESCENCE_MAX_PLIES: u8 = 4;
/// Live pieces above which the capture chain is not worth resolving.
///
/// The extension generates every legal move of the side to move before it
/// knows whether a capture exists, so a quiet position pays the move
/// generation twice: once for the extension and once for the static
/// evaluation. In a full opening that doubles the cost for almost no
/// tactical insight, because the pieces are not yet in contact. Contact
/// positions and endgames have fewer pieces and are where a recapture
/// actually changes the answer, so the extension is kept for those.
pub const QUIESCENCE_MAX_PIECES: usize = 60;
pub const SEARCH_VERSION: &str = "quiescence-v1";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchStyle {
    Classic,
    Pressure,
}

impl SearchStyle {
    fn max_depth(self) -> u8 {
        match self {
            Self::Classic => 4,
            Self::Pressure => MAX_PRESSURE_DEPTH,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameters {
    pub root_seat: u8,
    pub order: [u8; 4],
    pub seat_teams: [u8; 4],
    pub max_depth: u8,
    pub node_budget: u64,
}
impl Parameters {
    pub fn validate(&self) -> Result<(), RuleError> {
        self.validate_for_style(SearchStyle::Classic)
    }

    pub fn validate_for_style(&self, style: SearchStyle) -> Result<(), RuleError> {
        let mut order = self.order;
        order.sort_unstable();
        let max_depth = style.max_depth();
        let max_nodes = match style {
            SearchStyle::Classic => 100_000,
            SearchStyle::Pressure => MAX_PRESSURE_NODES,
        };
        if order != [0, 1, 2, 3]
            || self.root_seat >= 4
            || !(1..=max_depth).contains(&self.max_depth)
            || !(1..=max_nodes).contains(&self.node_budget)
            || self.seat_teams.iter().filter(|&&t| t == 0).count() != 2
            || self.seat_teams.iter().filter(|&&t| t == 1).count() != 2
        {
            return Err(RuleError::Invalid(format!(
                "分析须明确四席顺序、行动方、深度 1–{max_depth} 及节点预算 1–{max_nodes}"
            )));
        }
        Ok(())
    }
    fn next(&self, seat: u8) -> u8 {
        self.order[(self
            .order
            .iter()
            .position(|&s| s == seat)
            .expect("validated seat")
            + 1)
            % 4]
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub seat: u8,
    pub from: u16,
    pub to: u16,
    pub kind: MoveKind,
    pub path: Vec<u16>,
}
impl Action {
    fn key(&self) -> (u8, u16, u16, MoveKind) {
        (self.seat, self.from, self.to, self.kind)
    }
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MobilityFeatures {
    pub rail_mobility: i32,
    pub cooperation: i32,
    pub camps: i32,
    pub movegen_calls: u64,
    pub tactical_pressure: i32,
    pub center_control: i32,
}

pub type ImmediateGainPreview<'a> = Box<dyn Fn(&Action) -> Result<i32, RuleError> + 'a>;
pub type PreparedTransition<'a> = dyn Fn(&Action) -> Result<InfoState, RuleError> + 'a;

pub struct PreparedSearch<'a> {
    pub actions: Vec<Action>,
    pub preview: ImmediateGainPreview<'a>,
    pub transition: Option<Box<PreparedTransition<'a>>>,
}

/// Implementations use only their immutable configuration and the supplied visible state.
/// They must not read an external session or hidden identities.
pub trait AnalysisDomain {
    fn validate(&self, info: &InfoState) -> Result<(), RuleError>;
    fn actions(&self, info: &InfoState, seat: u8) -> Result<Vec<Action>, RuleError>;
    fn immediate_gain(&self, info: &InfoState, action: &Action) -> Result<i32, RuleError>;
    /// The enemy piece this action takes, when the destination is occupied.
    /// `Ok(None)` means the action does not capture anything.
    ///
    /// Quiescence search uses this to resolve capture chains below the search
    /// horizon. Domains that cannot describe captures keep the default, so
    /// their leaves stay static and their results stay unchanged.
    fn captured_piece(
        &self,
        _info: &InfoState,
        _action: &Action,
    ) -> Result<Option<Piece>, RuleError> {
        Ok(None)
    }
    /// Prepare reusable position data. Individual previews must remain lazy so
    /// search can check its stop state and observe rule errors in action order.
    fn actions_with_preview<'a>(
        &'a self,
        info: &'a InfoState,
        seat: u8,
    ) -> Result<(Vec<Action>, ImmediateGainPreview<'a>), RuleError> {
        let actions = self.actions(info, seat)?;
        Ok((
            actions,
            Box::new(move |action| self.immediate_gain(info, action)),
        ))
    }
    /// Reuse a verified legal batch when the domain can bind transitions to the
    /// exact snapshot and acting seat. All other domains keep the checked advance path.
    fn prepare_search<'a>(
        &'a self,
        info: &'a InfoState,
        seat: u8,
    ) -> Result<PreparedSearch<'a>, RuleError> {
        let (actions, preview) = self.actions_with_preview(info, seat)?;
        Ok(PreparedSearch {
            actions,
            preview,
            transition: None,
        })
    }
    fn advance(&self, info: &InfoState, action: &Action) -> Result<InfoState, RuleError>;
    fn standard_draw_limit(&self) -> Option<u16> {
        None
    }
    fn adjudicate_turn(&self, _info: &mut InfoState, seat: u8) -> Result<Option<u8>, RuleError> {
        Ok(Some(seat))
    }
    fn mobility(&self, info: &InfoState, root_team: u8) -> Result<MobilityFeatures, RuleError>;
    fn enhanced_mobility(
        &self,
        info: &InfoState,
        root_team: u8,
        _next_seat: u8,
    ) -> Result<MobilityFeatures, RuleError> {
        self.mobility(info, root_team)
    }
}
pub fn piece_value(piece: Piece) -> i32 {
    match piece {
        Piece::Commander => 1000,
        Piece::General => 800,
        Piece::Division => 600,
        Piece::Brigade => 450,
        Piece::Regiment => 320,
        Piece::Battalion => 240,
        Piece::Company => 180,
        Piece::Platoon => 130,
        Piece::Engineer => 200,
        Piece::Bomb => 500,
        Piece::Mine => 250,
        Piece::Flag => 0,
    }
}
pub fn material(info: &InfoState, teams: &[u8; 4], root_team: u8) -> Result<i32, RuleError> {
    let mut total = 0;
    visit_open_pieces(info, |p| {
        let value = piece_value(p.piece);
        if teams[p.seat as usize] == root_team {
            total += value;
        } else {
            total -= value;
        }
    })?;
    Ok(total)
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Breakdown {
    pub material: i32,
    pub rail_mobility: i32,
    pub cooperation: i32,
    pub camps: i32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tactical_pressure: i32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub center_control: i32,
    pub total: i32,
}

fn is_zero(value: &i32) -> bool {
    *value == 0
}

pub fn evaluate<D: AnalysisDomain>(
    domain: &D,
    info: &InfoState,
    p: &Parameters,
) -> Result<(Breakdown, u64), RuleError> {
    evaluate_with_style(domain, info, p, p.root_seat, SearchStyle::Classic)
}

pub fn evaluate_with_style<D: AnalysisDomain>(
    domain: &D,
    info: &InfoState,
    p: &Parameters,
    next_seat: u8,
    style: SearchStyle,
) -> Result<(Breakdown, u64), RuleError> {
    let team = p.seat_teams[p.root_seat as usize];
    let f = match style {
        SearchStyle::Classic => domain.mobility(info, team)?,
        SearchStyle::Pressure => domain.enhanced_mobility(info, team, next_seat)?,
    };
    let m = material(info, &p.seat_teams, team)?;
    let (tactical_pressure, center_control) = match style {
        SearchStyle::Classic => (0, 0),
        SearchStyle::Pressure => (f.tactical_pressure / 4, 5 * f.center_control),
    };
    let camps = 4 * f.camps;
    Ok((
        Breakdown {
            material: m,
            rail_mobility: f.rail_mobility,
            cooperation: f.cooperation,
            camps,
            tactical_pressure,
            center_control,
            total: m + f.rail_mobility + f.cooperation + camps + tactical_pressure + center_control,
        },
        f.movegen_calls,
    ))
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub search_nodes: u64,
    pub leaf_evaluations: u64,
    pub generated_moves: u64,
    pub cutoffs: u64,
    pub blocked_branches: u64,
    pub domain_transitions: u64,
    #[serde(default)]
    pub prepared_transitions: u64,
    pub feature_movegen_calls: u64,
    pub domain_previews: u64,
    pub search_movegen_calls: u64,
    #[serde(default)]
    pub transposition_hits: u64,
    #[serde(default)]
    pub transposition_cutoffs: u64,
    #[serde(default)]
    pub quiescence_nodes: u64,
    #[serde(default)]
    pub quiescence_captures: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loss {
    pub token_id: u16,
    pub seat: u8,
    pub piece: Piece,
    pub value: i32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PvStep {
    pub action: Action,
    pub material_delta: i32,
    pub losses: Vec<Loss>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterCapture {
    pub searched_enemy_reply: bool,
    pub loss: i32,
    /// The most my moved piece can lose to the strongest enemy reply.
    ///
    /// `loss` only counts captures that happen inside the principal variation.
    /// When the opponent's best reply is something else, a bait capture looks
    /// harmless even though a recapture is waiting. This field answers the
    /// question the player actually asks: how much can the opponent take back?
    /// It is measured over every enemy reply, independently of the variation.
    #[serde(default)]
    pub best_loss: i32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub action: Action,
    pub score: i32,
    pub breakdown: Breakdown,
    pub immediate_gain: i32,
    pub counter_capture: CounterCapture,
    pub pv: Vec<PvStep>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    pub action: Option<Action>,
    pub field: String,
    pub message: String,
    pub line: Vec<Action>,
}
impl Blocked {
    fn from_error(error: RuleError, action: Option<Action>) -> Self {
        let field = match &error {
            RuleError::UnresolvedRule(f) | RuleError::Unsupported(f) => (*f).to_string(),
            RuleError::Invalid(_) => "invalid_visible_domain".into(),
        };
        Self {
            line: action.clone().into_iter().collect(),
            action,
            field,
            message: error.to_string(),
        }
    }
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    pub root_total: usize,
    pub root_evaluated: usize,
    pub root_blocked: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub analysis_version: u32,
    pub evaluation_version: String,
    pub search_version: String,
    pub parameters: Parameters,
    pub status: String,
    pub stop_reason: String,
    pub elapsed_ms: f64,
    pub completed_depth: u8,
    pub working_depth: u8,
    pub classified_depth: u8,
    pub last_scored_depth: u8,
    pub stats: Stats,
    pub baseline: Breakdown,
    pub candidates: Vec<Candidate>,
    pub root_scores: Vec<Candidate>,
    pub blocked: Vec<Blocked>,
    pub coverage: Coverage,
    pub first_complete_ms: Option<f64>,
}
#[derive(Clone)]
struct NodeResult {
    breakdown: Breakdown,
    pv: Vec<PvStep>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct MemoKey {
    hash: u64,
    seat: u8,
    clock: Option<(u16, u16)>,
}

impl MemoKey {
    fn new(info: &InfoState, seat: u8) -> Self {
        Self::with_clock(info, seat, None)
    }

    fn for_turn(info: &InfoState, seat: u8, turn: Turn, standard: bool) -> Self {
        if standard {
            Self::with_clock(info, seat, Some((turn.quiet, turn.ply)))
        } else {
            Self::new(info, seat)
        }
    }

    fn with_clock(info: &InfoState, seat: u8, clock: Option<(u16, u16)>) -> Self {
        let mut hash = DefaultHasher::new();
        seat.hash(&mut hash);
        info.hash(&mut hash);
        if let Some(clock) = clock {
            clock.hash(&mut hash);
        }
        Self {
            hash: hash.finish(),
            seat,
            clock,
        }
    }
}

struct MemoEntry {
    key: MemoKey,
    state: InfoState,
    depth: u8,
    bound: Bound,
    extension_cost: u64,
    result: NodeResult,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    Exact,
    Upper,
    Lower,
}

impl MemoEntry {
    fn usable(&self, depth: u8, alpha: i32, beta: i32, extension_left: u64) -> bool {
        self.depth == depth
            && self.extension_cost < extension_left
            && match self.bound {
                Bound::Exact => true,
                Bound::Upper => self.result.breakdown.total <= alpha,
                Bound::Lower => self.result.breakdown.total >= beta,
            }
    }
}

struct Transpositions(Vec<Option<MemoEntry>>);

impl Transpositions {
    fn new() -> Self {
        Self(std::iter::repeat_with(|| None).take(32_768).collect())
    }

    fn index(&self, key: MemoKey) -> usize {
        (key.hash as usize) & (self.0.len() - 1)
    }

    fn find(&self, key: MemoKey, info: &InfoState) -> Option<&MemoEntry> {
        // Most bucket collisions fail the full hash. Exact equality still
        // guards even against two different states with the same full hash.
        self.0[self.index(key)]
            .as_ref()
            .filter(|entry| entry.key == key && entry.state == *info)
    }

    fn store(
        &mut self,
        key: MemoKey,
        info: &InfoState,
        depth: u8,
        bound: Bound,
        extension_cost: u64,
        result: &NodeResult,
    ) {
        let index = self.index(key);
        if depth == 0 && self.0[index].as_ref().is_some_and(|entry| entry.depth > 0) {
            return;
        }
        self.0[index] = Some(MemoEntry {
            key,
            state: info.clone(),
            depth,
            bound,
            extension_cost,
            result: result.clone(),
        });
    }
}

enum Stop {
    Budget,
    Time,
    Cancelled,
    Blocked(Blocked),
}

#[derive(Clone, Copy)]
struct Turn {
    seat: Option<u8>,
    quiet: u16,
    ply: u16,
}

#[derive(Clone, Copy, Default)]
pub struct SearchControl {
    pub time_limit: Option<Duration>,
    pub initial_quiet_plies: u16,
}
type OrderedAction = (Action, Result<i32, RuleError>);
type OrderedMoves<'a> = (Vec<OrderedAction>, Option<Box<PreparedTransition<'a>>>);

fn live_token_ids(info: &InfoState) -> impl Iterator<Item = u16> + '_ {
    info.own
        .iter()
        .filter(|token| !token.captured)
        .map(|token| token.token_id)
        .chain(
            info.opponents
                .iter()
                .filter(|token| !token.captured)
                .map(|token| token.token_id),
        )
}

struct Search<'a, D, F> {
    domain: &'a D,
    report: Report,
    cancel: Arc<AtomicBool>,
    clock: Instant,
    notify: F,
    observed_blocked: Vec<Blocked>,
    style: SearchStyle,
    transpositions: Option<Transpositions>,
    control: SearchControl,
    draw_limit: Option<u16>,
    extend_captures: bool,
}
impl<'domain, D: AnalysisDomain, F: FnMut(&Report)> Search<'domain, D, F> {
    fn check(&self) -> Result<(), Stop> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(Stop::Cancelled)
        } else if self
            .control
            .time_limit
            .is_some_and(|limit| self.clock.elapsed() >= limit)
        {
            Err(Stop::Time)
        } else if self.report.stats.search_nodes >= self.report.parameters.node_budget {
            Err(Stop::Budget)
        } else {
            Ok(())
        }
    }
    fn publish(&mut self) {
        self.report.elapsed_ms = self.clock.elapsed().as_secs_f64() * 1000.;
        (self.notify)(&self.report);
    }
    fn observe_blocked(&mut self, blocked: &Blocked, root_total: usize) {
        if self
            .observed_blocked
            .iter()
            .any(|old| old.action == blocked.action)
        {
            return;
        }
        self.report.stats.blocked_branches += 1;
        self.observed_blocked.push(blocked.clone());
        // A later interruption must not resurrect a shallow move whose deeper
        // dependency has already been observed to require an unresolved rule.
        self.report.completed_depth = 0;
        self.report.candidates.clear();
        self.report.root_scores.clear();
        self.report.blocked = self.observed_blocked.clone();
        self.report.coverage = Coverage {
            root_total,
            root_evaluated: 0,
            root_blocked: self.observed_blocked.len(),
        };
        self.publish();
    }
    fn ordered<'position>(
        &mut self,
        info: &'position InfoState,
        seat: u8,
        at_root: bool,
    ) -> Result<OrderedMoves<'position>, Stop>
    where
        'domain: 'position,
    {
        self.check()?;
        self.report.stats.search_movegen_calls += 1;
        let domain = self.domain;
        let PreparedSearch {
            actions,
            preview,
            transition,
        } = domain
            .prepare_search(info, seat)
            .map_err(|e| Stop::Blocked(Blocked::from_error(e, None)))?;
        self.report.stats.generated_moves += actions.len() as u64;
        if actions.is_empty() {
            return Err(Stop::Blocked(Blocked::from_error(
                RuleError::UnresolvedRule("no_legal_moves_adjudication"),
                None,
            )));
        }
        let total = actions.len();
        let mut result = Vec::with_capacity(total);
        for action in actions {
            self.check()?;
            self.report.stats.domain_previews += 1;
            let gain = preview(&action);
            if let Err(error) = &gain {
                let blocked = Blocked::from_error(error.clone(), Some(action.clone()));
                if at_root {
                    self.observe_blocked(&blocked, total);
                } else {
                    // Do not let cancellation or a cutoff hide an already
                    // observed error while preparing the move-order list.
                    return Err(Stop::Blocked(blocked));
                }
            }
            result.push((action, gain));
        }
        result.sort_by(|(a, ga), (b, gb)| {
            gb.as_ref()
                .copied()
                .unwrap_or(i32::MIN)
                .cmp(&ga.as_ref().copied().unwrap_or(i32::MIN))
                .then_with(|| a.key().cmp(&b.key()))
        });
        Ok((result, transition))
    }
    fn step(
        &mut self,
        info: &InfoState,
        action: &Action,
        prepared: Option<&PreparedTransition<'_>>,
        turn: Turn,
    ) -> Result<(InfoState, PvStep, Turn), Stop> {
        self.check()?;
        self.report.stats.domain_transitions += 1;
        let mut next = if let Some(prepared) = prepared {
            self.report.stats.prepared_transitions += 1;
            prepared(action)
        } else {
            self.domain.advance(info, action)
        }
        .map_err(|e| Stop::Blocked(Blocked::from_error(e, Some(action.clone()))))?;
        let nominal = self.report.parameters.next(action.seat);
        let mut following = Turn {
            seat: Some(nominal),
            quiet: 0,
            ply: 0,
        };
        if self.draw_limit.is_some() {
            let contacted = info.own.iter().any(|p| !p.captured && p.node == action.to)
                || info
                    .opponents
                    .iter()
                    .any(|p| !p.captured && p.node == action.to);
            following.quiet = if contacted {
                0
            } else {
                turn.quiet.saturating_add(1)
            };
            following.ply = turn.ply + 1;
            following.seat = self
                .domain
                .adjudicate_turn(&mut next, nominal)
                .map_err(|e| Stop::Blocked(Blocked::from_error(e, Some(action.clone()))))?;
        }
        let team = self.report.parameters.seat_teams[self.report.parameters.root_seat as usize];
        let blocked = |e| Stop::Blocked(Blocked::from_error(e, Some(action.clone())));
        let teams = &self.report.parameters.seat_teams;
        let before = material(info, teams, team).map_err(blocked)?;
        let after = material(&next, teams, team).map_err(blocked)?;
        // A quiet move needs no piece-list allocation or sorting. Captures keep
        // the same canonical ordering in the published variation.
        let losses = if live_token_ids(info).eq(live_token_ids(&next)) {
            Vec::new()
        } else {
            let remaining: BTreeSet<_> = live_token_ids(&next).collect();
            open_pieces(info)
                .map_err(blocked)?
                .iter()
                .filter(|p| !remaining.contains(&p.token_id))
                .map(|p| Loss {
                    token_id: p.token_id,
                    seat: p.seat,
                    piece: p.piece,
                    value: piece_value(p.piece),
                })
                .collect()
        };
        let delta = after - before;
        Ok((
            next,
            PvStep {
                action: action.clone(),
                material_delta: delta,
                losses,
            },
            following,
        ))
    }

    fn terminal(&self, info: &InfoState, turn: Turn) -> Option<NodeResult> {
        let limit = self.draw_limit?;
        let teams = &self.report.parameters.seat_teams;
        let root_team = teams[usize::from(self.report.parameters.root_seat)];
        let alive = [root_team, 1 - root_team]
            .map(|team| (0..4).any(|seat| teams[seat] == team && info.defeated & (1 << seat) == 0));
        let win = 1_000_000 - i32::from(turn.ply);
        let total = match alive {
            [true, false] => win,
            [false, true] => -win,
            [false, false] => 0,
            [true, true] if turn.quiet >= limit => 0,
            [true, true] => return None,
        };
        Some(NodeResult {
            breakdown: Breakdown {
                total,
                ..Breakdown::default()
            },
            pv: Vec::new(),
        })
    }
    fn node(
        &mut self,
        info: &InfoState,
        turn: Turn,
        depth: u8,
        (mut alpha, mut beta): (i32, i32),
        preferred_line: &[Action],
    ) -> Result<NodeResult, Stop> {
        self.check()?;
        self.report.stats.search_nodes += 1;
        if let Some(result) = self.terminal(info, turn) {
            return Ok(result);
        }
        let seat = turn
            .seat
            .expect("a nonterminal position has an active seat");
        let publish_interval = if self.report.parameters.max_depth > 6 {
            1024
        } else {
            64
        };
        if self
            .report
            .stats
            .search_nodes
            .is_multiple_of(publish_interval)
            // Timed searches publish the full retained ranking on updates.
            // Bound progress traffic, while keeping completed layers immediate.
            && (self.control.time_limit.is_none()
                || self.clock.elapsed().as_secs_f64() * 1000. - self.report.elapsed_ms >= 50.)
        {
            self.publish();
        }
        let alpha_original = alpha;
        let beta_original = beta;
        let extension_start = self.report.stats.quiescence_nodes;
        let extension_left = self.report.parameters.node_budget - extension_start;
        // Caching leaves pays off once a seat can act twice in the same line.
        let memo_key = (self.transpositions.is_some()
            && extension_left > 0
            && (depth > 0 || self.report.working_depth > 4))
            .then(|| MemoKey::for_turn(info, seat, turn, self.draw_limit.is_some()));
        let mut memo_action = None;
        if let (Some(table), Some(key)) = (&self.transpositions, memo_key) {
            if let Some(entry) = table.find(key, info) {
                if entry.usable(depth, alpha, beta, extension_left) {
                    self.report.stats.transposition_hits += 1;
                    self.report.stats.transposition_cutoffs +=
                        u64::from(entry.bound != Bound::Exact);
                    return Ok(entry.result.clone());
                }
                if entry.depth > 0 {
                    memo_action = entry.result.pv.first().map(|step| step.action.key());
                }
            }
        }
        if depth == 0 {
            if !self.extend_captures {
                return self.static_leaf(info, seat);
            }
            // Resolve the capture chain below the horizon before scoring the leaf.
            let result = self.quiescence(info, turn, QUIESCENCE_MAX_PLIES)?;
            self.store_memo(memo_key, info, 0, Bound::Exact, extension_start, &result);
            return Ok(result);
        }
        let maximizes = self.report.parameters.seat_teams[seat as usize]
            == self.report.parameters.seat_teams[self.report.parameters.root_seat as usize];
        let mut best: Option<NodeResult> = None;
        let (mut ordered, prepared) = self.ordered(info, seat, false)?;
        // All previews run before promotion, so a known unresolved move cannot be hidden.
        let preferred_index = preferred_line
            .first()
            .and_then(|preferred| ordered.iter().position(|(action, _)| action == preferred))
            .or_else(|| {
                memo_action.and_then(|preferred| {
                    ordered
                        .iter()
                        .position(|(action, _)| action.key() == preferred)
                })
            });
        if let Some(index) = preferred_index {
            ordered[..=index].rotate_right(1);
        }
        for (action, gain) in ordered {
            if let Err(e) = gain {
                return Err(Stop::Blocked(Blocked::from_error(e, Some(action))));
            }
            let (next, step, following) = self.step(info, &action, prepared.as_deref(), turn)?;
            let preferred_reply = match preferred_line.split_first() {
                Some((preferred, rest)) if preferred == &action => rest,
                _ => &[],
            };
            let mut child =
                match self.node(&next, following, depth - 1, (alpha, beta), preferred_reply) {
                    Err(Stop::Blocked(mut b)) => {
                        b.line.insert(0, action);
                        return Err(Stop::Blocked(b));
                    }
                    other => other?,
                };
            child.pv.insert(0, step);
            if best.as_ref().is_none_or(|b| {
                if maximizes {
                    child.breakdown.total > b.breakdown.total
                } else {
                    child.breakdown.total < b.breakdown.total
                }
            }) {
                best = Some(child);
            }
            let score = best.as_ref().expect("nonempty actions").breakdown.total;
            if maximizes {
                alpha = alpha.max(score);
            } else {
                beta = beta.min(score);
            }
            if alpha >= beta {
                self.report.stats.cutoffs += 1;
                break;
            }
        }
        let result = best.expect("nonempty actions");
        if memo_key.is_some() {
            let bound = if result.breakdown.total <= alpha_original {
                Bound::Upper
            } else if result.breakdown.total >= beta_original {
                Bound::Lower
            } else {
                Bound::Exact
            };
            self.store_memo(memo_key, info, depth, bound, extension_start, &result);
        }
        Ok(result)
    }

    fn store_memo(
        &mut self,
        key: Option<MemoKey>,
        info: &InfoState,
        depth: u8,
        bound: Bound,
        extension_start: u64,
        result: &NodeResult,
    ) {
        let extension_end = self.report.stats.quiescence_nodes;
        // A subtree that reached the limit can mix static and extended
        // scores. Only store results obtained before that fallback can occur.
        if extension_end < self.report.parameters.node_budget {
            if let (Some(table), Some(key)) = (&mut self.transpositions, key) {
                table.store(
                    key,
                    info,
                    depth,
                    bound,
                    extension_end - extension_start,
                    result,
                );
            }
        }
    }
    /// Score a quiet leaf with the static evaluation.
    fn static_leaf(&mut self, info: &InfoState, seat: u8) -> Result<NodeResult, Stop> {
        self.report.stats.leaf_evaluations += 1;
        let (breakdown, calls) =
            evaluate_with_style(self.domain, info, &self.report.parameters, seat, self.style)
                .map_err(|e| Stop::Blocked(Blocked::from_error(e, None)))?;
        self.report.stats.feature_movegen_calls += calls;
        Ok(NodeResult {
            breakdown,
            pv: vec![],
        })
    }

    /// Resolve the capture chain below the search horizon.
    ///
    /// A static leaf reports a bait capture as a gain because the recapture
    /// sits outside the horizon. Here every capture the side to move can make
    /// is played out before the position is scored, so the value already
    /// contains the counter-capture. A leaf with no available capture keeps
    /// the static evaluation, so quiet positions cost nothing extra.
    fn quiescence<'position>(
        &mut self,
        info: &'position InfoState,
        turn: Turn,
        plies: u8,
    ) -> Result<NodeResult, Stop>
    where
        'domain: 'position,
    {
        if let Some(result) = self.terminal(info, turn) {
            return Ok(result);
        }
        let seat = turn
            .seat
            .expect("a nonterminal position has an active seat");
        if plies == 0 || live_token_ids(info).count() > QUIESCENCE_MAX_PIECES {
            // A position too large to be worth resolving costs exactly what
            // the static leaf costs, so it must not spend the budget either.
            return self.static_leaf(info, seat);
        }
        // The extension runs on its own budget. Running out of it falls back
        // to the static leaf instead of ending the search, because the
        // extension refines an evaluation and does not decide the game.
        if self.report.stats.quiescence_nodes >= self.report.parameters.node_budget {
            return self.static_leaf(info, seat);
        }
        // Every extension call spends budget, so the fixed node budget bounds
        // the extra work as well. Without this the capture chain could grow
        // far past the budget the player asked for.
        self.report.stats.quiescence_nodes += 1;
        let domain = self.domain;
        let prepared = domain
            .prepare_search(info, seat)
            .map_err(|e| Stop::Blocked(Blocked::from_error(e, None)))?;
        let mut captures: Vec<(Action, i32)> = Vec::new();
        for action in &prepared.actions {
            if domain
                .captured_piece(info, action)
                .map_err(|e| Stop::Blocked(Blocked::from_error(e, None)))?
                .is_some()
            {
                let gain = (prepared.preview)(action).unwrap_or(0);
                captures.push((action.clone(), gain));
            }
        }
        if captures.is_empty() {
            return self.static_leaf(info, seat);
        }
        // Order the captures exactly like the root list: gain first, then the
        // action key. Ties must resolve the same way in every traversal.
        captures.sort_by(|(a, ga), (b, gb)| gb.cmp(ga).then_with(|| a.key().cmp(&b.key())));
        self.report.stats.quiescence_captures += captures.len() as u64;
        let maximizes = self.report.parameters.seat_teams[seat as usize]
            == self.report.parameters.seat_teams[self.report.parameters.root_seat as usize];
        let mut best: Option<NodeResult> = None;
        for (action, _) in captures {
            self.check()?;
            let (next, step, following) =
                self.step(info, &action, prepared.transition.as_deref(), turn)?;
            let mut child = self.quiescence(&next, following, plies - 1)?;
            child.pv.insert(0, step);
            let better = best.as_ref().is_none_or(|b| {
                if maximizes {
                    child.breakdown.total > b.breakdown.total
                } else {
                    child.breakdown.total < b.breakdown.total
                }
            });
            if better {
                best = Some(child);
            }
        }
        Ok(best.expect("nonempty captures"))
    }
    /// The most the moved piece can lose to the strongest enemy reply.
    ///
    /// Measured over every enemy reply instead of the principal variation, so a
    /// bait capture is reported as risky even when the opponent prefers
    /// something else on the board.
    fn best_reply_loss(
        &self,
        next: &InfoState,
        reply_seat: Option<u8>,
        root_token: Option<u16>,
    ) -> i32 {
        let Some(reply_seat) = reply_seat else {
            return 0;
        };
        let Some(token) = root_token else { return 0 };
        let Ok(pieces) = open_pieces(next) else {
            return 0;
        };
        let Some(piece) = pieces.iter().find(|p| p.token_id == token) else {
            return 0;
        };
        let node = piece.node;
        let value = piece_value(piece.piece);
        let mut worst = 0;
        if let Ok(replies) = self.domain.actions(next, reply_seat) {
            for reply in replies {
                // Only a reply that lands on the moved piece can take it back.
                if reply.to != node {
                    continue;
                }
                let Ok(after) = self.domain.advance(next, &reply) else {
                    continue;
                };
                if !live_token_ids(&after).any(|id| id == token) {
                    worst = worst.max(value);
                }
            }
        }
        worst
    }
    fn iteration(
        &mut self,
        info: &InfoState,
        depth: u8,
    ) -> Result<(Vec<Candidate>, Vec<Blocked>, usize), Stop> {
        self.observed_blocked.clear();
        let previous_lines: BTreeMap<_, _> = if self.style == SearchStyle::Pressure && depth >= 3 {
            self.report
                .root_scores
                .iter()
                .map(|candidate| {
                    (
                        candidate.action.key(),
                        candidate
                            .pv
                            .iter()
                            .skip(1)
                            .map(|step| step.action.clone())
                            .collect::<Vec<_>>(),
                    )
                })
                .collect()
        } else {
            BTreeMap::new()
        };
        let root = self.report.parameters.root_seat;
        let turn = Turn {
            seat: Some(root),
            quiet: self.control.initial_quiet_plies,
            ply: 0,
        };
        let root_team = self.report.parameters.seat_teams[root as usize];
        let (actions, prepared) = self.ordered(info, root, true)?;
        let root_pieces = open_pieces(info).expect("validated domain");
        let total = actions.len();
        let mut scores = Vec::new();
        let mut blocked = Vec::new();
        for (action, gain) in actions {
            self.check()?;
            let root_token = root_pieces
                .iter()
                .find(|p| p.node == action.from)
                .map(|p| p.token_id);
            let mut best_loss_of_root = 0i32;
            let result = match gain {
                Err(e) => Err(Stop::Blocked(Blocked::from_error(e, Some(action.clone())))),
                Ok(_) => {
                    let (next, step, following) =
                        match self.step(info, &action, prepared.as_deref(), turn) {
                            Ok(v) => v,
                            Err(Stop::Blocked(b)) => {
                                self.observe_blocked(&b, total);
                                blocked.push(b);
                                continue;
                            }
                            Err(s) => return Err(s),
                        };
                    best_loss_of_root = self.best_reply_loss(&next, following.seat, root_token);
                    match self.node(
                        &next,
                        following,
                        depth - 1,
                        (i32::MIN / 2, i32::MAX / 2),
                        previous_lines.get(&action.key()).map_or(&[], Vec::as_slice),
                    ) {
                        Ok(mut child) => {
                            child.pv.insert(0, step);
                            Ok(child)
                        }
                        other => other,
                    }
                }
            };
            match result {
                Ok(child) => {
                    let root_token = root_pieces
                        .iter()
                        .find(|p| p.node == action.from)
                        .map(|p| p.token_id);
                    let enemy_reply = child.pv.iter().skip(1).any(|s| {
                        self.report.parameters.seat_teams[s.action.seat as usize] != root_team
                    });
                    let loss = child
                        .pv
                        .iter()
                        .skip(1)
                        .filter(|s| {
                            self.report.parameters.seat_teams[s.action.seat as usize] != root_team
                        })
                        .flat_map(|s| &s.losses)
                        .filter(|p| Some(p.token_id) == root_token)
                        .map(|p| p.value)
                        .sum();
                    scores.push(Candidate {
                        action,
                        score: child.breakdown.total,
                        breakdown: child.breakdown,
                        immediate_gain: child.pv[0].material_delta,
                        counter_capture: CounterCapture {
                            searched_enemy_reply: enemy_reply,
                            loss,
                            best_loss: best_loss_of_root,
                        },
                        pv: child.pv,
                    });
                }
                Err(Stop::Blocked(mut b)) => {
                    if b.line.first() != Some(&action) {
                        b.line.insert(0, action.clone());
                    }
                    b.action = Some(action);
                    self.observe_blocked(&b, total);
                    blocked.push(b);
                }
                Err(s) => return Err(s),
            }
        }
        scores.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.action.key().cmp(&b.action.key()))
        });
        Ok((scores, blocked, total))
    }
}
/// Node budget, not wall time, determines normal completion and reproducibility.
pub fn analyze<D: AnalysisDomain, F: FnMut(&Report)>(
    domain: &D,
    info: &InfoState,
    parameters: Parameters,
    cancel: Arc<AtomicBool>,
    notify: F,
) -> Result<Report, RuleError> {
    analyze_with_style(
        domain,
        info,
        parameters,
        SearchStyle::Classic,
        cancel,
        notify,
    )
}

pub fn analyze_with_style<D: AnalysisDomain, F: FnMut(&Report)>(
    domain: &D,
    info: &InfoState,
    parameters: Parameters,
    style: SearchStyle,
    cancel: Arc<AtomicBool>,
    notify: F,
) -> Result<Report, RuleError> {
    analyze_with_control(
        domain,
        info,
        parameters,
        style,
        SearchControl::default(),
        cancel,
        notify,
    )
}

pub fn analyze_with_control<D: AnalysisDomain, F: FnMut(&Report)>(
    domain: &D,
    info: &InfoState,
    parameters: Parameters,
    style: SearchStyle,
    control: SearchControl,
    cancel: Arc<AtomicBool>,
    notify: F,
) -> Result<Report, RuleError> {
    parameters.validate_for_style(style)?;
    domain.validate(info)?;
    open_pieces(info)?;
    if info.viewer != parameters.root_seat {
        return Err(RuleError::Invalid("InfoState视角须等于分析行动方".into()));
    }
    let clock = Instant::now();
    let transpositions =
        (style == SearchStyle::Pressure && parameters.max_depth >= 4).then(Transpositions::new);
    let mut s = Search {
        domain,
        report: Report {
            analysis_version: ANALYSIS_VERSION,
            evaluation_version: match style {
                SearchStyle::Classic => EVALUATION_VERSION,
                SearchStyle::Pressure => PRESSURE_EVALUATION_VERSION,
            }
            .into(),
            search_version: SEARCH_VERSION.into(),
            parameters,
            status: "running".into(),
            stop_reason: String::new(),
            elapsed_ms: 0.,
            completed_depth: 0,
            working_depth: 0,
            classified_depth: 0,
            last_scored_depth: 0,
            stats: Stats::default(),
            baseline: Breakdown::default(),
            candidates: vec![],
            root_scores: vec![],
            blocked: vec![],
            coverage: Coverage::default(),
            first_complete_ms: None,
        },
        cancel,
        clock,
        notify,
        observed_blocked: vec![],
        style,
        transpositions,
        control,
        draw_limit: domain.standard_draw_limit(),
        extend_captures: true,
    };
    let turn = Turn {
        seat: Some(s.report.parameters.root_seat),
        quiet: control.initial_quiet_plies,
        ply: 0,
    };
    if !s.cancel.load(Ordering::Relaxed) {
        if let Some(terminal) = s.terminal(info, turn) {
            s.report.baseline = terminal.breakdown;
            s.report.status = "completed".into();
            let score = s.report.baseline.total;
            s.report.stop_reason = if score > 0 {
                "标准规则已判定分析方胜"
            } else if score < 0 {
                "标准规则已判定分析方负"
            } else {
                "标准规则已判定和棋"
            }
            .into();
            s.publish();
            return Ok(s.report);
        }
    }
    if !s.cancel.load(Ordering::Relaxed) {
        let (baseline, calls) = evaluate_with_style(
            domain,
            info,
            &s.report.parameters,
            s.report.parameters.root_seat,
            style,
        )?;
        s.report.baseline = baseline;
        s.report.stats.feature_movegen_calls += calls;
    }
    s.publish();
    // A single dense capture tree can consume the deadline before even the
    // first extended iteration finishes. Score every legal root once before
    // attempting that refinement, so a completed shallow result stays usable.
    let first_static =
        (s.draw_limit.is_some() && control.time_limit.is_some()).then_some((1, false));
    let iterations = first_static
        .into_iter()
        .chain((1..=s.report.parameters.max_depth).map(|depth| (depth, true)));
    for (depth, extend_captures) in iterations {
        s.extend_captures = extend_captures;
        s.report.working_depth = depth;
        match s.iteration(info, depth) {
            Ok((scores, blocked, total)) => {
                s.report.classified_depth = depth;
                s.report.completed_depth = if scores.is_empty() { 0 } else { depth };
                s.report.coverage = Coverage {
                    root_total: total,
                    root_evaluated: scores.len(),
                    root_blocked: blocked.len(),
                };
                s.report.candidates = scores.iter().take(3).cloned().collect();
                s.report.root_scores = scores;
                s.report.blocked = blocked;
                if s.report.completed_depth > 0 {
                    s.report.last_scored_depth = depth;
                }
                if s.report.completed_depth > 0 && s.report.first_complete_ms.is_none() {
                    s.report.first_complete_ms = Some(s.clock.elapsed().as_secs_f64() * 1000.);
                }
                s.publish();
                if s.report.candidates.is_empty() {
                    s.report.status = "blocked".into();
                    s.report.stop_reason = format!("尝试深度{depth}时全部根候选遇未决规则；当前无完整评分，不恢复较浅建议（此前评分深度{}）", s.report.last_scored_depth);
                    break;
                }
            }
            Err(Stop::Budget) => {
                s.report.status = "budget_exhausted".into();
                s.report.stop_reason = "固定节点预算已用尽；保留最后完整深度".into();
                if !s.observed_blocked.is_empty() {
                    s.report.stop_reason =
                        "固定预算耗尽；本轮已遇未决规则，已撤回较浅建议，保留阻塞证据".into();
                }
                break;
            }
            Err(Stop::Time) => {
                s.report.status = "time_exhausted".into();
                s.report.stop_reason = if s.observed_blocked.is_empty() {
                    "固定时间预算已到，保留最后完整深度"
                } else {
                    "固定时间预算已到，本轮已遇未决规则，保留阻塞证据"
                }
                .into();
                break;
            }
            Err(Stop::Cancelled) => {
                s.report.status = "cancelled".into();
                s.report.stop_reason = "用户停止或局面已变化；未完成深度不发布".into();
                if !s.observed_blocked.is_empty() {
                    s.report.stop_reason =
                        "分析已停止；本轮已遇未决规则，已撤回较浅建议，保留阻塞证据".into();
                }
                break;
            }
            Err(Stop::Blocked(b)) => {
                s.report.stats.blocked_branches += 1;
                s.report.blocked = vec![b];
                s.report.candidates.clear();
                s.report.root_scores.clear();
                s.report.completed_depth = 0;
                s.report.status = "blocked".into();
                s.report.stop_reason = "合法走法或裁定边界未决".into();
                break;
            }
        }
    }
    if s.report.status == "running" {
        s.report.status = if s.report.candidates.is_empty() {
            "blocked"
        } else {
            "completed"
        }
        .into();
        s.report.stop_reason = if s.report.blocked.is_empty() {
            "已完成请求深度"
        } else {
            "存在未决分支；仅列可核算子集，非全局前三"
        }
        .into();
    }
    s.publish();
    Ok(s.report)
}

#[cfg(test)]
mod transposition_tests {
    use super::*;

    #[test]
    fn a_bucket_match_requires_full_hash_seat_and_state() {
        let mut table = Transpositions::new();
        let info = InfoState::new(0).unwrap();
        let key = MemoKey::new(&info, 0);
        let result = NodeResult {
            breakdown: Breakdown::default(),
            pv: Vec::new(),
        };
        table.store(key, &info, 2, Bound::Exact, 0, &result);
        assert!(table.find(key, &info).is_some());

        let alias = MemoKey {
            hash: key.hash ^ (1 << 32),
            ..key
        };
        assert_eq!(table.index(alias), table.index(key));
        assert!(table.find(alias, &info).is_none());
        assert!(table.find(MemoKey { seat: 1, ..key }, &info).is_none());
        let other = InfoState {
            defeated: 1,
            ..info
        };
        assert!(table.find(key, &other).is_none());
    }

    #[test]
    fn cached_scores_need_the_same_depth_and_sufficient_extension_budget() {
        let mut table = Transpositions::new();
        let info = InfoState::new(0).unwrap();
        let key = MemoKey::new(&info, 0);
        let result = NodeResult {
            breakdown: Breakdown::default(),
            pv: Vec::new(),
        };
        table.store(key, &info, 2, Bound::Exact, 2, &result);
        let entry = table.find(key, &info).unwrap();
        assert!(entry.usable(2, -1, 1, 3));
        assert!(!entry.usable(2, -1, 1, 2));
        assert!(!entry.usable(1, -1, 1, 3));
    }
}
