//! Entry points for new practice games and branches from an existing replay.
use crate::{
    computer_game::{practice_rules, ComputerGame},
    dark::{DarkView, Projection, StudyPiece},
    invalid, number,
    opening_template::validate_layout,
    App,
};
use junqi_core::{random_layout_with_rules, LayoutStyle, RuleError, RulesConfig};
use junqi_sim::{PlacedPiece, PlaySession};
use rand::{rngs::OsRng, RngCore, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::Value;

pub(crate) struct ForkPosition {
    pub pieces: Vec<PlacedPiece>,
    pub source_cursor: usize,
    pub next_seat: Option<u8>,
    pub defeated: u8,
    pub rules: RulesConfig,
}

struct GameRequest {
    human_seat: u8,
    dark: bool,
    seed: u64,
}
impl GameRequest {
    fn read(value: &Value) -> Result<Self, RuleError> {
        let human_seat = u8::try_from(number(value, "human_seat")?)
            .ok()
            .filter(|&seat| seat < 4)
            .ok_or_else(|| invalid("请选择有效的本方座位"))?;
        let dark = match value["mode"].as_str() {
            Some("dark") => true,
            Some("open") => false,
            _ => return Err(invalid("请选择四暗或明牌练习")),
        };
        let seed = value
            .get("seed")
            .map(|_| number(value, "seed"))
            .transpose()?
            .unwrap_or_else(|| OsRng.next_u64());
        Ok(Self {
            human_seat,
            dark,
            seed,
        })
    }
}

impl App {
    pub(crate) fn quick_position(&self, seed: u64) -> Result<Vec<PlacedPiece>, RuleError> {
        let board = self
            .board_v3
            .as_ref()
            .ok_or_else(|| invalid("快速开局需要棋盘 v3"))?;
        let rules = practice_rules(self.default_rules());
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let mut pieces = Vec::with_capacity(100);
        for seat in 0..4 {
            let layout = random_layout_with_rules(&mut rng, &rules, &LayoutStyle::default())?;
            validate_layout(Some(board), &rules, seat, &layout)?;
            pieces.extend(
                board
                    .nodes
                    .iter()
                    .filter(|node| node.landing && node.seat == Some(seat))
                    .filter_map(|node| {
                        Some(PlacedPiece {
                            node: node.id,
                            seat,
                            piece: layout.cells[usize::from(node.layout_slot?)]?,
                        })
                    }),
            );
        }
        Ok(pieces)
    }

    pub(crate) fn quick_start(&mut self, value: &Value) -> Result<(), RuleError> {
        let request = GameRequest::read(value)?;
        let rules = practice_rules(self.default_rules());
        let pieces = self.quick_position(request.seed)?;
        let first_seat = request.human_seat;
        let mut session = self.session_new(rules, pieces)?;
        session.enable_practice(first_seat)?;
        self.branches = Default::default();
        self.start_practice(session, request, first_seat);
        Ok(())
    }

    pub(crate) fn fork_game(&mut self, value: &Value) -> Result<(), RuleError> {
        let request = GameRequest::read(value)?;
        if self
            .dark
            .perspective
            .is_some_and(|perspective| !request.dark || request.human_seat != perspective)
            && self.computer.is_some()
            && self.computer_state()["finished"] != true
        {
            return Err(invalid("进行中的四暗练习须沿用当前视角建立变例"));
        }
        let opening = match value["at"].as_str() {
            Some("opening") => true,
            Some("cursor") => false,
            _ => return Err(invalid("请选择按原布阵重开或从当前局面续下")),
        };
        let fork = if let Some(study) = &self.study {
            study.fork_position(self.study_board()?.0, opening)?
        } else {
            let session = self
                .session
                .as_ref()
                .ok_or_else(|| invalid("请先打开一局棋谱"))?;
            let source_cursor = if opening { 0 } else { session.cursor() };
            let (pieces, defeated) = if opening {
                (session.initial_pieces(), session.initial_defeated_mask())
            } else {
                let position = session.position();
                let defeated = position
                    .defeated()
                    .iter()
                    .enumerate()
                    .fold(0u8, |mask, (seat, &lost)| mask | (u8::from(lost) << seat));
                (position.pieces(), defeated)
            };
            ForkPosition {
                pieces: pieces.to_vec(),
                source_cursor,
                next_seat: session
                    .history()
                    .get(source_cursor)
                    .map(|action| action.seat)
                    .or_else(|| {
                        session
                            .practice_status_at(source_cursor)
                            .and_then(|status| status.active_seat)
                    })
                    .or_else(|| {
                        source_cursor
                            .checked_sub(1)
                            .map(|index| (session.history()[index].seat + 1) % 4)
                    }),
                defeated,
                rules: session.rules().clone(),
            }
        };
        let original_marks =
            if !opening && request.dark && self.dark.perspective == Some(request.human_seat) {
                let (projection, _, cursor) = self.dark_position(request.human_seat)?;
                projection
                    .tokens
                    .iter()
                    .filter(|token| !token.captured && token.seat != request.human_seat)
                    .filter_map(|token| {
                        self.dark
                            .mark_at(request.human_seat, token.id, cursor)
                            .map(|mark| (token.node, mark))
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
        if request.dark {
            self.study_board()?;
        }
        let rules = practice_rules(fork.rules);
        let first_seat = fork.next_seat.unwrap_or(request.human_seat);
        let mut session = self.session_new(rules, fork.pieces)?;
        session.set_initial_defeated(fork.defeated)?;
        session.enable_practice(first_seat)?;

        self.record_fork(fork.source_cursor, opening)?;
        let viewer = request.human_seat;
        let marks = if original_marks.is_empty() {
            Vec::new()
        } else {
            let initial: Vec<_> = session
                .initial_pieces()
                .iter()
                .map(|p| StudyPiece {
                    node: p.node,
                    seat: p.seat,
                    piece: Some(p.piece),
                })
                .collect();
            let projection = Projection::new(session.board(), &initial, Some(viewer));
            original_marks
                .into_iter()
                .filter_map(|(node, mark)| projection.token_at(node).map(|token| (token.id, mark)))
                .collect()
        };
        self.start_practice(session, request, first_seat);
        for (id, mark) in marks {
            self.dark.mark(viewer, id, 0, Some(mark));
        }
        Ok(())
    }

    fn start_practice(&mut self, session: PlaySession, request: GameRequest, first_seat: u8) {
        self.session = Some(session);
        self.study = None;
        self.dark = DarkView::default();
        self.dark.perspective = request.dark.then_some(request.human_seat);
        self.computer = Some(ComputerGame::new(
            request.human_seat,
            first_seat,
            request.seed,
        ));
    }
}
