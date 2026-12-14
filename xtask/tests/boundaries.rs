use std::fs;
use std::path::Path;

#[test]
fn meros_core_stays_dependency_free() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside repository root");
    assert!(
        root.join("LICENSE").is_file(),
        "repository LICENSE must exist"
    );
    let manifest_path = root.join("crates/meros-core/Cargo.toml");
    let manifest: toml::Value =
        toml::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
    for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(value) = manifest.get(key) {
            let table = value
                .as_table()
                .unwrap_or_else(|| panic!("{key} must be a table"));
            assert!(
                table.is_empty(),
                "meros-core {key} must stay empty, found: {table:?}"
            );
        }
    }
}
