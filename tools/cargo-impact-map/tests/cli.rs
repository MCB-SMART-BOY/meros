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
    assert_eq!(
        result.status.code(),
        Some(i32::from(!success)),
        "{result:?}"
    );
    assert_eq!(result.stdout.is_empty(), !success, "{result:?}");
    assert_eq!(result.stderr.is_empty(), success, "{result:?}");
    written.unwrap();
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
    for query in ["missing", "lib"] {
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
    let input = format!("{}{snapshot}{snapshot}", " ".repeat(2 * 1024 * 1024));
    let (written, result) = invoke(&["impact-map", JSON, "diff", ""], &input);
    let err = diagnostic(&result);
    assert_eq!(err["code"], "impact.invalid_argument");
    assert_eq!(err["stage"], "arguments");
    assert_eq!(err["action"], "omit_or_name_focus");
    assert_eq!(err["argument"], "package");
    // A closed reader is secondary to the reason it exited.
    if let Err(error) = written {
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }
}

const JSON: &str = "--diagnostic-format=json";

fn diagnostic(result: &Output) -> Value {
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    let line = std::str::from_utf8(&result.stderr).unwrap();
    assert!(
        line.ends_with('\n') && line.lines().count() == 1,
        "{line:?}"
    );
    let error: Value = serde_json::from_str(line).unwrap();
    for key in ["code", "stage", "action"] {
        let value = error[key].as_str().unwrap();
        assert!(!value.is_empty());
        assert!(
            value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || matches!(b, b'.' | b'_'))
        );
    }
    error
}

fn reject(args: &[&str], input: &str) -> Value {
    let (written, output) = invoke(&[&[JSON][..], args].concat(), input);
    let error = diagnostic(&output);
    written.unwrap();
    error
}

#[test]
fn diff_distinguishes_role_failures_at_the_same_id_on_either_side() {
    let valid = run(&["export"], &versioned());
    let records = valid["records"].as_array().unwrap();
    let i = records.iter().position(|r| r["kind"] == "normal").unwrap();
    let alias = records[i]["roles"]["alias"].clone();
    for (target, reason, action) in [
        (None, "missing_role", "add_role"),
        (Some(json!("missing")), "missing_target", "resolve_target"),
        (Some(alias), "wrong_target_kind", "change_target"),
    ] {
        let mut broken = valid.clone();
        let roles = broken["records"][i]["roles"].as_object_mut().unwrap();
        if let Some(value) = target {
            roles.insert("to".to_owned(), value);
        } else {
            roles.remove("to");
        }
        for (side, pair) in [
            ("old", format!("{broken}{valid}")),
            ("new", format!("{valid}\n{broken}")),
        ] {
            let e = reject(&["diff", "lib@3"], &pair);
            assert_eq!(e["code"], format!("impact.{reason}"));
            assert_eq!(e["stage"], "validate");
            assert_eq!(e["action"], action);
            assert_eq!(e["side"], side);
            assert_eq!(e["record_index"], i);
            assert_eq!(e["record"], records[i]["id"]);
            assert_eq!(e["role"], "to");
            if reason != "missing_role" {
                assert_eq!(e["expected"], "package");
            }
        }
        let e = reject(&["deps", "#p1"], &broken.to_string());
        assert_eq!(e["code"], format!("impact.{reason}"));
        assert!(e.get("side").is_none());
    }
}

#[test]
fn locate_decode_contract_and_label_errors_without_guessing_from_serde() {
    let valid = run(&["export"], &versioned());
    let duplicate = valid
        .to_string()
        .replacen("\"to\":", "\"to\":\"p0\",\"to\":", 1);
    let projection = run(&["impact", "tool"], &valid);
    let collision = run(&["export"], &fixture());
    for (bad, reason) in [
        (duplicate, "invalid_shape"),
        ("!".to_owned(), "invalid_json"),
        (projection.to_string(), "snapshot_required"),
        (collision.to_string(), "duplicate_package_label"),
    ] {
        for (side, pair) in [
            ("old", format!("{bad}{valid}")),
            ("new", format!("{valid}\n{bad}")),
        ] {
            let e = reject(&["diff"], &pair);
            assert_eq!(e["side"], side);
            assert_eq!(e["code"], format!("impact.{reason}"));
        }
    }
    for (side, input) in [("old", String::new()), ("new", valid.to_string())] {
        let e = reject(&["diff"], &input);
        assert_eq!(e["side"], side);
        assert_eq!(e["code"], "impact.incomplete_json");
    }
    assert_eq!(
        reject(&["diff", "lib"], &format!("{valid}{valid}"))["action"],
        "specify_version"
    );
    assert_eq!(
        reject(&["impact", "lib"], &valid.to_string())["action"],
        "choose_local_id"
    );
}

#[test]
fn diagnostics_omit_input_paths_unknown_roles_and_decoder_messages() {
    let secret = "/private/secret\n\"\\\u{1b}";
    let valid = run(&["export"], &versioned());
    let mut broken = valid.clone();
    let edge = broken["records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["kind"] == "normal")
        .unwrap();
    let roles = edge["roles"].as_object_mut().unwrap();
    let target = roles.remove("to").unwrap();
    roles.insert(secret.repeat(100), target);
    for (args, data, code) in [
        (vec!["list"], broken.to_string(), "impact.unknown_role"),
        (
            vec!["deps", secret],
            valid.to_string(),
            "impact.package_not_found",
        ),
        (
            vec!["list"],
            json!({secret: secret}).to_string(),
            "impact.invalid_shape",
        ),
        (
            vec!["export"],
            json!({"version":secret}).to_string(),
            "impact.invalid_shape",
        ),
    ] {
        let e = reject(&args, &data);
        assert_eq!(e["code"], code);
        assert!(!e.to_string().contains("private"));
        assert!(e.get("role").is_none());
        let (_, result) = invoke(&args, &data);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        let text = String::from_utf8(result.stderr).unwrap();
        assert_eq!(text.lines().count(), 1);
        assert!(!text.contains("private") && !text.contains('\u{1b}'));
    }
}

#[test]
fn diagnostic_option_keeps_success_bytes_and_checks_metadata() {
    let input = versioned().to_string();
    let snapshot = execute(&["export"], &input, true);
    let pair = format!("{snapshot}{snapshot}");
    for (args, data) in [
        (vec!["export"], &input),
        (vec!["impact", "lib@2"], &snapshot),
        (vec!["list"], &snapshot),
        (vec!["diff"], &pair),
    ] {
        assert_eq!(
            execute(&[&[JSON][..], &args].concat(), data, true),
            execute(&args, data, true)
        );
    }
    let mut data = versioned();
    data["resolve"]["nodes"][0]["dependencies"] = json!([]);
    let e = reject(&["export"], &data.to_string());
    assert_eq!(e["code"], "impact.inconsistent_dependencies");
    assert_eq!(e["stage"], "metadata");
    assert!(!e.to_string().contains("private"));
}

#[test]
fn graph_validation_preserves_original_order_and_rejects_unsafe_identifiers() {
    let valid = run(&["export"], &versioned());
    let mut broken = valid.clone();
    let rows = broken["records"].as_array_mut().unwrap();
    rows.reverse();
    rows[0]["kind"] = json!("unrecognized");
    rows[1]["id"] = json!("/private/secret\n");
    let error = reject(&["diff"], &format!("{valid}{broken}"));
    assert_eq!(error["side"], "new");
    assert_eq!(error["record_index"], 1);
    assert_eq!(error["code"], "impact.invalid_id");
    assert!(error.get("record").is_none());
    assert!(!error.to_string().contains("private"));
    let id = broken["records"][0]["id"].clone();
    broken["records"][1]["id"] = id.clone();
    let error = reject(&["list"], &broken.to_string());
    assert_eq!(error["record_index"], 1);
    assert_eq!(error["code"], "impact.duplicate_id");
    assert_eq!(error["record"], id);
}

#[cfg(unix)]
#[test]
fn invalid_unicode_argument_is_a_single_redacted_rejection() {
    use std::os::unix::ffi::OsStrExt;
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-impact-map"))
        .args([JSON, "diff"])
        .arg(std::ffi::OsStr::from_bytes(b"/private/\xff"))
        .output()
        .unwrap();
    let error = diagnostic(&output);
    assert_eq!(error["code"], "impact.invalid_argument");
    assert!(!error.to_string().contains("private"));
}

#[cfg(unix)]
#[test]
fn closed_output_pipe_is_reported_without_a_panic() {
    let (reader, writer) = io::pipe().unwrap();
    drop(reader);
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-impact-map"))
        .args([JSON, "--version"])
        .stdout(writer)
        .output()
        .unwrap();
    let error = diagnostic(&output);
    assert_eq!(error["code"], "impact.write_failed");
    assert_eq!(error["stage"], "write");
}

#[test]
fn local_ids_only_select_within_a_single_snapshot() {
    let single = json!({"wire":"meros-trial/1", "contract":"cargo-impact-map/snapshot/1",
        "records":[{"id":"p1","kind":"package","name":"pkg@1"}]});
    let pair = format!("{single}\n{single}");
    for input in ["", "bad JSON", &pair] {
        let (sent, result) = invoke(&[JSON, "diff", "#p1"], input);
        let e = diagnostic(&result);
        assert_eq!(e["code"], "impact.invalid_argument");
        assert_eq!(e["stage"], "arguments");
        assert_eq!(e["argument"], "package");
        assert_eq!(e["action"], "use_name_or_versioned_name");
        assert!(e.get("side").is_none());
        if let Err(error) = sent {
            assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        }
    }
    for cmd in ["deps", "impact"] {
        assert_eq!(run(&[cmd, "#p1"], &single), run(&[cmd, "pkg"], &single));
    }
    assert_eq!(
        diff(&single, &single, Some("pkg")),
        diff(&single, &single, Some("pkg@1"))
    );
}

#[test]
fn diff_distinguishes_unknown_headers_from_valid_projections() {
    let valid = run(&["export"], &versioned());
    let mut unknown = valid.clone();
    unknown["contract"] = json!("/private/unknown");
    let mut bad_wire = unknown.clone();
    bad_wire["wire"] = json!("/private/wire");
    let mut broken = run(&["deps", "tool"], &valid);
    broken["records"][0]["id"] = json!("invalid.");
    for (input, code, action) in [
        (unknown, "unknown_contract", "check_contract"),
        (bad_wire, "unknown_wire", "check_wire"),
        (broken, "invalid_id", "fix_id"),
        (
            run(&["deps", "tool"], &valid),
            "snapshot_required",
            "use_snapshot",
        ),
        (
            run(&["impact", "tool"], &valid),
            "snapshot_required",
            "use_snapshot",
        ),
    ] {
        for (side, pair) in [
            ("old", format!("{input}{valid}")),
            ("new", format!("{valid}{input}")),
        ] {
            let error = reject(&["diff"], &pair);
            assert_eq!(error["side"], side);
            assert_eq!(error["code"], format!("impact.{code}"));
            assert_eq!(error["stage"], "validate");
            assert_eq!(error["action"], action);
            assert!(!error.to_string().contains("private"));
        }
    }
}

#[test]
fn malformed_package_labels_are_rejected_before_input() {
    let single = json!({"wire":"meros-trial/1","contract":"cargo-impact-map/snapshot/1",
        "records":[{"id":"p1","kind":"package","name":"pkg@1"}]});
    let pair = format!("{single}{single}");
    let single = single.to_string();
    for cmd in ["deps", "impact", "diff"] {
        let valid = if cmd == "diff" { &pair } else { &single };
        for query in ["pkg@", "@1", "pkg@1@2"] {
            for input in ["", "!", valid] {
                let (sent, output) = invoke(&[JSON, cmd, query], input);
                let error = diagnostic(&output);
                assert_eq!(error["code"], "impact.invalid_argument");
                assert_eq!(error["stage"], "arguments");
                assert_eq!(error["argument"], "package");
                assert_eq!(error["action"], "use_name_or_versioned_name");
                assert!(error.get("side").is_none());
                if let Err(error) = sent {
                    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
                }
            }
        }
    }
}

#[test]
fn custom_snapshot_names_and_versions_are_not_restricted_to_cargo_syntax() {
    let single = json!({"wire":"meros-trial/1","contract":"cargo-impact-map/snapshot/1",
        "records":[{"id":"p1","kind":"package","name":"A B#c＠@v 1+β"}]});
    for cmd in ["deps", "impact"] {
        let selected = run(&[cmd, "#p1"], &single);
        for query in ["A B#c＠", "A B#c＠@v 1+β"] {
            assert_eq!(run(&[cmd, query], &single), selected);
        }
    }
    for focus in ["A B#c＠", "A B#c＠@v 1+β"] {
        let report = diff(&single, &single, Some(focus));
        assert_eq!(
            report["focus"],
            json!({"old":"A B#c＠@v 1+β","new":"A B#c＠@v 1+β"})
        );
    }
    let missing = reject(&["diff", "other@1"], &format!("{single}{single}"));
    assert_eq!(missing["code"], "impact.package_not_found");
}

#[test]
fn follow_the_readme_from_a_shared_dependency_to_a_versioned_diff() {
    let snapshot = |version: &str| {
        let path = format!("examples/cargo-deny-{version}.metadata.json");
        execute(&["export"], &std::fs::read_to_string(path).unwrap(), true)
    };
    let old = snapshot("0.22.2");
    let new = snapshot("0.22.3");
    let callers = execute(&["impact", "tame-index"], &new, true);
    assert_eq!(
        execute(&["list"], &callers, true),
        "#p136\ttame-index@0.28.1\n#p16\tcargo-deny@0.22.3\n"
    );
    let edges = execute(&["edges"], &callers, true);
    assert_eq!(
        edges
            .lines()
            .map(|row| row.split('\t').nth(5).unwrap())
            .collect::<Vec<_>>(),
        ["dev", "normal"]
    );

    let pair = old + &new;
    assert_eq!(
        reject(&["diff", "windows-sys"], &pair),
        json!({"code":"impact.ambiguous_package","stage":"select","action":"specify_version"})
    );
    for (label, counts) in [
        ("windows-sys@0.61.2", [21, 10, 10]),
        ("windows-sys@0.52.0", [6, 18, 6]),
    ] {
        let report: Value = serde_json::from_str(&execute(&["diff", label], &pair, true)).unwrap();
        assert_eq!(
            ["old", "new", "retained"].map(|key| report["impact"][key].as_array().unwrap().len()),
            counts
        );
    }
}
