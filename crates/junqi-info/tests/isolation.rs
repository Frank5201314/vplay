use std::collections::BTreeSet;
#[test]
fn metadata_dependency_closures_exclude_omniscient_simulator() {
    let output = std::process::Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--locked", "--offline"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages = data["packages"].as_array().unwrap();
    let nodes = data["resolve"]["nodes"].as_array().unwrap();
    let sim = packages.iter().find(|p| p["name"] == "junqi-sim").unwrap()["id"]
        .as_str()
        .unwrap();
    for name in ["junqi-core", "junqi-info", "junqi-engine"] {
        let start = packages.iter().find(|p| p["name"] == name).unwrap()["id"]
            .as_str()
            .unwrap();
        let mut queue = vec![start];
        let mut seen = BTreeSet::new();
        while let Some(id) = queue.pop() {
            if !seen.insert(id) {
                continue;
            }
            assert_ne!(id, sim, "{name} must not depend on sim");
            let node = nodes.iter().find(|n| n["id"] == id).unwrap();
            for dep in node["dependencies"].as_array().unwrap() {
                queue.push(dep.as_str().unwrap());
            }
        }
    }
}
