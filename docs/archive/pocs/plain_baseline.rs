//! Common Mechanism Review (M-009) plain-Rust baseline.
//!
//! Independent of `meros_core`: three small domain scenarios using only `std`
//! collections, reading the repository's real files. Used to compare
//! domain-operation cost with the extra semantics Meros provides (identity,
//! schema, transactions, provenance, lineage, codec, ...).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

type Graph = BTreeMap<String, BTreeSet<String>>;
type Closure = BTreeMap<String, BTreeSet<String>>;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate lives under <repo>/crates/meros-core")
        .to_path_buf()
}

fn read_file(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn sorted_files(dir: &Path, ext: &str) -> Vec<(String, PathBuf)> {
    let mut files: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some(ext))
        .map(|path| {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .expect("utf-8 stem");
            (stem.to_string(), path)
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

fn transitive_closure(graph: &Graph) -> Closure {
    let mut out = BTreeMap::new();
    for start in graph.keys() {
        let mut seen = BTreeSet::new();
        let mut queue: VecDeque<String> = graph.get(start).into_iter().flatten().cloned().collect();
        while let Some(node) = queue.pop_front() {
            if !seen.insert(node.clone()) {
                continue;
            }
            if let Some(next) = graph.get(&node) {
                queue.extend(next.iter().filter(|t| !seen.contains(*t)).cloned());
            }
        }
        out.insert(start.clone(), seen);
    }
    out
}

fn reachable_pairs(closure: &Closure) -> usize {
    closure.values().map(BTreeSet::len).sum()
}

fn edge_count(graph: &Graph) -> usize {
    graph.values().map(BTreeSet::len).sum()
}

fn markdown_md_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find("](") {
        rest = &rest[pos + 2..];
        let end = rest.find(')').unwrap_or(rest.len());
        let raw = rest[..end].split('#').next().unwrap_or("").trim();
        if raw.ends_with(".md") && !raw.starts_with("http") {
            let file = raw.rsplit('/').next().unwrap_or(raw);
            if let Some(stem) = file.strip_suffix(".md") {
                targets.push(stem.to_string());
            }
        }
        rest = &rest[end..];
    }
    targets
}

fn knowledge_baseline() {
    let entries = sorted_files(&repo_root().join("specs"), "md");
    let mut texts = BTreeMap::new();
    let mut titles = BTreeMap::new();
    for (name, path) in &entries {
        let text = read_file(path);
        let title = text
            .lines()
            .find_map(|line| line.strip_prefix("# ").map(str::to_owned))
            .unwrap_or_else(|| name.clone());
        titles.insert(name.clone(), title);
        texts.insert(name.clone(), text);
    }
    let names: BTreeSet<String> = entries.iter().map(|(name, _)| name.clone()).collect();
    let mut graph: Graph = names.iter().map(|n| (n.clone(), BTreeSet::new())).collect();
    for (name, text) in &texts {
        for target in markdown_md_targets(text) {
            if target != *name && names.contains(&target) {
                graph.get_mut(name).expect("node").insert(target);
            }
        }
    }

    let spec_count = entries.len();
    let direct_edges = edge_count(&graph);
    let pairs = reachable_pairs(&transitive_closure(&graph));
    assert!(
        spec_count >= 8,
        "expected at least 8 specs, got {spec_count}"
    );
    assert!(direct_edges > 0, "expected spec links");

    // Plain version map stores counters only; rollback needs a saved edge set.
    let mut versions: BTreeMap<String, usize> = BTreeMap::new();
    versions.insert("v1_direct_edges".into(), direct_edges);
    versions.insert("v1_reachable_pairs".into(), pairs);
    let removed = graph
        .iter()
        .find_map(|(from, to)| to.iter().next().map(|t| (from.clone(), t.clone())))
        .expect("non-empty spec graph");
    let mut edited = graph.clone();
    edited.get_mut(&removed.0).expect("node").remove(&removed.1);
    let edited_pairs = reachable_pairs(&transitive_closure(&edited));
    versions.insert("v2_reachable_pairs".into(), edited_pairs);

    println!(
        "knowledge_baseline: specs={} direct_edges={} reachable_pairs={} ({} titles, e.g. \"{}\" -> \"{}\")",
        spec_count,
        direct_edges,
        pairs,
        titles.len(),
        entries[0].0,
        titles[&entries[0].0]
    );
    println!(
        "knowledge_baseline: version_map={:?} removed_edge={}->{} current_pairs={} (no provenance/identity/atomic commit)",
        versions, removed.0, removed.1, edited_pairs
    );
}

fn json_string(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = text.find(&needle)?;
    let after = &text[start + needle.len()..];
    let colon = after.find(':')?;
    let mut chars = after[colon + 1..].trim_start().strip_prefix('"')?.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => out.push(chars.next()?),
            other => out.push(other),
        }
    }
    None
}

fn json_string_array(text: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let Some(start) = text.find(&needle) else {
        return Vec::new();
    };
    let after = &text[start + needle.len()..];
    let Some(open) = after.find('[') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut chars = after[open + 1..].chars();
    while let Some(c) = chars.next() {
        if c == ']' {
            break;
        }
        if c != '"' {
            continue;
        }
        let mut value = String::new();
        while let Some(ch) = chars.next() {
            match ch {
                '"' => break,
                '\\' => value.extend(chars.next()),
                other => value.push(other),
            }
        }
        out.push(value);
    }
    out
}

fn collaboration_baseline() {
    let examples = repo_root().join(".agents/protocols/examples");
    let task = read_file(&examples.join("task.json"));
    let result = read_file(&examples.join("result.json"));
    let evidence = read_file(&examples.join("evidence.json"));
    let handoff = read_file(&examples.join("handoff.json"));
    let task_id = json_string(&task, "task_id").expect("task_id");
    let goal = json_string(&task, "goal").expect("goal");
    let status = json_string(&result, "status").expect("status");
    let evidence_check = json_string(&evidence, "check_id").expect("check_id");
    let evidence_count = result.matches("\"check_id\"").count();
    let next_steps = json_string_array(&handoff, "next_steps");
    assert_eq!(
        json_string(&handoff, "task_id").as_deref(),
        Some(task_id.as_str())
    );
    assert!(!task_id.is_empty() && !goal.is_empty());
    assert!(evidence_count >= 1 && !next_steps.is_empty());

    let actors = [("human", "Human"), ("agent", "Agent")];
    let mut requests: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (from, to) in [
        ("human", "agent"),
        ("agent", "human"),
        ("agent", "human"),
        ("human", "agent"),
    ] {
        *requests
            .entry((from.to_string(), to.to_string()))
            .or_insert(0) += 1;
    }

    struct Assignment {
        seq: usize,
        task_id: String,
        actor: String,
        state: String,
    }
    let make = |seq, actor: &str, state: &str| Assignment {
        seq,
        task_id: task_id.clone(),
        actor: actor.into(),
        state: state.into(),
    };
    let mut history = vec![
        make(1, "agent", "assigned"),
        make(2, "agent", "accepted"),
        make(3, "human", "review"),
    ];
    let original_chain = history.len();
    let mut current_index = history.len() - 1;
    assert_eq!(history[current_index].state, "review");

    // Removing a historical Vec entry shifts indices: without updating the
    // independent current pointer, looking up the old index loses current state.
    history.remove(0);
    let stale_lookup_lost = history.get(current_index).is_none();
    assert!(stale_lookup_lost);
    current_index -= 1;
    let chain_after_remove = history.len();
    assert_eq!(history[current_index].state, "review");

    history.push(make(4, "human", "handoff"));
    current_index = history.len() - 1;
    let current = &history[current_index];
    assert_eq!(current.state, "handoff");
    assert_eq!(current.task_id, task_id);
    let total_requests: usize = requests.values().sum();
    println!(
        "collaboration_baseline: task_id={} status={} actors={} goal_chars={}",
        task_id,
        status,
        actors.len(),
        goal.chars().count()
    );
    println!(
        "collaboration_baseline: assignment_chain={}->{}->{} current={}:{}:{} stale_lookup_lost={} requests={:?}",
        original_chain,
        chain_after_remove,
        history.len(),
        current.seq,
        current.actor,
        current.state,
        stale_lookup_lost,
        requests
    );
    println!(
        "collaboration_baseline: evidence={} evidence_check={} handoff_next_steps={} total_requests={} (Vec/Map only; no atomic transactions)",
        evidence_count,
        evidence_check,
        next_steps.len(),
        total_requests
    );
}

fn parse_crate_use(stmt: &str) -> Vec<String> {
    let Some(pos) = stmt.find("crate::") else {
        return Vec::new();
    };
    let rest = stmt[pos + "crate::".len()..]
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    if let Some(inner) = rest.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        return inner
            .split(',')
            .filter_map(|part| {
                let ident = part.trim().split("::").next()?.trim();
                (!ident.is_empty() && ident != "self").then(|| ident.to_string())
            })
            .collect();
    }
    let ident = rest.split("::").next().unwrap_or("").trim();
    if ident.is_empty() {
        Vec::new()
    } else {
        vec![ident.to_string()]
    }
}

fn rust_crate_uses(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut targets = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_start();
        if line.starts_with("use crate::") || line.starts_with("pub use crate::") {
            let mut stmt = String::new();
            loop {
                stmt.push_str(lines[i].trim());
                if stmt.contains(';') || i + 1 >= lines.len() {
                    break;
                }
                i += 1;
            }
            targets.extend(parse_crate_use(&stmt));
        }
        i += 1;
    }
    targets
}

fn analysis_baseline() {
    let entries = sorted_files(&repo_root().join("crates/meros-core/src"), "rs");
    let modules: BTreeSet<String> = entries.iter().map(|(name, _)| name.clone()).collect();
    let mut graph: Graph = modules
        .iter()
        .map(|m| (m.clone(), BTreeSet::new()))
        .collect();
    for (module, path) in &entries {
        let text = read_file(path);
        let non_test = text
            .find("#[cfg(test)]")
            .map_or(text.as_str(), |i| &text[..i]);
        for target in rust_crate_uses(non_test) {
            if target != *module && modules.contains(&target) {
                graph.get_mut(module).expect("node").insert(target);
            }
        }
    }
    let module_count = entries.len();
    let direct_edges = edge_count(&graph);
    let closure_pairs = reachable_pairs(&transitive_closure(&graph));
    assert!(
        module_count >= 13,
        "expected at least 13 modules, got {module_count}"
    );
    assert!(direct_edges > 0, "expected crate-internal dependencies");

    let mut edited = graph.clone();
    let removed = edited
        .iter()
        .find_map(|(from, to)| to.iter().next().map(|t| (from.clone(), t.clone())))
        .expect("non-empty dependency graph");
    edited.get_mut(&removed.0).expect("node").remove(&removed.1);
    let after_remove = reachable_pairs(&transitive_closure(&edited));

    let added = modules.iter().find_map(|from| {
        modules
            .iter()
            .rev()
            .find(|to| from != *to && !edited.get(from).expect("node").contains(*to))
            .map(|to| (from.clone(), to.clone()))
    });
    if let Some((from, to)) = &added {
        edited.get_mut(from).expect("node").insert(to.clone());
    }
    let after_add = reachable_pairs(&transitive_closure(&edited));
    println!(
        "analysis_baseline: modules={} direct_edges={} closure_pairs={} (non-test `use crate::` scan)",
        module_count, direct_edges, closure_pairs
    );
    println!(
        "analysis_baseline: removed={}->{} pairs_after_remove={} added={} pairs_after_add={} edited_edges={} (recompute only; no history/lineage/rollback)",
        removed.0,
        removed.1,
        after_remove,
        added
            .as_ref()
            .map(|(a, b)| format!("{a}->{b}"))
            .unwrap_or_else(|| "none".into()),
        after_add,
        edge_count(&edited)
    );
}

fn main() {
    knowledge_baseline();
    collaboration_baseline();
    analysis_baseline();
    println!("plain_baseline: all checks passed");
}
