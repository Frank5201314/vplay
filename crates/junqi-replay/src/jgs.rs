use encoding_rs::GBK;
use junqi_core::{Layout, Piece};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    path::{Path, PathBuf},
};

const MAGIC: &[u8; 10] = b"QQGame JQS";
const MINIMUM_SIZE: usize = 430;

#[derive(Debug)]
pub enum JgsError {
    TooShort {
        actual: usize,
        minimum: usize,
    },
    BadMagic,
    InvalidSeat {
        block: usize,
        actual: u32,
    },
    InvalidPiece {
        seat: u8,
        index: usize,
        code: u8,
    },
    InvalidLayout {
        seat: u8,
        message: String,
    },
    UnsupportedReplay(String),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl fmt::Display for JgsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { actual, minimum } => write!(f, "truncated .jgs: need at least {minimum} bytes for the documented layout profile, got {actual}"),
            Self::BadMagic => f.write_str("invalid .jgs magic: expected QQGame JQS"),
            Self::InvalidSeat { block, actual } => write!(f, "seat block {block}: expected seat id {block}, got {actual}"),
            Self::InvalidPiece { seat, index, code } => write!(f, "seat {seat}, layout idx {index}: unknown piece code {code}"),
            Self::InvalidLayout { seat, message } => write!(f, "seat {seat}: invalid layout: {message}"),
            Self::UnsupportedReplay(message) => write!(f, "JGS 棋谱：{message}"),
            Self::Io { path, source } => write!(f, "cannot read .jgs {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for JgsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedSeat {
    /// File seat ID only; not a turn index or a team assignment.
    pub seat: u8,
    pub nickname: String,
    pub layout: Layout,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawSeatBlock {
    pub bytes_0_12: String,
    pub bytes_16_20: String,
    pub nickname_bytes_20_40: String,
    pub bytes_70_88: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawUnknown {
    pub bytes_10_20: String,
    /// Blocks remain in file order; key names are relative offsets, not meanings.
    pub seat_blocks: [RawSeatBlock; 4],
    /// Entire suffix, including the 58 observed bytes and any further data.
    pub bytes_372_end: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedJgs {
    pub seats: [ImportedSeat; 4],
    pub raw_unknown: RawUnknown,
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        // Formatting a byte into a String cannot fail.
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn decode_nickname(bytes: &[u8]) -> String {
    let length = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    let visible = &bytes[..length];
    match GBK.decode_without_bom_handling_and_without_replacement(visible) {
        Some(name) => name.into_owned(),
        None => format!("hex:{}", hex(visible)),
    }
}

/// Import only the observed layout profile in docs/jgs-format.md. All fixed
/// offsets are bounded by the minimum-size check; no unknown field is decoded.
/// The 430-byte minimum is specific to this profile, not a universal JGS claim.
pub fn parse_jgs(bytes: &[u8]) -> Result<ImportedJgs, JgsError> {
    if bytes.len() < MINIMUM_SIZE {
        return Err(JgsError::TooShort {
            actual: bytes.len(),
            minimum: MINIMUM_SIZE,
        });
    }
    if &bytes[..10] != MAGIC {
        return Err(JgsError::BadMagic);
    }
    let mut seats = std::array::from_fn(|seat| ImportedSeat {
        seat: seat as u8,
        nickname: String::new(),
        layout: Layout { cells: [None; 30] },
    });
    for (seat, imported) in seats.iter_mut().enumerate() {
        let base = 20 + 88 * seat;
        let actual = u32::from_le_bytes([
            bytes[base + 12],
            bytes[base + 13],
            bytes[base + 14],
            bytes[base + 15],
        ]);
        if actual != seat as u32 {
            return Err(JgsError::InvalidSeat {
                block: seat,
                actual,
            });
        }
        imported.nickname = decode_nickname(&bytes[base + 20..base + 40]);
        for (index, &code) in bytes[base + 40..base + 70].iter().enumerate() {
            imported.layout.cells[index] = match code {
                0 => None,
                2 => Some(Piece::Flag),
                3 => Some(Piece::Mine),
                4 => Some(Piece::Bomb),
                5 => Some(Piece::Commander),
                6 => Some(Piece::General),
                7 => Some(Piece::Division),
                8 => Some(Piece::Brigade),
                9 => Some(Piece::Regiment),
                10 => Some(Piece::Battalion),
                11 => Some(Piece::Company),
                12 => Some(Piece::Platoon),
                13 => Some(Piece::Engineer),
                _ => {
                    return Err(JgsError::InvalidPiece {
                        seat: seat as u8,
                        index,
                        code,
                    })
                }
            };
        }
        imported
            .layout
            .validate()
            .map_err(|error| JgsError::InvalidLayout {
                seat: seat as u8,
                message: error.to_string(),
            })?;
    }
    let raw_unknown = RawUnknown {
        bytes_10_20: hex(&bytes[10..20]),
        seat_blocks: std::array::from_fn(|seat| {
            let base = 20 + 88 * seat;
            RawSeatBlock {
                bytes_0_12: hex(&bytes[base..base + 12]),
                bytes_16_20: hex(&bytes[base + 16..base + 20]),
                nickname_bytes_20_40: hex(&bytes[base + 20..base + 40]),
                bytes_70_88: hex(&bytes[base + 70..base + 88]),
            }
        }),
        bytes_372_end: hex(&bytes[372..]),
    };
    Ok(ImportedJgs { seats, raw_unknown })
}

pub fn load_jgs(path: impl AsRef<Path>) -> Result<ImportedJgs, JgsError> {
    let path = path.as_ref();
    let bytes = std::fs::read(path).map_err(|source| JgsError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    parse_jgs(&bytes)
}
