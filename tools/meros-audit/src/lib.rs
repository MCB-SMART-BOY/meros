//! Application-owned policy over independent meros-proto deliveries.
mod audit;
mod evolution;
mod guard;
mod history;
mod plan;
pub mod registry;
mod routes;
pub mod runtime;
mod store;
mod wire;

pub use audit::{assess_current, combine, compare};
pub use evolution::{MODES, evolution, file_delta};
pub use guard::{Guard, trace_receipt};
pub use history::{HistoryPlan, history, history_label, holdout, source_only};
use meros_proto::read_json;
pub use plan::COMPONENTS;
pub use routes::{Route, RouteReceipt, Routes, SESSION, read_routes, route_component};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
pub use store::{CONSUMER, DYNAMIC, STORE};
pub use wire::{Index, Receipt};

pub const LIMIT: usize = 24 * 1024 * 1024;
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Case = [String; 4];
type Versions = BTreeMap<String, String>;

const CATALOGUE: &[u8] = include_bytes!("../../meros-evidence/cases.json");
const POLICY: &[u8] = include_bytes!("../obligations.json");

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Obligation {
    id: String,
    rule: String,
    spec: String,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    presence: Vec<String>,
    cases: Vec<String>,
}

impl Obligation {
    fn specs(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.spec).chain(&self.requires)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    reviewed: Versions,
    obligations: Vec<Obligation>,
}

pub struct Selection {
    cases: BTreeMap<String, Case>,
    policy: Policy,
    extension: Option<plan::Extension>,
    store: Option<store::StorePlan>,
    routes: Option<routes::Policy>,
    guarded: bool,
}

impl Selection {
    pub fn load() -> Result<Self> {
        let cases: BTreeMap<String, Case> = read_json(CATALOGUE, LIMIT)?;
        let policy: Policy = read_json(POLICY, LIMIT)?;
        Self {
            cases,
            policy,
            extension: None,
            store: None,
            routes: None,
            guarded: false,
        }
        .validate(73)
    }

    fn validate(self, count: usize) -> Result<Self> {
        let Self { cases, policy, .. } = &self;
        let mut obligations = BTreeSet::new();
        let mut dependencies = BTreeSet::new();
        let mut assigned = BTreeSet::new();
        if cases.len() != count
            || cases
                .keys()
                .enumerate()
                .any(|(i, id)| *id != format!("c{:03}", i + 1))
            || cases.values().collect::<BTreeSet<_>>().len() != cases.len()
            || policy.obligations.is_empty()
        {
            return Err("invalid case catalogue or empty obligation list".into());
        }
        for obligation in &policy.obligations {
            if obligation.id.is_empty()
                || obligation.rule.is_empty()
                || !obligations.insert(&obligation.id)
                || obligation.cases.iter().collect::<BTreeSet<_>>().len() != obligation.cases.len()
                || obligation
                    .cases
                    .iter()
                    .any(|case| !cases.contains_key(case) || !assigned.insert(case))
                || obligation
                    .presence
                    .iter()
                    .any(|path| !path.starts_with("specs/"))
                || obligation.presence.iter().collect::<BTreeSet<_>>().len()
                    != obligation.presence.len()
                || obligation.specs().any(|s| !s.starts_with("specs/"))
                || obligation.specs().collect::<BTreeSet<_>>().len()
                    != 1 + obligation.requires.len()
            {
                return Err(format!("invalid obligation {}", obligation.id).into());
            }
            dependencies.extend(obligation.specs());
        }
        dependencies.extend(cases.values().map(|k| &k[2]));
        if !assigned.into_iter().eq(cases.keys()) {
            return Err("this pilot expects one primary assignment per selected case".into());
        }
        if !dependencies.into_iter().eq(policy.reviewed.keys())
            || !policy.reviewed.values().all(|v| valid_digest(v))
        {
            return Err(
                "the reference versions must cover exactly the specifications and test files"
                    .into(),
            );
        }
        Ok(self)
    }

    pub fn test_sources(&self) -> BTreeSet<&str> {
        self.cases.values().map(|v| v[2].as_str()).collect()
    }

    pub fn policy_id(&self) -> String {
        self.fingerprint(CATALOGUE, POLICY, plan::EXTRA, plan::MAPPING)
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub documents: Versions,
    pub tests: Versions,
    pub implementation: String,
    pub metadata: String,
    pub policy: String,
    // Empty fields are omitted so original 73-case captures keep their run IDs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: Versions,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requested: Vec<String>,
    // Keep the raw versions of files whose trailing blank lines were normalized.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub originals: Versions,
    // This inventory is the desired configuration, not an execution trace.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub routes: Routes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<Guard>,
}

impl Inputs {
    pub(crate) fn raw_version(&self, path: &str) -> Option<&String> {
        self.originals
            .get(path)
            .or_else(|| self.documents.get(path))
    }
}

impl Basis {
    pub fn run(&self, label: &str) -> Result<String> {
        if label.is_empty() || label.len() > 128 {
            return Err("expected a run label of 1..128 bytes".into());
        }
        // Hash sorted, path-keyed material, independent of the graph's local IDs.
        Ok(format!("{label}@{}", self.binding(&self.inputs)?))
    }

    fn binding(&self, inputs: &Inputs) -> Result<String> {
        let (_, links) = self.index.resolve(&inputs.documents)?;
        Ok(digest(&serde_json::to_vec(&(inputs, links))?))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Basis {
    pub inputs: Inputs,
    pub index: Index,
}

impl Basis {
    fn validate<'a>(&'a self, selection: &Selection) -> Result<wire::References<'a>> {
        let inputs = &self.inputs;
        selection.check_scope(inputs)?;
        if inputs.policy != selection.policy_id()
            || !selection
                .test_sources()
                .into_iter()
                .eq(inputs.tests.keys().map(String::as_str))
            || !inputs
                .documents
                .values()
                .chain(inputs.tests.values())
                .all(|v| valid_digest(v))
            || !valid_digest(&inputs.implementation)
            || !valid_digest(&inputs.metadata)
        {
            return Err("unknown policy, mismatched test inventory or invalid fingerprint".into());
        }
        Ok(self.index.resolve(&inputs.documents)?.0)
    }
    pub fn check(&self, selection: &Selection) -> Result<()> {
        self.validate(selection).map(|_| ())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub basis: Basis,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<Receipt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<Receipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub routes: BTreeMap<String, RouteReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<Receipt>,
}

impl Capture {
    pub fn check(&self, label: &str, selection: &Selection) -> Result<()> {
        self.basis.check(selection)?;
        let cases = self.observations(label, selection)?;
        self.trace_rows(label, &cases)?;
        self.store_observation(label, selection)?;
        self.route_observations(label)?;
        Ok(())
    }
    fn observations<'a>(
        &'a self,
        label: &str,
        selection: &Selection,
    ) -> Result<BTreeMap<String, &'a str>> {
        let run = self.basis.run(label)?;
        let scope = &self.basis.inputs.requested;
        if selection.includes_store()
            && !scope.is_empty()
            && !scope.iter().any(|id| selection.cases.contains_key(id))
        {
            if self.receipt.is_some() {
                return Err("unexpected tests on a consumer-only run".into());
            }
            return Ok(BTreeMap::new());
        }
        let rows = self
            .receipt
            .as_ref()
            .ok_or("missing test receipt")?
            .results(&run, &selection.cases)?;
        if selection.extension.is_some()
            && (scope.is_empty() || rows.keys().any(|id| scope.binary_search(id).is_err()))
        {
            return Err("empty selection or observation outside the declared run".into());
        }
        Ok(rows)
    }
}

// Derived structs otherwise also accept positional arrays. Never interpret
// untrusted shapes as named envelopes by position.
fn named_basis(doc: &Value) -> bool {
    doc.is_object()
        && doc["index"].is_object()
        && doc["inputs"].is_object()
        && routes::named_routes(&doc["inputs"])
        && guard::named_guard(&doc["inputs"])
}

pub fn read_capture(input: impl Read) -> Result<Capture> {
    let data: Value = read_json(input, LIMIT)?;
    if !data.is_object()
        || !named_basis(&data["basis"])
        || !routes::named_routes(&data)
        || ["receipt", "store", "trace"]
            .iter()
            .any(|k| data.get(k).is_some_and(|v| !v.is_object()))
    {
        return Err("expected a capture with named materials and receipts".into());
    }
    Ok(serde_json::from_value(data).map_err(meros_proto::JsonError::Decode)?)
}

pub fn read_current(input: impl Read) -> Result<Basis> {
    let data: Value = read_json(input, LIMIT)?;
    if !named_basis(&data) {
        return Err("expected a current index and input versions".into());
    }
    Ok(serde_json::from_value(data).map_err(meros_proto::JsonError::Decode)?)
}
