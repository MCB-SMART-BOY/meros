//! Reference calculations use Cargo's own dependency lists for reachability
//! and one row per dep_kind for edge comparison. No application or Meros API.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub type Labels = BTreeSet<String>;

#[derive(Clone, Ord, PartialOrd, Eq, PartialEq, Debug, Serialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub alias: String,
    pub target: String,
}

pub struct Graph {
    pub packages: Labels,
    pub edges: Vec<Edge>,
    links: Vec<(String, String)>,
}

pub fn text(v: &Value) -> &str {
    v.as_str().expect("string field")
}

pub fn array(v: &Value) -> &[Value] {
    v.as_array().expect("array field")
}

impl Graph {
    pub fn cargo(data: &Value) -> Self {
        let packages = array(&data["packages"]);
        let labels: BTreeMap<_, _> = packages
            .iter()
            .map(|p| {
                (
                    text(&p["id"]),
                    format!("{}@{}", text(&p["name"]), text(&p["version"])),
                )
            })
            .collect();
        assert_eq!(packages.len(), labels.len());
        let packages: Labels = labels.values().cloned().collect();
        assert_eq!(packages.len(), labels.len(), "ambiguous sample");
        let mut links = Vec::new();
        let mut edges = Vec::new();
        for n in array(&data["resolve"]["nodes"]) {
            let from = &labels[text(&n["id"])];
            for dep in array(&n["dependencies"]) {
                links.push((from.clone(), labels[text(dep)].clone()));
            }
            for dep in array(&n["deps"]) {
                for usage in array(&dep["dep_kinds"]) {
                    edges.push(Edge {
                        from: from.clone(),
                        to: labels[text(&dep["pkg"])].clone(),
                        kind: usage["kind"].as_str().unwrap_or("normal").into(),
                        alias: text(&dep["name"]).into(),
                        target: usage["target"].as_str().unwrap_or("*").into(),
                    });
                }
            }
        }
        edges.sort();
        Self {
            packages,
            edges,
            links,
        }
    }

    pub fn reach(&self, mut found: Labels, reverse: bool) -> Labels {
        loop {
            let n = found.len();
            for (a, b) in &self.links {
                let (start, end) = if reverse { (b, a) } else { (a, b) };
                if found.contains(start) {
                    found.insert(end.clone());
                }
            }
            if found.len() == n {
                return found;
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Delivery {
    Graph {
        wire: String,
        contract: String,
        records: Vec<RawRow>,
    },
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum RawRow {
    Named {
        id: String,
        kind: String,
        name: String,
    },
    Relation {
        id: String,
        kind: String,
        roles: Roles,
    },
}

#[derive(PartialEq, Debug)]
pub enum Row {
    Named(String, String),
    Relation(String, Roles),
}

#[derive(Deserialize, PartialEq, Debug)]
#[serde(untagged, deny_unknown_fields)]
pub enum Roles {
    Root {
        root: String,
    },
    Edge {
        from: String,
        to: String,
        alias: String,
        target: String,
    },
}

pub struct Observed {
    pub mode: String,
    pub packages: BTreeMap<String, String>,
    pub root: Option<String>,
    pub edges: Vec<Edge>,
    pub rows: BTreeMap<String, Row>,
}

impl Observed {
    pub fn read(bytes: &[u8]) -> Result<Self, &'static str> {
        let Delivery::Graph {
            wire,
            contract,
            records,
        } = serde_json::from_slice(bytes).map_err(|_| "invalid delivery structure")?;
        let mode = match contract.as_str() {
            "cargo-impact-map/snapshot/1" => "snapshot",
            "cargo-impact-map/deps/1" => "deps",
            "cargo-impact-map/impact/1" => "impact",
            _ => return Err("unknown delivery contract"),
        };
        if wire != "meros-trial/1" || records.len() > 100_000 + usize::from(mode != "snapshot") {
            return Err("unexpected wire or too many records");
        }
        let mut rows = BTreeMap::new();
        let mut packages = BTreeMap::new();
        let mut labels = BTreeSet::new();
        let mut used = BTreeSet::new();
        let mut edges = vec![];
        let mut root = None;
        for record in records {
            let (id, row) = match record {
                RawRow::Named { id, kind, name } => {
                    if name.is_empty() || name.chars().any(char::is_control) {
                        return Err("invalid label");
                    }
                    match kind.as_str() {
                        "package" => {
                            let (p, v) = name.split_once('@').ok_or("missing version")?;
                            if p.is_empty() || p.starts_with('#') || v.is_empty() || v.contains('@')
                            {
                                return Err("invalid package label");
                            }
                            packages.insert(id.clone(), name.clone());
                        }
                        "alias" | "target" => {
                            labels.insert(id.clone());
                        }
                        _ => return Err("unknown named kind"),
                    }
                    (id, Row::Named(kind, name))
                }
                RawRow::Relation { id, kind, roles } => (id, Row::Relation(kind, roles)),
            };
            if !(1..=32).contains(&id.len())
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                || rows.insert(id, row).is_some()
            {
                return Err("invalid or duplicate ID");
            }
        }
        let lookup = |key: &str, kind: &str| match rows.get(key) {
            Some(Row::Named(k, name)) if k == kind => Ok(name.clone()),
            _ => Err("missing or mistyped role target"),
        };
        for row in rows.values() {
            let Row::Relation(kind, roles) = row else {
                continue;
            };
            match (kind.as_str(), roles) {
                ("selection", Roles::Root { root: id }) if root.is_none() => {
                    lookup(id, "package")?;
                    root = Some(id.clone());
                }
                (
                    "normal" | "dev" | "build",
                    Roles::Edge {
                        from,
                        to,
                        alias,
                        target,
                    },
                ) => {
                    used.extend([alias.clone(), target.clone()]);
                    edges.push(Edge {
                        from: lookup(from, "package")?,
                        to: lookup(to, "package")?,
                        kind: kind.clone(),
                        alias: lookup(alias, "alias")?,
                        target: lookup(target, "target")?,
                    });
                }
                _ => return Err("invalid relation"),
            }
        }
        if packages.is_empty() || labels != used || root.is_some() != (mode != "snapshot") {
            return Err("invalid package, label or selection set");
        }
        edges.sort();
        rows.retain(|_, r| !matches!(r, Row::Relation(_, Roles::Root { .. })));
        Ok(Self {
            mode: mode.into(),
            packages,
            root,
            edges,
            rows,
        })
    }

    pub fn summary(&self) -> Value {
        json!({"mode":self.mode,"root":self.root,"packages":self.packages,"dependencies":self.edges.len()})
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_non_object_or_malformed_deliveries() {
        let valid = br#"{"wire":"meros-trial/1","contract":"cargo-impact-map/snapshot/1","records":[{"id":"p","kind":"package","name":"tool@1"}]}"#;
        assert!(Observed::read(valid).is_ok());
        let mut data: Value = serde_json::from_slice(valid).unwrap();
        let array = json!([data["wire"], data["contract"], data["records"]]);
        assert!(Observed::read(&serde_json::to_vec(&array).unwrap()).is_err());
        for bad in [
            json!(["p", "package", "tool@1"]),
            json!({"id":"p","kind":"package","name":"tool@1","roles":null}),
            json!({"id":"p","kind":"package","name":"tool@"}),
            json!({"id":"p","kind":"package","name":"tool\n@1"}),
        ] {
            data["records"][0] = bad;
            assert!(
                Observed::read(&serde_json::to_vec(&data).unwrap()).is_err(),
                "{data}"
            );
        }
        let sample = include_str!("../getrandom-impact.json");
        assert!(Observed::read(sample.as_bytes()).is_ok());
        let repeated = sample.replacen("\"from\":", "\"from\":\"other\",\"from\":", 1);
        assert!(Observed::read(repeated.as_bytes()).is_err());
        let broken = sample.replacen("\"root\":\"", "\"root\":\"other", 1);
        assert!(Observed::read(broken.as_bytes()).is_err());
    }
}
