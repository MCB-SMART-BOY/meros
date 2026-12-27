//! A caller's declaration, the code it depends on and the observed
//! dispatch counts have different jobs. Matching edge lists alone cannot
//! establish that the selected engine ran.
use crate::{CONSUMER, Capture, Inputs, LIMIT, Result, Selection, read_json, store::incoming};
use meros_proto::Delivery;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const POLICY: &[u8] = include_bytes!("../route-policy.json");
pub const SESSION: &str = "transitive-session";
pub(crate) const STORE_ENTRY: &str = "store-entry";
const DISPATCH: &str = "route-consumer";
const SCAN: &str = "meros-query-scan";
const INDEXED: &str = "meros-query-indexed";
pub(crate) const CALLERS: [&str; 2] = ["tree", "chain"];
pub(crate) const EXTRA_COMPONENTS: [&str; 6] = [
    SESSION,
    STORE_ENTRY,
    DISPATCH,
    SCAN,
    "caller-tree",
    "caller-chain",
];

/// Paths relative to the independent consumer workspace. New helpers
/// under route_evidence conservatively affect both callers.
pub fn route_component(path: &str) -> Option<&'static str> {
    match path {
        "examples/store_evidence.rs" => Some(STORE_ENTRY),
        "examples/route_evidence/scan.rs" => Some(SCAN),
        "examples/route_evidence/tree.rs" => Some("caller-tree"),
        "examples/route_evidence/chain.rs" => Some("caller-chain"),
        "examples/route_evidence.rs" => Some(DISPATCH),
        p if p.starts_with("examples/route_evidence/") => Some(DISPATCH),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Policy {
    pub session_cases: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub engine: String,
    pub path: String,
}

pub type Routes = BTreeMap<String, Route>;

impl Route {
    fn invoked(&self) -> &str {
        if self.path == "direct" {
            "direct"
        } else {
            &self.engine
        }
    }

    pub(crate) fn components(&self, caller: &str) -> Vec<&'static str> {
        let mut deps = vec!["meros-store-memory", CONSUMER, DISPATCH];
        // Additional callers live in the shared dispatch group.
        match caller {
            "tree" => deps.push("caller-tree"),
            "chain" => deps.push("caller-chain"),
            _ => (),
        }
        match self.invoked() {
            "indexed" => deps.push(INDEXED),
            // Replacing the engine through MerosCore::builder validates
            // both retained components' capability declarations too.
            "scan" => deps.extend([SCAN, "meros-derivation-transitive", "meros-codec-csr"]),
            _ => (),
        }
        deps
    }

    pub(crate) fn matches_calls(&self, row: &Value) -> bool {
        row["calls"][self.invoked()] == row["count"]
    }
}

fn validate(routes: &Routes) -> Result<()> {
    if !routes.contains_key("tree")
        || routes.iter().any(|(name, r)| {
            !CALLERS.contains(&name.as_str())
                || !matches!(r.engine.as_str(), "indexed" | "scan")
                || !matches!(r.path.as_str(), "direct" | "engine")
        })
    {
        return Err("missing tree caller or unknown caller, engine or path".into());
    }
    Ok(())
}

pub(crate) fn named_routes(value: &Value) -> bool {
    value.get("routes").is_none_or(|v| {
        v.as_object()
            .is_some_and(|map| map.values().all(Value::is_object))
    })
}

pub fn read_routes(input: impl std::io::Read) -> Result<Routes> {
    let data: Value = read_json(input, 4096)?;
    if !data
        .as_object()
        .is_some_and(|map| map.values().all(Value::is_object))
    {
        return Err("expected named caller declarations".into());
    }
    let routes = serde_json::from_value(data).map_err(meros_proto::JsonError::Decode)?;
    validate(&routes)?;
    Ok(routes)
}

impl Selection {
    pub fn routed() -> Result<Self> {
        let mut selection = Self::integrated()?;
        let policy: Policy = read_json(POLICY, LIMIT)?;
        if policy.session_cases.is_empty()
            || !policy
                .session_cases
                .windows(2)
                .all(|pair| pair[0] < pair[1])
            || policy
                .session_cases
                .iter()
                .any(|id| selection.cases.get(id).is_none_or(|c| c[1] != "derivation"))
        {
            return Err("invalid session dependency list".into());
        }
        selection.routes = Some(policy);
        Ok(selection)
    }

    pub fn includes_routes(&self) -> bool {
        self.routes.is_some() || self.guarded
    }

    pub fn check_route_policy(&self, bytes: &[u8]) -> Result<()> {
        if self.routes.is_some() && bytes != POLICY {
            return Err("rebuild the collector after changing route-policy.json".into());
        }
        Ok(())
    }

    pub(crate) fn check_routes(&self, inputs: &Inputs) -> Result<()> {
        if self.guarded {
            return inputs
                .guard
                .as_ref()
                .ok_or("missing coverage inventory")?
                .check(self, inputs);
        }
        if inputs.guard.is_some() {
            return Err("unexpected coverage inventory".into());
        }
        if self.includes_routes() {
            validate(&inputs.routes)?;
            if inputs
                .requested
                .iter()
                .any(|id| CALLERS.contains(&id.as_str()) && !inputs.routes.contains_key(id))
            {
                return Err("requested caller outside the active plan".into());
            }
        } else if !inputs.routes.is_empty() {
            return Err("unexpected caller declarations".into());
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteReceipt {
    run: String,
    caller: String,
    engine: String,
    path: String,
    count: usize,
    calls: BTreeMap<String, usize>,
    graph: Delivery,
}

impl Capture {
    pub(crate) fn route_observations(&self, label: &str) -> Result<BTreeMap<String, Value>> {
        let mut results = BTreeMap::new();
        if self.routes.is_empty() {
            return Ok(results);
        }
        let expected_run = self.basis.run(label)?;
        let inputs = &self.basis.inputs;
        for (name, receipt) in &self.routes {
            let route = inputs.routes.get(name).ok_or("undeclared caller receipt")?;
            let (size, degree) = if let Some(guard) = &inputs.guard {
                guard.shape(name)?
            } else {
                match name.as_str() {
                    "tree" => (64, 3),
                    "chain" => (32, 1),
                    _ => return Err("unknown query caller".into()),
                }
            };
            if inputs.requested.binary_search(name).is_err()
                || receipt.run != expected_run
                || name != &receipt.caller
                || receipt.engine != route.engine
                || receipt.path != route.path
                || receipt.count != size
                || !receipt
                    .calls
                    .keys()
                    .map(String::as_str)
                    .eq(["direct", "indexed", "scan"])
                || receipt
                    .calls
                    .values()
                    .try_fold(0usize, |sum, n| sum.checked_add(*n))
                    != Some(size)
            {
                return Err("incorrect caller, run, dispatch inventory or query count".into());
            }
            let mut row = incoming(&receipt.graph, &[(size, degree)])?;
            row["calls"] = json!(receipt.calls);
            results.insert(name.clone(), row);
        }
        Ok(results)
    }
}
