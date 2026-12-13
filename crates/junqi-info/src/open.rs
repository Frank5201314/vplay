//! Explicitly observed, fully visible manual snapshots for V-Play analysis.
//!
//! This is an additive producer/validator of `InfoState`, not another position
//! type. A manual snapshot has no claimed QQ opening slot. Its opaque IDs use a
//! disjoint namespace and `initial_slot = 255` means the opening is unknown.
//! IDs are allocated once in seat/node order; moving a token preserves its ID.
//! `moved = false` means not observed moving since this manual snapshot, not a
//! claim about the position's unrecorded earlier history.
use crate::{InfoState, KnownToken, OppToken};
use junqi_core::{Board, NodeKind, Piece, RuleError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MANUAL_TOKEN_BASE: u16 = 0x8000;
pub const MANUAL_INITIAL_SLOT: u8 = u8::MAX;
const MANUAL_SEAT_STRIDE: u16 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManualObservation {
    pub node: u16,
    pub seat: u8,
    pub piece: Piece,
    #[serde(default)]
    pub moved: bool,
    #[serde(default)]
    pub entered_hq: bool,
}

/// One currently visible live token. There is no unobserved identity field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenPiece {
    pub token_id: u16,
    pub node: u16,
    pub seat: u8,
    pub piece: Piece,
    pub moved: bool,
    pub entered_hq: bool,
}

pub fn is_manual_token(token_id: u16) -> bool {
    token_id & MANUAL_TOKEN_BASE != 0
}

/// Construct one all-visible manual observation without inventing an opening.
/// Current headquarters occupancy is observed directly from the supplied board.
pub fn manual_open_info(
    viewer: u8,
    board: &Board,
    observations: &[ManualObservation],
) -> Result<InfoState, RuleError> {
    let mut info = InfoState::new(viewer)?;
    let mut observations = observations.to_vec();
    observations.sort_by_key(|p| (p.seat, p.node));
    let mut next = [0u16; 4];
    for p in observations {
        if p.seat >= 4 {
            return Err(invalid("manual observation seat must be 0..3"));
        }
        let node = board
            .node(p.node)
            .ok_or_else(|| invalid("manual observation node is absent from the supplied board"))?;
        let entered_hq = node.kind == NodeKind::Headquarters;
        if p.entered_hq && !entered_hq {
            return Err(invalid(
                "entered_hq observation disagrees with the current node",
            ));
        }
        let ordinal = &mut next[p.seat as usize];
        if *ordinal >= 25 {
            return Err(invalid(
                "manual observation exceeds a seat's 25-piece inventory",
            ));
        }
        let token_id = MANUAL_TOKEN_BASE + u16::from(p.seat) * MANUAL_SEAT_STRIDE + *ordinal;
        *ordinal += 1;
        if p.seat == viewer {
            info.own.push(KnownToken {
                token_id,
                owner_seat: p.seat,
                initial_slot: MANUAL_INITIAL_SLOT,
                node: p.node,
                moved: p.moved,
                entered_hq,
                piece: p.piece,
                captured: false,
            });
        } else {
            info.opponents.push(OppToken {
                token_id,
                owner_seat: p.seat,
                initial_slot: MANUAL_INITIAL_SLOT,
                node: p.node,
                moved: p.moved,
                entered_hq,
                known: Some(p.piece),
                captured: false,
            });
        }
    }
    validate_open_info(board, &info)?;
    Ok(info)
}

/// Return only observed live pieces, in a stable node/seat/ID order.
/// Unknown captured identities need not be guessed to analyse the live board.
pub fn open_pieces(info: &InfoState) -> Result<Vec<OpenPiece>, RuleError> {
    let mut pieces = Vec::with_capacity(info.own.len() + info.opponents.len());
    visit_open_pieces(info, |piece| pieces.push(piece))?;
    pieces.sort_by_key(|p| (p.node, p.seat, p.token_id));
    Ok(pieces)
}

/// Visit each live visible token in storage order without allocating a sorted board.
pub fn visit_open_pieces(
    info: &InfoState,
    mut visit: impl FnMut(OpenPiece),
) -> Result<(), RuleError> {
    if info.viewer >= 4 {
        return Err(invalid("open analysis viewer must be 0..3"));
    }
    for t in &info.own {
        if t.owner_seat != info.viewer {
            return Err(invalid("own token owner differs from the viewer"));
        }
        if !t.captured {
            visit(OpenPiece {
                token_id: t.token_id,
                node: t.node,
                seat: t.owner_seat,
                piece: t.piece,
                moved: t.moved,
                entered_hq: t.entered_hq,
            });
        }
    }
    for t in &info.opponents {
        if t.owner_seat >= 4 || t.owner_seat == info.viewer {
            return Err(invalid("opponent token has an invalid owner"));
        }
        if !t.captured {
            visit(OpenPiece {
                token_id: t.token_id,
                node: t.node,
                seat: t.owner_seat,
                piece: t.known.ok_or_else(|| {
                    invalid("open analysis requires every live identity to be known")
                })?,
                moved: t.moved,
                entered_hq: t.entered_hq,
            });
        }
    }
    Ok(())
}

/// Validate visible identities and provenance without looking up hidden data.
/// Legacy v1 opening-derived IDs remain supported, with their existing meaning.
pub fn validate_open_info(board: &Board, info: &InfoState) -> Result<(), RuleError> {
    let pieces = open_pieces(info)?;
    if info.defeated & !0x0f != 0 {
        return Err(invalid("invalid defeated seat mask"));
    }
    let mut ids = BTreeSet::new();
    let mut counts = [[0usize; 12]; 4];
    let mut totals = [0usize; 4];
    for (id, seat, slot, node, piece) in info
        .own
        .iter()
        .map(|t| {
            (
                t.token_id,
                t.owner_seat,
                t.initial_slot,
                t.node,
                Some(t.piece),
            )
        })
        .chain(
            info.opponents
                .iter()
                .map(|t| (t.token_id, t.owner_seat, t.initial_slot, t.node, t.known)),
        )
    {
        if !ids.insert(id) {
            return Err(invalid("duplicate visible token ID"));
        }
        if board.node(node).is_none() {
            return Err(invalid(
                "visible token node is absent from the supplied board",
            ));
        }
        if is_manual_token(id) {
            let encoded = id - MANUAL_TOKEN_BASE;
            if slot != MANUAL_INITIAL_SLOT
                || encoded / MANUAL_SEAT_STRIDE != u16::from(seat)
                || encoded % MANUAL_SEAT_STRIDE >= 25
            {
                return Err(invalid("invalid manual token provenance"));
            }
        } else if slot >= 30 || id != u16::from(seat) * 30 + u16::from(slot) {
            return Err(invalid("invalid v1 opening token provenance"));
        }
        totals[seat as usize] += 1;
        if totals[seat as usize] > 25 {
            return Err(invalid(
                "visible persistent token count exceeds the standard inventory",
            ));
        }
        if let Some(piece) = piece {
            let count = &mut counts[seat as usize][piece as usize];
            *count += 1;
            if *count > usize::from(piece.standard_count()) {
                return Err(invalid(
                    "visible piece identity exceeds the standard inventory",
                ));
            }
        }
    }
    let mut occupied = BTreeSet::new();
    for p in pieces {
        if !occupied.insert(p.node) {
            return Err(invalid("duplicate live occupancy in visible information"));
        }
        let hq = board.node(p.node).expect("node checked above").kind == NodeKind::Headquarters;
        if hq != p.entered_hq {
            return Err(invalid(
                "live headquarters observation disagrees with its node",
            ));
        }
        if p.moved && matches!(p.piece, Piece::Flag | Piece::Mine) {
            return Err(invalid(
                "an immobile live token cannot have an observed move",
            ));
        }
    }
    Ok(())
}

fn invalid(message: &str) -> RuleError {
    RuleError::Invalid(message.into())
}
