//! Application-owned policy over two independent meros-proto deliveries.
mod audit;
mod wire;

pub use audit::compare;
use meros_proto::read_json;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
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
}

impl Selection {
    pub fn load() -> Result<Self> {
        let cases: BTreeMap<String, Case> = read_json(CATALOGUE, LIMIT)?;
        let policy: Policy = read_json(POLICY, LIMIT)?;
        let mut obligations = BTreeSet::new();
        let mut dependencies = BTreeSet::new();
        let mut assigned = BTreeSet::new();
        if cases.len() != 73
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
        Ok(Self { cases, policy })
    }

    pub fn test_sources(&self) -> BTreeSet<&str> {
        self.cases.values().map(|v| v[2].as_str()).collect()
    }

    pub fn policy_id(&self) -> String {
        digest(format!("{}:{}", digest(CATALOGUE), digest(POLICY)).as_bytes())
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub documents: Versions,
    pub tests: Versions,
    pub implementation: String,
    pub metadata: String,
    pub policy: String,
}

impl Basis {
    pub fn run(&self, label: &str) -> Result<String> {
        if label.is_empty() || label.len() > 128 {
            return Err("expected a run label of 1..128 bytes".into());
        }
        // Hash sorted, path-keyed material, independent of the graph's local IDs.
        let (_, links) = self.index.resolve(&self.inputs.documents)?;
        let canonical = serde_json::to_vec(&(&self.inputs, links))?;
        Ok(format!("{label}@{}", digest(&canonical)))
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
    pub receipt: Receipt,
}

impl Capture {
    pub fn check(&self, label: &str, selection: &Selection) -> Result<()> {
        self.basis.check(selection)?;
        self.receipt
            .results(&self.basis.run(label)?, &selection.cases)?;
        Ok(())
    }
}

// Derived structs otherwise also accept positional arrays. Never interpret
// untrusted shapes as named envelopes by position.
fn named_basis(doc: &Value) -> bool {
    doc.is_object() && doc["index"].is_object() && doc["inputs"].is_object()
}

pub fn read_capture(input: impl Read) -> Result<Capture> {
    let data: Value = read_json(input, LIMIT)?;
    if !data.is_object() || !named_basis(&data["basis"]) || !data["receipt"].is_object() {
        return Err("expected a capture with a named basis and receipt".into());
    }
    Ok(serde_json::from_value(data)?)
}

pub fn read_current(input: impl Read) -> Result<Basis> {
    let data: Value = read_json(input, LIMIT)?;
    if !named_basis(&data) {
        return Err("expected a current index and input versions".into());
    }
    Ok(serde_json::from_value(data)?)
}
