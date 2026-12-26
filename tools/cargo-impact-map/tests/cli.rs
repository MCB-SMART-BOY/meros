use serde_json::{Value, json};
use std::{
    io::{self, Write},
    process::{Command, Output, Stdio},
};

fn invoke(args: &[&str], data: &str) -> (io::Result<()>, Output) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_cargo-impact-map"))
        .args(args)
        .env("PATH", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let written = child.stdin.take().unwrap().write_all(data.as_bytes());
    (written, child.wait_with_output().unwrap())
}

fn execute(args: &[&str], data: &str, success: bool) -> String {
    let (written, result) = invoke(args, data);
    written.unwrap();
    assert_eq!(
        result.status.code(),
        Some(i32::from(!success)),
        "{result:?}"
    );
    assert_eq!(result.stdout.is_empty(), !success, "{result:?}");
    assert_eq!(result.stderr.is_empty(), success, "{result:?}");
    String::from_utf8(result.stdout).unwrap()
}

fn run(args: &[&str], data: &Value) -> Value {
    serde_json::from_str(&execute(args, &data.to_string(), true)).unwrap()
}

fn fixture() -> Value {
    // Two source IDs share their label. The other component is isolated.
    json!({"version":1,
    "packages":[
        {"id":"path+file:///private/source","name":"tool","version":"1"},
        {"id":"a","name":"lib","version":"2"},
        {"id":"b","name":"lib","version":"2"}
    ],
    "resolve":{"nodes":[
        {"id":"path+file:///private/source","dependencies":["a"],
         "deps":[{"name":"renamed","pkg":"a","dep_kinds":[
            {"kind":null,"target":null},{"kind":"build","target":"cfg(unix)"}
         ]}]},
        {"id":"a","dependencies":["path+file:///private/source"],
          "deps":[{"name":"tool","pkg":"path+file:///private/source","dep_kinds":[{"kind":"dev","target":null}]}]},
        {"id":"b","dependencies":[],"deps":[]}
    ]}})
}

#[test]
fn retain_intersecting_scopes_parallel_pairs_aliases_and_cycles() {
    let original = fixture();
    let all = run(&["export"], &original);
    assert_eq!(all, run(&["impact-map", "export"], &original));
    assert!(!all.to_string().contains("/private"));
    let mut shuffled = original.clone();
    shuffled["packages"].as_array_mut().unwrap().reverse();
    shuffled["resolve"]["nodes"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(all, run(&["export"], &shuffled));
    for dir in ["deps", "impact"] {
        let subset = run(&[dir, "tool@1"], &all);
        let content = subset.to_string();
        let edges = execute(&["edges"], &content, true);
        for word in ["normal", "build", "dev", "renamed", "cfg(unix)"] {
            assert!(edges.contains(word), "{edges}");
        }
        assert_eq!(edges.lines().count(), 3);
        assert_eq!(execute(&["list"], &content, true).lines().count(), 2);
        // A projection is incomplete even if every included reference resolves.
        execute(&[dir, "tool"], &content, false);
        let mut replay = subset.clone();
        replay["contract"] = all["contract"].clone();
        execute(&[dir, "tool"], &replay.to_string(), false);
    }
    for key in ["lib", "lib@2", "unknown", "#qUnknown"] {
        execute(&["impact", key], &all.to_string(), false);
    }
    let isolated = run(&["impact", "#p1"], &all);
    assert_eq!(
        execute(&["list"], &isolated.to_string(), true)
            .lines()
            .count(),
        1
    );
}

#[test]
fn additional_platforms_and_duplicate_labels_do_not_collapse_instances() {
    let mut input = fixture();
    input["resolve"]["nodes"][0]["deps"][0]["dep_kinds"] = json!([
        {"kind":null,"target":"cfg(unix)"},{"kind":null,"target":"cfg(unix)"},
        {"kind":null,"target":"cfg(windows)"}
    ]);
    let graph = run(&["export"], &input);
    let part = run(&["impact", "#p0"], &graph);
    let table = execute(&["edges"], &part.to_string(), true);
    assert_eq!(table.matches("cfg(unix)").count(), 2);
    assert_eq!(table.matches("cfg(windows)").count(), 1);
    let ids = table
        .lines()
        .map(|r| r.split_once('\t').unwrap().0)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids.len(), 4);
}

#[test]
fn reject_missing_or_inconsistent_resolution() {
    for pointer in [
        "/resolve",
        "/resolve/nodes/0/deps/0/dep_kinds",
        "/resolve/nodes/0/deps/0/dep_kinds/0",
    ] {
        let mut data = fixture();
        *data.pointer_mut(pointer).unwrap() = Value::Null;
        execute(&["export"], &data.to_string(), false);
    }
    let mut data = fixture();
    data["resolve"]["nodes"][0]["dependencies"] = json!([]);
    execute(&["export"], &data.to_string(), false);
    let mut data = fixture();
    data["resolve"]["nodes"][0]["deps"][0]["dep_kinds"][0]
        .as_object_mut()
        .unwrap()
        .remove("kind");
    execute(&["export"], &data.to_string(), false);
    let mut data = fixture();
    data["resolve"]["nodes"].as_array_mut().unwrap().pop();
    execute(&["export"], &data.to_string(), false);
}

#[test]
fn reject_invalid_graph_even_outside_requested_slice() {
    let all = run(&["export"], &fixture());
    let mut broken = all.clone();
    let records = broken["records"].as_array_mut().unwrap();
    let edge = records.iter_mut().find(|r| r["kind"] == "normal").unwrap();
    edge["roles"]["to"] = json!("missing");
    execute(&["deps", "#p1"], &broken.to_string(), false);
    let input = all.to_string();
    let duplicate = input.replacen("\"to\":", "\"to\":\"missing\",\"to\":", 1);
    assert_ne!(duplicate, input);
    execute(&["list"], &duplicate, false);
    let mut duplicate = all.clone();
    duplicate["records"]
        .as_array_mut()
        .unwrap()
        .push(all["records"][0].clone());
    execute(&["list"], &duplicate.to_string(), false);
    execute(&["list"], "{}\n{}", false);
}

fn versioned() -> Value {
    let mut input = fixture();
    input["packages"][2]["version"] = json!("3");
    input
}

fn diff(before: &Value, after: &Value, query: Option<&str>) -> Value {
    let mut args = vec!["diff"];
    args.extend(query);
    let output = execute(&args, &format!("{before}\n{after}"), true);
    serde_json::from_str(&output).unwrap()
}

#[test]
fn renumbering_every_row_and_permuting_records_is_a_no_op() {
    let all = run(&["export"], &versioned());
    let mut other = all.clone();
    let rows = other["records"].as_array_mut().unwrap();
    rows.reverse();
    for row in rows {
        let rename = |v: &Value| json!(format!("r_{}", v.as_str().unwrap()));
        row["id"] = rename(&row["id"]);
        if let Some(roles) = row.get_mut("roles") {
            for value in roles.as_object_mut().unwrap().values_mut() {
                *value = rename(value);
            }
        }
    }
    let report = diff(&all, &other, None);
    assert_eq!(report, diff(&all, &all, None));
    assert_eq!(report["packages"]["unchanged"], 3);
    assert_eq!(report["edges"]["unchanged"], 3);
    assert_eq!(report["impact"], json!({"old":[],"new":[],"retained":[]}));
    assert_eq!(
        diff(&all, &other, Some("lib@2"))["impact"]["new"],
        json!(["lib@2", "tool@1"])
    );
}

#[test]
fn exact_versions_take_precedence_and_changed_attributes_keep_multiplicity() {
    let mut first = versioned();
    let usage = &mut first["resolve"]["nodes"][0]["deps"][0]["dep_kinds"];
    usage
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":null,"target":null}));
    let mut second = first.clone();
    second["packages"][1]["version"] = json!("4");
    second["packages"][0]["version"] = json!("2");
    second["resolve"]["nodes"][0]["deps"][0]["dep_kinds"][0] =
        json!({"kind":"dev","target":"cfg(windows)"});
    second["resolve"]["nodes"][1]["deps"][0]["name"] = json!("renamed_tool");
    let old = run(&["export"], &first);
    let new = run(&["export"], &second);
    let report = diff(&old, &new, Some("lib@2"));
    assert_eq!(report, diff(&old, &new, Some("lib@4")));
    assert_eq!(report["focus"], json!({"old":"lib@2","new":"lib@4"}));
    assert_eq!(report["packages"]["unchanged"], 1);
    assert_eq!(report["edges"]["unchanged"], 2);
    assert_eq!(report["edges"]["changed"].as_array().unwrap().len(), 2);
    assert_eq!(
        report["edges"]["changed"][0]["new"]["alias"],
        "renamed_tool"
    );
    assert_eq!(report["edges"]["changed"][1]["old"]["kind"], "normal");
    assert_eq!(report["edges"]["changed"][1]["new"]["kind"], "dev");
    assert_eq!(
        report["edges"]["changed"][1]["new"]["target"],
        "cfg(windows)"
    );
    assert_eq!(
        report["impact"]["retained"],
        json!([
            {"old":"lib@2","new":"lib@4"},{"old":"tool@1","new":"tool@2"}
        ])
    );
    // Removing one occurrence leaves both endpoint labels and one duplicate.
    first["resolve"]["nodes"][0]["deps"][0]["dep_kinds"]
        .as_array_mut()
        .unwrap()
        .pop();
    let smaller = run(&["export"], &first);
    let changes = diff(&old, &smaller, None);
    assert_eq!(changes["edges"]["removed"].as_array().unwrap().len(), 1);
    assert_eq!(changes["edges"]["unchanged"], 3);
    assert_eq!(
        changes["edges"]["removed"],
        diff(&smaller, &old, None)["edges"]["added"]
    );
}

#[test]
fn residual_pairs_have_no_arbitrary_order_based_successor() {
    let first = versioned();
    let old = run(&["export"], &first);
    let mut second = first.clone();
    second["resolve"]["nodes"][0]["deps"][0]["name"] = json!("renamed_twice");
    let new = run(&["export"], &second);
    let edges = &diff(&old, &new, None)["edges"];
    assert_eq!(edges["changed"], json!([]));
    assert_eq!(edges["added"].as_array().unwrap().len(), 2);
    assert_eq!(edges["removed"].as_array().unwrap().len(), 2);
    second["packages"][1]["version"] = json!("4");
    second["packages"][2]["version"] = json!("5");
    let new = run(&["export"], &second);
    let report = diff(&old, &new, Some("lib@2"));
    assert_eq!(report["packages"]["ambiguous"], json!(["lib"]));
    assert_eq!(report["packages"]["versions"], json!([]));
    assert_eq!(report["packages"]["removed"], json!(["lib@2", "lib@3"]));
    assert_eq!(report["packages"]["added"], json!(["lib@4", "lib@5"]));
    assert_eq!(report["focus"], json!({"old":"lib@2","new":null}));
    assert_eq!(report["impact"]["new"], json!([]));
    assert_eq!(diff(&old, &new, Some("lib@5"))["impact"]["old"], json!([]));
    execute(&["diff", "lib"], &format!("{old}{new}"), false);
}

#[test]
fn both_snapshots_must_be_complete_and_unambiguous_before_focusing() {
    let valid = run(&["export"], &versioned());
    let partial = run(&["impact", "tool"], &valid);
    let collision = run(&["export"], &fixture());
    let mut dangling = valid.clone();
    let records = dangling["records"].as_array_mut().unwrap();
    let edge = records.iter_mut().find(|r| r["kind"] == "normal").unwrap();
    edge["roles"]["to"] = json!("unknown");
    let repeated = valid
        .to_string()
        .replacen("\"from\":", "\"from\":\"id\",\"from\":", 1);
    for bad in [
        collision.to_string(),
        partial.to_string(),
        repeated,
        dangling.to_string(),
        String::new(),
        format!("{valid}{valid}"),
    ] {
        for input in [format!("{bad}{valid}"), format!("{valid}{bad}")] {
            execute(&["diff", "lib@3"], &input, false);
        }
    }
    for query in ["#p0", "missing", "lib"] {
        execute(&["diff", query], &format!("{valid}{valid}"), false);
    }
}

#[test]
fn version_identifies_the_selected_binary_and_cargo_subcommand() {
    let expected = concat!("cargo-impact-map ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(execute(&["--version"], "", true), expected);
    assert_eq!(execute(&["impact-map", "-V"], "", true), expected);
    execute(&["--version", "export"], "", false);
}

#[test]
fn reject_invalid_display_labels_and_wrong_role_types_before_writing() {
    for (key, bad) in [("name", "bad@name"), ("version", "1@2"), ("name", "#local")] {
        let mut data = versioned();
        data["packages"][0][key] = json!(bad);
        execute(&["export"], &data.to_string(), false);
    }
    let valid = run(&["export"], &versioned());
    let mut broken = valid.clone();
    let rows = broken["records"].as_array_mut().unwrap();
    let edge = rows.iter_mut().find(|r| r["kind"] == "normal").unwrap();
    edge["roles"]["to"] = edge["roles"]["alias"].clone();
    for op in ["impact", "deps"] {
        execute(&[op, "lib@3"], &broken.to_string(), false);
    }
    execute(&["diff", "lib@3"], &format!("{valid}{broken}"), false);
}

#[test]
fn invalid_diff_argument_can_be_rejected_before_reading_stdin() {
    let snapshot = run(&["export"], &versioned());
    // More than a pipe buffer of legal JSON whitespace before two valid snapshots.
    let input = format!("{}{snapshot}{snapshot}", " ".repeat(2 * 1024 * 1024));
    let (written, result) = invoke(&["diff", ""], &input);
    // Only this usage error can close the pipe before the input is consumed.
    if let Err(error) = written {
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert!(
        result
            .stderr
            .starts_with(b"cargo-impact-map: cargo-impact-map export |")
    );
}
