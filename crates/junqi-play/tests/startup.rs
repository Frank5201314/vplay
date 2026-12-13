#[test]
fn missing_display_configuration_fails_before_a_server_or_browser_is_started() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let missing = root.join("work/vplay011_missing_layout_for_test.json");
    assert!(!missing.exists());
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_junqi-play"))
        .arg("--board")
        .arg(root.join("data/vplay-board.json"))
        .arg("--layout")
        .arg(missing)
        .arg("--no-open")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("无法加载显示配置"));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("LOCAL_URL="));
}

#[test]
fn invalid_v3_board_fails_before_starting_the_server() {
    let mut board: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/vplay-board.json")).unwrap();
    board["nodes"][0]["roads"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!(65535));
    let path =
        std::env::temp_dir().join(format!("junqi-invalid-board-{}.json", std::process::id()));
    std::fs::write(&path, board.to_string()).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_junqi-play"))
        .arg("--board")
        .arg(&path)
        .arg("--no-open")
        .output();
    std::fs::remove_file(path).unwrap();
    let output = output.unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("65535"), "{error}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("LOCAL_URL="));
}
