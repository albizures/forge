//! The crate is the contract every Tool and forgeup depend on, so it depends on none of them.

#[test]
fn depends_on_no_workspace_crate() {
    let manifest = include_str!("../Cargo.toml");
    for line in manifest.lines() {
        let line = line.trim();
        assert!(
            !line.starts_with("forge-") && !line.contains("path ="),
            "workspace dependency in Cargo.toml: {line}"
        );
    }
}
