//! Compare the executable inventory and per-test observations with declarations.
//! Only the collector executes code. The offline reader has no source checkout.
use crate::{Capture, Inputs, Receipt, Result, Route, Routes, SESSION, STORE, Selection};
use meros_proto::{Delivery, Kind, Profile, Record, read_json, read_object};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const CONTRACT: &str = "urn:example:meros:case-coverage:1";
const INDEXED: &str = "meros-query-indexed";
pub(crate) const WATCH: [&str; 2] = [INDEXED, SESSION];
const PAIR: &[(&str, &str)] = &[("case", "case"), ("component", "component")];
const COVERAGE: Profile = Profile {
    contract: CONTRACT,
    max_records: 2 + 76 * 3,
    kinds: &[
        ("case", Kind::Named),
        ("component", Kind::Named),
        ("hit", Kind::Relation(PAIR)),
        ("miss", Kind::Relation(PAIR)),
    ],
};

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Shape {
    size: usize,
    degree: usize,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Dependencies {
    session_cases: Vec<String>,
    #[serde(default)]
    indexed_cases: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Guard {
    inventory: BTreeMap<String, Shape>,
    unregistered: Vec<String>,
    dependencies: Dependencies,
}

pub(crate) fn caller_name(id: &str) -> bool {
    id.len() <= 32
        && id != STORE
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
        && !id
            .strip_prefix('c')
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
}

fn named_map(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|m| m.values().all(Value::is_object))
}

pub(crate) fn named_guard(inputs: &Value) -> bool {
    inputs.get("guard").is_none_or(|g| {
        g.is_object() && named_map(&g["inventory"]) && g["dependencies"].is_object()
    })
}

impl Selection {
    pub fn guarded() -> Result<Self> {
        // Guarded declarations are live inputs. A rebuilt tool must still
        // accept the previous declaration as historical evidence.
        let mut plan = Self::integrated()?;
        plan.guarded = true;
        Ok(plan)
    }

    pub fn includes_guard(&self) -> bool {
        self.guarded
    }
}

impl Guard {
    pub fn discover(
        inventory: &[u8],
        declarations: &[u8],
        dependencies: &[u8],
    ) -> Result<(Self, Routes)> {
        let inventory: Value = read_json(inventory, 4096)?;
        let declarations: Value = read_json(declarations, 4096)?;
        if !named_map(&inventory) || !named_map(&declarations) {
            return Err("expected named executable inventory and route declarations".into());
        }
        let inventory: BTreeMap<String, Shape> =
            serde_json::from_value(inventory).map_err(meros_proto::JsonError::Decode)?;
        let mut routes: Routes =
            serde_json::from_value(declarations).map_err(meros_proto::JsonError::Decode)?;
        let mut unregistered = Vec::new();
        for id in inventory.keys() {
            if !routes.contains_key(id) {
                unregistered.push(id.clone());
                // A diagnostic invocation cannot grant the missing approval.
                routes.insert(
                    id.clone(),
                    Route {
                        engine: "indexed".into(),
                        path: "engine".into(),
                    },
                );
            }
        }
        Ok((
            Self {
                inventory,
                unregistered,
                dependencies: read_object(dependencies, 4096)?,
            },
            routes,
        ))
    }

    pub(crate) fn shape(&self, name: &str) -> Result<(usize, usize)> {
        let shape = self
            .inventory
            .get(name)
            .ok_or("unknown executable caller")?;
        Ok((shape.size, shape.degree))
    }

    pub(crate) fn check(&self, selection: &Selection, inputs: &Inputs) -> Result<()> {
        if self.inventory.len() > 16
            || !self.inventory.keys().eq(inputs.routes.keys())
            || self.shape("tree")? != (64, 3)
            || self.shape("chain")? != (32, 1)
            || self.inventory.iter().any(|(id, s)| {
                !caller_name(id)
                    || !(16..=512).contains(&s.size)
                    || !(1..s.size).contains(&s.degree)
            })
            || !self.unregistered.windows(2).all(|p| p[0] < p[1])
            || self.unregistered.iter().any(|id| {
                inputs
                    .routes
                    .get(id)
                    .is_none_or(|r| r.engine != "indexed" || r.path != "engine")
            })
            || inputs.routes.values().any(|r| {
                !matches!(r.engine.as_str(), "scan" | "indexed")
                    || !matches!(r.path.as_str(), "engine" | "direct")
            })
            || inputs.requested.iter().any(|id| {
                id != STORE && !selection.cases.contains_key(id) && !inputs.routes.contains_key(id)
            })
        {
            return Err("invalid or inconsistent executable inventory".into());
        }
        for component in WATCH {
            let ids = self.declared(component);
            if !ids.windows(2).all(|p| p[0] < p[1])
                || ids.iter().any(|id| !selection.cases.contains_key(id))
            {
                return Err("unknown, unsorted or repeated coverage declaration".into());
            }
        }
        Ok(())
    }

    pub(crate) fn declared(&self, component: &str) -> &[String] {
        if component == SESSION {
            &self.dependencies.session_cases
        } else {
            &self.dependencies.indexed_cases
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    hit: Vec<String>,
    status: String,
}

/// A miss is explicit. A missing row cannot turn into negative evidence.
pub fn trace_receipt(run: &str, input: &[u8]) -> Result<Receipt> {
    let data: Value = read_json(input, 65536)?;
    if !named_map(&data) {
        return Err("expected named probe rows".into());
    }
    let probes: BTreeMap<String, Probe> =
        serde_json::from_value(data).map_err(meros_proto::JsonError::Decode)?;
    let count = probes.len();
    let mut records: Vec<_> = WATCH
        .iter()
        .map(|&component| Record::Named {
            id: component.into(),
            kind: "component".into(),
            name: component.into(),
        })
        .collect();
    for (id, probe) in probes {
        if !matches!(probe.status.as_str(), "pass" | "fail")
            || !probe.hit.windows(2).all(|p| p[0] < p[1])
            || probe.hit.iter().any(|s| !WATCH.contains(&s.as_str()))
        {
            return Err("unexpected probe result".into());
        }
        records.push(Record::Named {
            id: id.clone(),
            kind: "case".into(),
            name: format!("{id}/{}", probe.status),
        });
        for component in WATCH {
            let hit = probe.hit.iter().any(|name| name == component);
            records.push(Record::Relation {
                id: format!("r{}", records.len()),
                kind: if hit { "hit" } else { "miss" }.into(),
                roles: BTreeMap::from([
                    ("case".into(), id.clone()),
                    ("component".into(), component.into()),
                ]),
            });
        }
    }
    let graph = Delivery::new(&COVERAGE, records);
    graph.validate(&COVERAGE)?;
    Ok(Receipt {
        run: run.into(),
        count,
        graph,
    })
}

pub(crate) type Hits = BTreeMap<String, BTreeSet<String>>;

impl Capture {
    pub(crate) fn trace_rows(&self, label: &str, results: &BTreeMap<String, &str>) -> Result<Hits> {
        let inputs = &self.basis.inputs;
        let guarded = inputs.guard.is_some();
        let tests = inputs
            .requested
            .iter()
            .filter(|id| id.as_str() != STORE && !inputs.routes.contains_key(*id))
            .count();
        if !guarded || tests == 0 {
            if self.trace.is_some() {
                return Err("unexpected coverage receipt".into());
            }
            return Ok(Hits::new());
        }
        let trace = self.trace.as_ref().ok_or("missing coverage receipt")?;
        if trace.run != self.basis.run(label)? || trace.count != tests || results.len() != tests {
            return Err("coverage scope or run mismatch".into());
        }
        trace.graph.validate(&COVERAGE)?;
        let mut names = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for record in &trace.graph.records {
            if let Record::Named { id, kind, name } = record {
                let value = if kind == "case" {
                    let (key, status) = name.split_once('/').ok_or("missing probe status")?;
                    if !matches!(status, "pass" | "fail") || results.get(key) != Some(&status) {
                        return Err("coverage and ordinary execution disagree".into());
                    }
                    key
                } else {
                    if !WATCH.contains(&name.as_str()) {
                        return Err("unknown coverage component".into());
                    }
                    name.as_str()
                };
                if !seen.insert(value) {
                    return Err("duplicate coverage name".into());
                }
                names.insert(id, value);
            }
        }
        let mut hits = Hits::new();
        let mut pairs = BTreeSet::new();
        for record in &trace.graph.records {
            if let Record::Relation { kind, roles, .. } = record {
                let id = names[&roles["case"]];
                let component = names[&roles["component"]];
                if !pairs.insert((id, component)) {
                    return Err("duplicate coverage cell".into());
                }
                let row = hits.entry(id.into()).or_default();
                if kind == "hit" {
                    row.insert(component.into());
                }
            }
        }
        if pairs.len() != WATCH.len() * tests {
            return Err("incomplete coverage matrix".into());
        }
        Ok(hits)
    }
}

/// Expand to executable siblings, not just the entries a stale policy lists.
/// Keep the reasons separate from the resulting, potentially repaired verdict.
#[derive(Default)]
pub(crate) struct Expansion {
    causes: BTreeMap<String, BTreeSet<String>>,
}

impl Expansion {
    pub(crate) fn between(plan: &Selection, a: &Inputs, b: &Inputs, previous: &Hits) -> Self {
        let mut out = Self::default();
        let (Some(old), Some(now)) = (&a.guard, &b.guard) else {
            return out;
        };
        let mut widen_queries = |reason: &str| {
            out.causes.insert(
                reason.into(),
                b.routes.keys().cloned().chain([STORE.into()]).collect(),
            );
        };
        if old.inventory != now.inventory || old.unregistered != now.unregistered {
            widen_queries("caller-inventory");
        }
        for part in ["caller-tree", "caller-chain", "route-consumer"] {
            if a.components[part] != b.components[part] {
                widen_queries(part);
            }
        }
        if !now.unregistered.is_empty() && (a.routes != b.routes || a.components != b.components) {
            widen_queries("unregistered");
        }
        let mut widen_target = |target: &str, reason: &str| {
            out.causes
                .entry(format!("{reason}:{target}"))
                .or_insert_with(|| {
                    plan.cases
                        .iter()
                        .filter(|(_, case)| case[1] == target)
                        .map(|(id, _)| id.clone())
                        .collect()
                });
        };
        for (id, [_, target, source, _]) in &plan.cases {
            if a.tests[source] != b.tests[source] {
                // Diagnostic reruns do not approve changed assertions.
                widen_target(target, "test-source");
            }
            for component in WATCH {
                let was = old.declared(component).contains(id);
                let declared = now.declared(component).contains(id);
                let hit = previous.get(id).is_some_and(|r| r.contains(component));
                if was != declared
                    || (hit && !declared && a.components[component] != b.components[component])
                {
                    widen_target(target, component);
                }
            }
        }
        out
    }

    pub(crate) fn includes(&self, id: &str) -> bool {
        self.causes.values().any(|scope| scope.contains(id))
    }

    pub(crate) fn expire(&self, id: &str, replaced: bool, row: &mut Value) {
        if !replaced && self.includes(id) {
            if row["state"] == "supported" {
                row["state"] = json!("stale");
            }
            if let Some(stale) = row["stale"].as_array_mut() {
                stale.push(json!("expanded"));
            }
        }
    }

    pub(crate) fn report(&self) -> Value {
        json!(self.causes)
    }
}

impl Guard {
    pub(crate) fn summarize(&self, hits: &Hits) -> (Value, BTreeSet<String>) {
        let mut missing = Hits::new();
        for (id, observed) in hits {
            for part in observed {
                if !self.declared(part).contains(id) {
                    missing.entry(id.clone()).or_default().insert(part.clone());
                }
            }
        }
        let blocked = missing.keys().chain(&self.unregistered).cloned().collect();
        (
            json!({"unregistered":self.unregistered,"undeclared":missing,"hits":hits}),
            blocked,
        )
    }
}
