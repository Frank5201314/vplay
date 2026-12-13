use std::{
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_junqi"))
}

struct TempFile(PathBuf);
impl TempFile {
    fn new(data: &[u8]) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "junqi-布阵-{}-{}.tmp",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, data).unwrap();
        Self(path)
    }
}
impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn assert_failure(output: Output, code: i32, text: &str) {
    assert_eq!(output.status.code(), Some(code));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(text), "{stderr}");
}

#[test]
fn import_prints_only_normalized_json_and_matches_the_golden_layouts() {
    let file = TempFile::new(include_bytes!(
        "../../../tests/fixtures/sample_layout_only.jgs"
    ));
    let output = cli().arg("import-jgs").arg(&file.0).output().unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let expected: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/sample_layout_only.expected-layouts.json"
    ))
    .unwrap();
    for seat in 0..4 {
        assert_eq!(json["seats"][seat]["layout"], expected[seat]);
    }
    assert!(json["raw_unknown"].is_object());
}

#[test]
fn invalid_and_missing_jgs_fail_without_success_output() {
    let short = TempFile::new(b"QQGame JQS");
    assert_failure(
        cli().arg("import-jgs").arg(&short.0).output().unwrap(),
        1,
        "truncated",
    );
    let mut bytes = include_bytes!("../../../tests/fixtures/sample_layout_only.jgs").to_vec();
    bytes[60] = 0;
    let illegal = TempFile::new(&bytes);
    assert_failure(
        cli().arg("import-jgs").arg(&illegal.0).output().unwrap(),
        1,
        "invalid layout",
    );
    assert_failure(
        cli()
            .arg("import-jgs")
            .arg(root().join("tests/fixtures/absent.jgs"))
            .output()
            .unwrap(),
        1,
        "cannot read",
    );
}

#[test]
fn synthetic_board_validates_and_invalid_or_missing_boards_fail() {
    let output = cli()
        .arg("validate-board")
        .arg(root().join("tests/fixtures/synthetic_board_valid.json"))
        .arg("--allow-synthetic")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"valid":true,"nodes":129,"synthetic":true})
    );
    assert_failure(
        cli()
            .arg("validate-board")
            .arg(root().join("tests/fixtures/synthetic_board_too_small.json"))
            .arg("--allow-synthetic")
            .output()
            .unwrap(),
        1,
        "129",
    );
    assert_failure(
        cli()
            .arg("validate-board")
            .arg(root().join("tests/fixtures/missing/board.json"))
            .output()
            .unwrap(),
        1,
        "no default topology",
    );
    let invalid = TempFile::new(b"{");
    assert_failure(
        cli()
            .arg("validate-board")
            .arg(&invalid.0)
            .output()
            .unwrap(),
        1,
        "board JSON",
    );
}

#[test]
fn help_and_arity_have_stable_exit_codes() {
    let output = cli().arg("--help").output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("import-jgs"));
    for args in [
        vec![],
        vec!["unknown"],
        vec!["import-jgs"],
        vec!["validate-board"],
        vec!["import-jgs", "a", "extra"],
        vec!["--version", "extra"],
    ] {
        assert_failure(cli().args(args).output().unwrap(), 2, "Usage");
    }
}
