//! Export reviewed contracts through the application's current save path.
//! Usage: cargo run -p junqi-play --example export_analysis_examples -- --output DIR [--board-v3]
use junqi_core::{Board, RuleError};
use junqi_play::{App, VisualLayout, VplayBoard};
use serde_json::{json, Value};
use std::{
    error::Error,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

fn options(args: impl IntoIterator<Item = OsString>) -> Result<(PathBuf, bool), io::Error> {
    let mut args = args.into_iter();
    let usage = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: export_analysis_examples --output DIR [--board-v3] (explicit output required)",
        )
    };
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--output")) {
        return Err(usage());
    }
    let output = args
        .next()
        .filter(|arg| !arg.is_empty())
        .ok_or_else(usage)?;
    let board_v3 = match args.next().as_deref() {
        None => false,
        Some(flag) if flag == std::ffi::OsStr::new("--board-v3") => true,
        _ => return Err(usage()),
    };
    if args.next().is_some() || output.to_string_lossy().starts_with("--") {
        return Err(usage());
    }
    Ok((PathBuf::from(output), board_v3))
}

enum ExportBoard {
    Legacy(Board),
    V3(Box<VplayBoard>),
}

impl ExportBoard {
    fn app(&self, layout: &VisualLayout) -> Result<App, RuleError> {
        match self {
            Self::Legacy(board) => App::with_layout(board.clone(), layout.clone()),
            Self::V3(board) => App::with_board_v3(board.as_ref().clone(), layout.clone()),
        }
    }

    fn validates_save_version(&self, saved: &Value) -> bool {
        match self {
            Self::Legacy(_) => saved["schema_version"] == 2,
            Self::V3(board) => {
                saved["save_version"] == 3 && saved["board_version"] == board.board_version
            }
        }
    }
}

fn export(
    board: &ExportBoard,
    layout: &VisualLayout,
    fixture_path: &Path,
) -> Result<String, Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(fixture_path)?)?;
    let mut app = board.app(layout)?;
    let rules = app.state()["rules"].clone();
    app.command(json!({
        "op": "new",
        "revision": 0,
        "accepted": true,
        "rules": rules,
        "pieces": fixture["initial_pieces"],
    }))?;
    let saved = app.save()?;
    let saved_value: Value = serde_json::from_str(&saved)?;
    if !board.validates_save_version(&saved_value)
        || saved_value["play_profile"] != fixture["play_profile"]
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("incompatible save profile for {}", fixture_path.display()),
        )
        .into());
    }
    // Exercise the public load path too; no fixture-specific save construction.
    let mut reloaded = board.app(layout)?;
    reloaded.command(json!({"op": "load", "revision": 0, "json": saved}))?;
    if reloaded.save()? != saved {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "save roundtrip changed").into());
    }
    Ok(saved)
}

fn main() -> Result<(), Box<dyn Error>> {
    // Validate the opt-in path before loading data or performing any filesystem write.
    let (output, board_v3) = options(std::env::args_os().skip(1))?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let board = if board_v3 {
        ExportBoard::V3(Box::new(VplayBoard::load(
            root.join("data/vplay-board.json"),
        )?))
    } else {
        ExportBoard::Legacy(Board::load(root.join("data/board.json"))?)
    };
    let layout = VisualLayout::from_json(&std::fs::read_to_string(
        root.join("data/board-layout.json"),
    )?)?;
    let mut exports = Vec::new();
    for number in 1..=10 {
        let fixture = root.join(format!("tests/fixtures/open-analysis/f{number:02}.json"));
        exports.push((
            format!("F{number:02}.json"),
            export(&board, &layout, &fixture)?,
        ));
    }
    exports.push((
        "PERF100.json".into(),
        export(
            &board,
            &layout,
            &root.join("tests/fixtures/open-analysis-performance/perf_100_confirmed.json"),
        )?,
    ));
    if board_v3 {
        exports.push((
            "D10.json".into(),
            export(
                &board,
                &layout,
                &root.join("tests/fixtures/open-analysis-performance/depth_10_endgame.json"),
            )?,
        ));
    }
    // All fixtures must load and roundtrip before creating or writing the destination.
    std::fs::create_dir_all(&output)?;
    let count = exports.len();
    for (name, saved) in exports {
        std::fs::write(output.join(name), saved)?;
    }
    println!(
        "Exported {count} validated V-Play saves to {}",
        output.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::options;
    use std::{ffi::OsString, path::PathBuf};

    #[test]
    fn requires_explicit_output_and_rejects_extra_arguments() {
        for args in [
            vec![],
            vec!["--output"],
            vec!["somewhere"],
            vec!["--output", ""],
            vec!["--output", "--unknown"],
            vec!["--output", "somewhere", "extra"],
            vec!["--output", "somewhere", "--board-v3", "extra"],
        ] {
            assert!(options(args.into_iter().map(OsString::from)).is_err());
        }
        assert_eq!(
            options(["--output", "chosen path"].into_iter().map(OsString::from)).unwrap(),
            (PathBuf::from("chosen path"), false)
        );
        assert_eq!(
            options(
                ["--output", "chosen path", "--board-v3"]
                    .into_iter()
                    .map(OsString::from)
            )
            .unwrap(),
            (PathBuf::from("chosen path"), true)
        );
    }
}
