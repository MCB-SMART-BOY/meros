//! Shared encoding for the original Store workload and the route experiment.
use meros_core::{MerosError, ObjectId};
use meros_proto::{Delivery, Kind, Profile, Record};
use std::{collections::BTreeMap, io};

pub(super) const PROFILE: Profile = Profile {
    contract: "urn:example:meros:store-incoming:1",
    max_records: 4 * (64 + 512),
    kinds: &[
        ("target", Kind::Named),
        ("edges", Kind::Named),
        (
            "query",
            Kind::Relation(&[
                ("target", "target"),
                ("expected", "edges"),
                ("actual", "edges"),
            ]),
        ),
    ],
};

// Keep the original order and any duplicates, which are observable failures.
fn edge_list(ids: &[ObjectId]) -> String {
    if ids.is_empty() {
        return "-".into();
    }
    ids.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Default)]
pub(super) struct Incoming {
    records: Vec<Record>,
    lists: BTreeMap<String, String>,
    count: usize,
}

impl Incoming {
    fn intern(&mut self, list: String) -> String {
        let next = self.lists.len();
        self.lists
            .entry(list)
            .or_insert_with(|| format!("e{next}"))
            .clone()
    }

    pub(super) fn record(
        &mut self,
        nodes: usize,
        target: ObjectId,
        expected: &[ObjectId],
        actual: Result<Vec<ObjectId>, MerosError>,
    ) {
        let expected = self.intern(edge_list(expected));
        let actual = self.intern(match actual {
            Ok(ids) => edge_list(&ids),
            Err(_) => "error".into(),
        });
        let id = format!("t{}", self.count);
        self.records.push(Record::Named {
            id: id.clone(),
            kind: "target".into(),
            name: format!("{nodes}/{target}"),
        });
        self.records.push(Record::Relation {
            id: format!("q{}", self.count),
            kind: "query".into(),
            roles: BTreeMap::from([
                ("target".into(), id),
                ("expected".into(), expected),
                ("actual".into(), actual),
            ]),
        });
        self.count += 1;
    }

    pub(super) fn finish(mut self) -> io::Result<(usize, Delivery)> {
        self.records
            .extend(self.lists.into_iter().map(|(name, id)| Record::Named {
                id,
                kind: "edges".into(),
                name,
            }));
        let graph = Delivery::new(&PROFILE, self.records);
        graph.validate(&PROFILE)?;
        Ok((self.count, graph))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_and_duplicate_edges_survive_encoding() {
        let ids = [66, 65, 65].map(|raw| ObjectId::from_raw(raw).unwrap());
        assert_eq!(edge_list(&ids), "66,65,65");
    }
}
