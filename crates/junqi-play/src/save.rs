use crate::VplayBoard;
use junqi_core::{Board, RuleError, ValidationError};
use junqi_sim::PlaySession;
use std::sync::OnceLock;

pub(crate) const PLAY_PROFILE: &str = "vplay-0.1.1-129-v1";

pub(crate) fn save_v3(session: &PlaySession, board: &VplayBoard) -> Result<String, RuleError> {
    session.save_versioned(board, board.board_version)
}

pub(crate) fn load_v3(
    runtime: Board,
    board: &VplayBoard,
    json: &str,
) -> Result<PlaySession, RuleError> {
    // This is the exact canonical board embedded in the released legacy saves.
    static LEGACY_BOARD: OnceLock<Result<Board, ValidationError>> = OnceLock::new();
    let legacy = LEGACY_BOARD
        .get_or_init(|| Board::from_json(include_str!("../../../data/board.json")))
        .as_ref()
        .map_err(|e| RuleError::Invalid(format!("无法验证旧版棋盘：{e}")))?;
    PlaySession::load_versioned_with_policy(
        runtime,
        board.landing_nodes(),
        PLAY_PROFILE.into(),
        board,
        board.board_version,
        legacy,
        json,
    )
}
