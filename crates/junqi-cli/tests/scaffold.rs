#[test]
fn cli_starts_and_reports_its_version() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_junqi"))
        .arg("--version")
        .output()
        .expect("start CLI");
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        format!("junqi {}\n", env!("CARGO_PKG_VERSION"))
    );
}
