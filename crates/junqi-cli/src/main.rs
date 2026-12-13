use std::{ffi::OsString, io::Write, process::ExitCode};

const USAGE: &str = "Usage:\n  junqi import-jgs <file>\n  junqi validate-board <path> [--allow-synthetic]\n  junqi simulate --games N --seed S --assume-provisional [--board <path>] [--allow-synthetic]\n  junqi --help\n  junqi --version";

fn write_output(text: &str) -> Result<(), String> {
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    writeln!(output, "{text}").map_err(|e| format!("cannot write output: {e}"))
}

fn run(args: &[OsString]) -> Result<(), (u8, String)> {
    let command = args.first().and_then(|arg| arg.to_str());
    if command == Some("simulate") {
        return simulate(&args[1..]);
    }
    if args.len() == 1 {
        match command {
            Some("--help") => return write_output(USAGE).map_err(|e| (1, e)),
            Some("--version") => {
                return write_output(concat!("junqi ", env!("CARGO_PKG_VERSION")))
                    .map_err(|e| (1, e))
            }
            _ => {}
        }
    }
    let allow_synthetic =
        command == Some("validate-board") && args.len() == 3 && args[2] == "--allow-synthetic";
    if args.len() != 2 && !allow_synthetic {
        return Err((2, USAGE.into()));
    }
    let json = match command {
        Some("import-jgs") => {
            let imported = junqi_replay::load_jgs(&args[1]).map_err(|e| (1, e.to_string()))?;
            serde_json::to_string_pretty(&imported).map_err(|e| (1, e.to_string()))?
        }
        Some("validate-board") => {
            let board = junqi_core::Board::load_with_options(&args[1], allow_synthetic)
                .map_err(|e| (1, e.to_string()))?;
            serde_json::json!({"valid":true,"nodes":board.nodes.len(),"synthetic":board.synthetic})
                .to_string()
        }
        _ => return Err((2, USAGE.into())),
    };
    write_output(&json).map_err(|e| (1, e))
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            eprintln!("junqi: {message}");
            ExitCode::from(code)
        }
    }
}

fn simulate(args: &[OsString]) -> Result<(), (u8, String)> {
    let mut games = None;
    let mut seed = None;
    let mut allow = false;
    let mut assume = false;
    let mut index = 0;
    let mut seen = std::collections::BTreeSet::new();
    let mut board_path = None;
    while index < args.len() {
        let flag = args[index]
            .to_str()
            .ok_or_else(|| (2, "invalid argument encoding".into()))?;
        if !seen.insert(flag) {
            return Err((2, format!("duplicate argument {flag}")));
        }
        match flag {
            "--allow-synthetic" => allow = true,
            "--assume-provisional" => assume = true,
            "--board" => {
                index += 1;
                board_path = Some(
                    args.get(index)
                        .ok_or_else(|| (2, "--board requires a path".into()))?
                        .clone(),
                );
            }
            "--games" | "--seed" => {
                index += 1;
                let value = args
                    .get(index)
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u64>().ok())
                    .ok_or_else(|| (2, format!("{flag} requires an unsigned integer")))?;
                if flag == "--games" {
                    games = Some(value)
                } else {
                    seed = Some(value)
                }
            }
            _ => return Err((2, format!("unknown simulation argument {flag}"))),
        }
        index += 1;
    }
    if !assume || (board_path.is_none() && !allow) {
        return Err((
            2,
            "simulate requires --assume-provisional and either --board <path> or --allow-synthetic"
                .into(),
        ));
    }
    let games = games
        .filter(|n| *n > 0)
        .ok_or_else(|| (2, "--games must be positive".into()))?;
    let seed = seed.ok_or_else(|| (2, "--seed is required".into()))?;
    let board = if let Some(path) = board_path {
        junqi_core::Board::load_with_options(path, allow).map_err(|e| (1, e.to_string()))?
    } else {
        junqi_core::Board::from_json(include_str!(
            "../../../tests/fixtures/synthetic_play_v2.json"
        ))
        .map_err(|e| (1, e.to_string()))?
    };
    let mut rules = junqi_core::RulesConfig::provisional_v1();
    if board.nodes.len() == 145 {
        rules.allow_multiple_arcs = false;
    }
    eprintln!(
        "provisional assumptions: {}",
        serde_json::to_string(&rules.assumptions()).map_err(|e| (1, e.to_string()))?
    );
    let summary = junqi_sim::run_simulation(board, rules, games, seed, allow)
        .map_err(|e| (1, e.to_string()))?;
    write_output(&serde_json::to_string_pretty(&summary).map_err(|e| (1, e.to_string()))?)
        .map_err(|e| (1, e))?;
    if summary.invariant_violations > 0 {
        return Err((1, "simulation invariant violations detected".into()));
    }
    Ok(())
}
