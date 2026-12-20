//! Trusted experiment manifests describe the active callers. The source
//! digest alone cannot name their inputs. A cache hit requires both.
use crate::{Receipt, Result, Selection, digest, store::incoming_rows, valid_digest};
use meros_proto::Delivery;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub engine: String,
    pub path: String,
    pub limit: usize,
    pub nodes: usize,
    pub edges: Vec<(usize, usize)>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub source: String,
    pub binary: String,
    pub callers: BTreeMap<String, Job>,
}

impl Job {
    fn check(&self, name: &str) -> Result<()> {
        if !matches!(name, "tree" | "chain" | "workspace")
            || !matches!(self.engine.as_str(), "scan" | "indexed")
            || !matches!(self.path.as_str(), "engine" | "direct")
            || self.limit > 512
            || !(16..=256).contains(&self.nodes)
            || self.edges.len() > 512
            || self
                .edges
                .iter()
                .any(|&(a, b)| a >= self.nodes || b >= self.nodes)
            || self.edges.iter().collect::<BTreeSet<_>>().len() != self.edges.len()
        {
            return Err("unsupported runtime request".into());
        }

        Ok(())
    }
    fn expected(&self) -> Vec<Vec<usize>> {
        let mut expected = vec![vec![]; self.nodes];
        for (i, &(_, to)) in self.edges.iter().enumerate() {
            expected[to].push(self.nodes + 1 + i);
        }
        expected
    }
}

impl Plan {
    pub fn suite(&self) -> String {
        digest(json!([self.source, self.binary]).to_string().as_bytes())
    }

    pub fn key(&self, name: &str) -> String {
        digest(
            json!([self.source, self.binary, name, self.callers[name]])
                .to_string()
                .as_bytes(),
        )
    }

    fn check(&self) -> Result<()> {
        if !valid_digest(&self.source) || !valid_digest(&self.binary) || self.callers.is_empty() {
            return Err("missing execution identity or callers".into());
        }
        for (name, job) in &self.callers {
            job.check(name)?;
        }
        Ok(())
    }
}

/// File and config are intentionally incomplete controls. Only exact
/// binds the caller, engine, path, page size and ordered input together.
pub fn select(previous: Option<&Plan>, now: &Plan) -> Result<Value> {
    now.check()?;
    if let Some(before) = previous {
        before.check()?;
        if before.suite() != now.suite() {
            return Err("runtime comparison requires unchanged source and binaries".into());
        }
    }
    let full: Vec<_> = now.callers.keys().collect();
    let mut config = vec![];
    let mut exact = vec![];
    for (name, job) in &now.callers {
        let old = previous.and_then(|p| p.callers.get(name));
        if old.is_none_or(|o| {
            (o.engine.as_str(), o.path.as_str(), o.limit)
                != (job.engine.as_str(), job.path.as_str(), job.limit)
        }) {
            config.push(name);
        }
        if old != Some(job) {
            exact.push(name);
        }
    }
    let file = if previous.is_none() {
        full.clone()
    } else {
        vec![]
    };
    Ok(json!({"file":file,"config":config,"exact":exact,"full":full}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    tests: Receipt,
    callers: BTreeMap<String, Observation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    run: String,
    caller: String,
    job: Job,
    calls: BTreeMap<String, usize>,
    count: usize,
    graph: Delivery,
}

fn bound(run: &str, key: &str) -> bool {
    run.split_once('@').is_some_and(|(label, id)| {
        !label.is_empty()
            && label.len() <= 128
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && key == id
    })
}

impl Observation {
    fn answers(&self) -> Result<Vec<Vec<usize>>> {
        let n = self.job.nodes;
        let rows = incoming_rows(&self.graph, n)?;
        let expected = self.job.expected();
        let mut answers = Vec::with_capacity(n);
        for (index, ids) in expected.iter().enumerate() {
            let target = format!("{n}/{}", index + 1);
            let &(reference, actual) = rows
                .get(target.as_str())
                .ok_or("missing requested target")?;
            let list = if ids.is_empty() {
                "-".to_owned()
            } else {
                ids.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            };
            if reference != list {
                return Err("reference differs from ordered input".into());
            }
            let observed = if actual == "-" {
                vec![]
            } else {
                actual
                    .split(',')
                    .map(str::parse)
                    .collect::<std::result::Result<Vec<usize>, _>>()?
            };
            answers.push(observed);
        }
        Ok(answers)
    }
}

/// These readers accept the same complete delivery. Do not treat a
/// partial diagnostic cache as evidence about the current inputs.
pub fn report(reader: &str, plan: &Plan, bundle: &Bundle) -> Result<Value> {
    plan.check()?;
    let catalogue = Selection::extended()?;
    let receipt = &bundle.tests;
    if !bound(&receipt.run, &plan.suite())
        || receipt.count != catalogue.cases.len()
        || receipt
            .results(&receipt.run, &catalogue.cases)?
            .values()
            .any(|&v| v != "pass")
        || !plan.callers.keys().eq(bundle.callers.keys())
    {
        return Err("missing full passing suite or wrong active caller set".into());
    }
    let mut callers = BTreeMap::new();
    for (name, row) in &bundle.callers {
        let job = &plan.callers[name];
        if &row.job != job
            || row.caller != *name
            || !bound(&row.run, &plan.key(name))
            || row.count != job.nodes
        {
            return Err("stale or misassigned observation".into());
        }
        let route = if job.path == "direct" {
            "direct"
        } else {
            &job.engine
        };
        if row.calls.len() != 3
            || ["indexed", "scan", "direct"].iter().any(|&engine| {
                row.calls.get(engine).copied() != Some(if engine == route { job.nodes } else { 0 })
            })
        {
            return Err("read path disagrees with request".into());
        }
        let answers = row.answers()?;
        let value = match reader {
            "paths" => json!(row.calls),
            "sizes" => json!(answers.iter().map(Vec::len).collect::<Vec<_>>()),
            "failures" => {
                json!(
                    answers
                        .iter()
                        .zip(job.expected())
                        .enumerate()
                        .filter_map(|(i, (actual, want))| (*actual != want).then_some(i + 1))
                        .collect::<Vec<_>>()
                )
            }
            _ => return Err("unknown runtime reader".into()),
        };
        callers.insert(name, value);
    }
    Ok(json!({"passed": receipt.count, "callers": callers}))
}

// Compare observations by value, independently of local Meros graph IDs.
// This diagnostic may inspect stale *but well formed* observations. It
// never validates them against another plan for reuse.
pub fn observations(bundle: &Bundle) -> Result<BTreeMap<String, Value>> {
    bundle
        .callers
        .iter()
        .map(|(name, row)| {
            row.job.check(name)?;
            Ok((name.clone(), json!([row.calls, row.answers()?])))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unchanged_source_cannot_authorize_an_input_or_caller_change() -> Result<()> {
        let mut before = Plan {
            source: "1".repeat(64),
            binary: "2".repeat(64),
            callers: BTreeMap::new(),
        };
        let req = Job {
            engine: "scan".into(),
            path: "engine".into(),
            limit: 1,
            nodes: 16,
            edges: vec![(1, 0), (2, 0)],
        };
        before.callers.insert("tree".into(), req.clone());
        let mut now = before.clone();
        now.callers.get_mut("tree").unwrap().edges.reverse();
        now.callers.insert("workspace".into(), req);
        let decision = select(Some(&before), &now)?;
        assert_eq!(decision["file"], json!([]));
        assert_eq!(decision["config"], json!(["workspace"]));
        assert_eq!(decision["exact"], json!(["tree", "workspace"]));
        assert_ne!(before.key("tree"), now.key("tree"));
        assert_ne!(before.key("tree"), now.key("workspace"));
        now.binary = "3".repeat(64);
        assert!(select(Some(&before), &now).is_err());
        now.binary = before.binary.clone();
        now.callers.get_mut("workspace").unwrap().edges.push((1, 0));
        assert!(select(Some(&before), &now).is_err());
        Ok(())
    }
}
