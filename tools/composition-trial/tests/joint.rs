use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/proposals/examples/citation-review.json"
    ))
    .unwrap()
}

struct OutputDir(PathBuf);

impl OutputDir {
    fn read(&self, name: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(name)).unwrap()).unwrap()
    }
}

impl Drop for OutputDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(input: &Value, case: &str, args: &[&str]) -> (OutputDir, Output) {
    let path = std::env::temp_dir().join(format!("meros-joint-{}-{case}", std::process::id()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&path).unwrap();
    let dir = OutputDir(path);
    let mut child = Command::new(env!("CARGO_BIN_EXE_composition-trial"))
        .arg(&dir.0)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), input).unwrap();
    (dir, child.wait_with_output().unwrap())
}

// Sort only the records. Keep duplicates visible and compare all decoded fields.
fn ordered(mut document: Value) -> Value {
    document["records"]
        .as_array_mut()
        .unwrap()
        .sort_unstable_by_key(|record| record["id"].as_str().unwrap().to_owned());
    document
}

// Answer this one question directly from the delivered roles.
fn select_after_delivery(mut full: Value) -> Value {
    let records = full["records"].as_array_mut().unwrap();
    let mut keep = BTreeSet::new();
    for review in records.iter().filter(|record| record["kind"] == "review") {
        let roles = &review["roles"];
        let citation = records
            .iter()
            .find(|record| record["id"] == roles["subject"])
            .unwrap();
        for id in [
            &review["id"],
            &roles["subject"],
            &roles["reviewer"],
            &roles["report"],
            &citation["roles"]["source"],
            &citation["roles"]["target"],
        ] {
            keep.insert(id.as_str().unwrap().to_owned());
        }
    }
    records.retain(|record| keep.contains(record["id"].as_str().unwrap()));
    full
}

fn check_selection(mut input: Value, excluded: Option<&str>, counts: Value) {
    let (dir, output) = run(&input, excluded.unwrap_or("both"), &[]);
    assert!(output.status.success(), "{output:?}");
    let full = dir.read("full.json");
    assert_eq!(ordered(full.clone()), ordered(input.clone()));
    let after = ordered(select_after_delivery(full));
    let before = ordered(dir.read("selected.json"));
    assert_eq!(before, after);

    let audit = dir.read("audit.json");
    assert!(audit["revision"].is_u64());
    assert_eq!(audit["counts"], counts);
    let ids = audit["ids"].as_object().unwrap();
    let records = input["records"].as_array_mut().unwrap();
    assert_eq!(records.len(), 8);
    assert_eq!(ids.len(), records.len());
    let mut identities = BTreeSet::new();
    for record in records.iter() {
        let local = record["id"].as_str().unwrap();
        assert!(identities.insert(ids[local].as_u64().unwrap()));
    }

    if let Some(id) = excluded {
        records.retain(|record| record["id"] != id);
        assert_eq!(records.len(), 7);
    }
    assert_eq!(after, ordered(input));
}

#[test]
fn keeps_both_reviews_of_the_same_citation() {
    check_selection(fixture(), Some("r1"), json!({"r1": 0, "r2": 2}));
}

#[test]
fn selection_follows_the_subject_even_with_identical_endpoints() {
    let mut input = fixture();
    for record in input["records"].as_array_mut().unwrap() {
        if record["kind"] == "review" {
            record["roles"]["subject"] = json!("r1");
        }
    }
    check_selection(input, Some("r2"), json!({"r1": 2, "r2": 0}));
}

#[test]
fn keeps_both_citations_when_each_has_a_review() {
    let mut input = fixture();
    for record in input["records"].as_array_mut().unwrap() {
        if record["id"] == "v1" {
            record["roles"]["subject"] = json!("r1");
        }
    }
    check_selection(input, None, json!({"r1": 1, "r2": 1}));
}

#[test]
fn equal_selections_cannot_establish_whether_an_unreviewed_citation_exists() {
    let mut input = fixture();
    let (original, first) = run(&input, "with-r1", &[]);
    assert!(first.status.success(), "{first:?}");
    input["records"]
        .as_array_mut()
        .unwrap()
        .retain(|record| record["id"] != "r1");
    let (smaller, second) = run(&input, "without-r1", &[]);
    assert!(second.status.success(), "{second:?}");

    assert_eq!(
        ordered(original.read("selected.json")),
        ordered(smaller.read("selected.json"))
    );
    assert_eq!(
        original.read("audit.json")["counts"],
        json!({"r1": 0, "r2": 2})
    );
    assert_eq!(smaller.read("audit.json")["counts"], json!({"r2": 2}));
}

#[test]
fn rejects_a_second_reviewer_without_delivering_partial_files() {
    let (dir, output) = run(&fixture(), "team", &["team"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("duplicate role reviewer"));
    assert!(output.stdout.is_empty());
    assert!(dir.0.read_dir().unwrap().next().is_none());
}
