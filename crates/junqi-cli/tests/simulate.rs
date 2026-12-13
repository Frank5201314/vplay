use std::process::Command;
fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_junqi"))
}
#[test]
fn simulation_requires_both_explicit_flags_and_prints_assumptions() {
    for args in [
        vec!["simulate", "--games", "1", "--seed", "7"],
        vec![
            "simulate",
            "--games",
            "1",
            "--seed",
            "7",
            "--allow-synthetic",
        ],
        vec![
            "simulate",
            "--games",
            "1",
            "--seed",
            "7",
            "--assume-provisional",
        ],
    ] {
        let result = cli().args(args).output().unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
    }
    let result = cli()
        .args([
            "simulate",
            "--games",
            "4",
            "--seed",
            "7",
            "--allow-synthetic",
            "--assume-provisional",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(json["games"], 4);
    assert_eq!(json["invariant_violations"], 0);
    assert!(String::from_utf8_lossy(&result.stderr).contains("commander_death_reveals_flag"));
}

#[test]
fn reported_real_board_does_not_require_synthetic_permission() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/board.json");
    let result = cli()
        .args([
            "simulate",
            "--games",
            "2",
            "--seed",
            "7",
            "--assume-provisional",
            "--board",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(value["synthetic"], false);
    assert_eq!(value["invariant_violations"], 0);
    assert!(String::from_utf8_lossy(&result.stderr).contains("allow_multiple_arcs"));
    assert!(String::from_utf8_lossy(&result.stderr).contains("arc_continues_straight"));
}
