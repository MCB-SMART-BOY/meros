//! The two selections share test identities. Reuse is explicit and one-way.
use crate::{
    CONSUMER, DYNAMIC, Inputs, LIMIT, Result, STORE, Selection, Versions, digest, read_json,
    valid_digest,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const EXTRA: &[u8] = include_bytes!("../../meros-evidence/cases-extra.json");
pub(crate) const MAPPING: &[u8] = include_bytes!("../plan76.json");

// Hash these directories separately. Unclassified build inputs stay global.
pub const COMPONENTS: [(&str, &str); 5] = [
    (
        "meros-codec-csr",
        "crates/implementations/meros-codec-csr/src/",
    ),
    (
        "meros-derivation-transitive",
        "crates/implementations/meros-derivation-transitive/src/",
    ),
    (
        "meros-query-indexed",
        "crates/implementations/meros-query-indexed/src/",
    ),
    (
        "meros-store-memory",
        "crates/implementations/meros-store-memory/src/",
    ),
    ("xtask", "xtask/src/"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Extension {
    reviewed: Versions,
    assignments: BTreeMap<String, Vec<String>>,
    pub targets: BTreeMap<String, Vec<String>>,
    revisions: Vec<Revision>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    path: String,
    from: String,
    to: String,
    retained: Vec<String>,
}

impl Selection {
    pub fn extended() -> Result<Self> {
        let mut selection = Self::load()?;
        let extra: BTreeMap<String, crate::Case> = read_json(EXTRA, LIMIT)?;
        let ext: Extension = read_json(MAPPING, LIMIT)?;
        if extra.len() != 3
            || ext
                .reviewed
                .keys()
                .any(|k| selection.policy.reviewed.contains_key(k))
        {
            return Err("extension must preserve the original plan".into());
        }
        selection.cases.extend(extra);
        selection.policy.reviewed.extend(ext.reviewed.clone());
        let mut additions = ext.assignments.clone();
        for rule in &mut selection.policy.obligations {
            if rule.cases.is_empty() {
                rule.cases = additions.remove(&rule.id).ok_or("unassigned obligation")?;
                if rule.cases.is_empty() {
                    return Err("empty extension assignment".into());
                }
            }
        }
        let targets: BTreeSet<_> = selection.cases.values().map(|k| &k[1]).collect();
        if !additions.is_empty()
            || !targets.into_iter().eq(ext.targets.keys())
            || ext.targets.values().any(|deps| {
                deps.is_empty()
                    || deps
                        .iter()
                        .any(|d| !COMPONENTS.iter().any(|(name, _)| d == name))
            })
        {
            return Err("invalid implementation dependencies or extension assignments".into());
        }
        for r in &ext.revisions {
            if !valid_digest(&r.from)
                || selection.policy.reviewed.get(&r.path) != Some(&r.to)
                || r.retained.iter().any(|id| {
                    !selection
                        .policy
                        .obligations
                        .iter()
                        .any(|rule| &rule.id == id && rule.specs().any(|path| path == &r.path))
                })
            {
                return Err("invalid reviewed revision".into());
            }
        }
        selection.extension = Some(ext);
        selection.validate(76)
    }

    pub fn extended_plan(&self) -> bool {
        self.extension.is_some()
    }

    /// Accept extra empty lines at EOF only. Preserve indentation and prose.
    pub fn document_text<'a>(&self, path: &str, mut bytes: &'a [u8]) -> &'a [u8] {
        if self.extended_plan() && path.starts_with("specs/") {
            while bytes.ends_with(b"\n\n") {
                bytes = &bytes[..bytes.len() - 1];
            }
        }
        bytes
    }

    pub fn requested(&self, base: bool, subset: Option<&str>) -> Result<Vec<String>> {
        let mut ids: Vec<_> = match subset {
            Some(csv) => csv.split(',').map(str::to_owned).collect(),
            None => self
                .cases
                .keys()
                .take(if base { 73 } else { 76 })
                .cloned()
                .collect(),
        };
        if self.includes_store() && !base && subset.is_none() {
            ids.push(STORE.to_owned());
        }
        ids.sort();
        if !self.extended_plan() || (base && subset.is_some()) || !self.valid_scope(&ids) {
            return Err("unknown, repeated or invalid selection".into());
        }
        Ok(ids)
    }

    fn valid_scope(&self, ids: &[String]) -> bool {
        ids.windows(2).all(|w| w[0] < w[1])
            && ids.iter().all(|id| {
                self.cases.contains_key(id)
                    || self.includes_store() && id == STORE
                    || self.includes_routes() && crate::routes::CALLERS.contains(&id.as_str())
                    || self.guarded && crate::guard::caller_name(id)
            })
    }

    pub(crate) fn check_scope(&self, inputs: &Inputs) -> Result<()> {
        self.check_routes(inputs)?;
        if !self.extended_plan() {
            if !inputs.components.is_empty()
                || !inputs.requested.is_empty()
                || !inputs.originals.is_empty()
            {
                return Err("unexpected versioned scope on original plan".into());
            }
        } else if !self.valid_scope(&inputs.requested)
            || inputs.originals.iter().any(|(path, id)| {
                !path.starts_with("specs/")
                    || !valid_digest(id)
                    || inputs.documents.get(path).is_none_or(|v| v == id)
            })
            || !self
                .component_names()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .eq(inputs.components.keys().map(String::as_str))
            || !inputs.components.values().all(|v| valid_digest(v))
        {
            return Err("invalid selected IDs or component inventory".into());
        }
        Ok(())
    }

    pub fn component_names(&self) -> impl Iterator<Item = &'static str> {
        COMPONENTS
            .into_iter()
            .map(|(name, _)| name)
            .chain(
                [DYNAMIC, CONSUMER]
                    .into_iter()
                    .filter(|_| self.includes_store()),
            )
            .chain(
                crate::routes::EXTRA_COMPONENTS
                    .into_iter()
                    .filter(|_| self.includes_routes()),
            )
    }

    pub fn fingerprint(
        &self,
        catalogue: &[u8],
        policy: &[u8],
        extra: &[u8],
        mapping: &[u8],
    ) -> String {
        let mut parts = vec![digest(catalogue), digest(policy)];
        if self.extended_plan() {
            parts.extend([digest(extra), digest(mapping)]);
        }
        if self.includes_store() {
            parts.push(digest(crate::store::PLAN));
        }
        if self.guarded {
            parts.push(digest(crate::guard::CONTRACT.as_bytes()));
        } else if self.includes_routes() {
            parts.push(digest(crate::routes::POLICY));
        }
        digest(parts.join(":").as_bytes())
    }

    pub(crate) fn retained(&self, rule: &str, path: &str, old: &Inputs, current: &Inputs) -> bool {
        let Some(from) = old.documents.get(path) else {
            return false;
        };
        if current.documents.get(path) == Some(from) {
            return true;
        }
        self.extension.as_ref().is_some_and(|ext| {
            ext.revisions.iter().any(|r| {
                path == r.path
                    && from == &r.from
                    && current.documents.get(path) == Some(&r.to)
                    && r.retained.iter().any(|id| id == rule)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    #[test]
    fn reviewed_files_match_the_checkout() -> Result<()> {
        let plan = Selection::extended()?;
        let root = Path::new("../..");
        for (path, expected) in &plan.policy.reviewed {
            let raw = fs::read(root.join(path))?;
            assert_eq!(
                &digest(plan.document_text(path, &raw)),
                expected,
                "review assertions before changing the pin for {path}"
            );
        }
        Ok(())
    }
}
