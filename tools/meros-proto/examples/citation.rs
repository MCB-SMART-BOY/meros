//! One endpoint for the citation exercise. Domain roles stay here.
use meros_proto::{Delivery, Kind, Profile, read_json, write_json};
use std::io;
use std::process::ExitCode;

const LIMIT: usize = 65_536;
const PROFILE: Profile = Profile {
    contract: "urn:example:meros:citation-review:1",
    max_records: 128,
    kinds: &[
        ("document", Kind::Named),
        ("person", Kind::Named),
        (
            "citation",
            Kind::Relation(&[("source", "document"), ("target", "document")]),
        ),
        (
            "review",
            Kind::Relation(&[
                ("reviewer", "person"),
                ("subject", "citation"),
                ("report", "document"),
            ]),
        ),
    ],
};

fn run(action: &str, reader: impl io::Read, out: impl io::Write) -> io::Result<()> {
    let input: Delivery = read_json(reader, LIMIT)?;
    let view = input.validate(&PROFILE)?;
    match action {
        "filter" => {
            let selected = view.select(|r| r.kind() == "review");
            selected.validate(&PROFILE)?;
            write_json(out, &selected, LIMIT)
        }
        "read" => {
            let mut rows = Vec::new();
            for review in view.records().filter(|r| r.kind() == "review") {
                let citation = view.get(review.role("subject").unwrap()).unwrap();
                rows.push([
                    review.id(),
                    citation.id(),
                    citation.role("source").unwrap(),
                    citation.role("target").unwrap(),
                    review.role("reviewer").unwrap(),
                    review.role("report").unwrap(),
                ]);
            }
            write_json(out, &rows, LIMIT)
        }
        _ => Err(io::Error::other("usage: citation filter|read")),
    }
}

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [action] = args.as_slice() else {
        eprintln!("usage: citation filter|read");
        return ExitCode::FAILURE;
    };
    match run(action, io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &[u8] = include_bytes!("../../../docs/proposals/examples/citation-review.json");

    #[test]
    fn filter_preserves_the_reviewed_instance_and_all_its_reviews() {
        let mut filtered = Vec::new();
        run("filter", SAMPLE, &mut filtered).unwrap();
        let delivery: Delivery = read_json(filtered.as_slice(), LIMIT).unwrap();
        let ids: Vec<_> = delivery.records.iter().map(|r| r.id()).collect();
        assert_eq!(ids, ["A", "B", "E", "P", "r2", "v1", "v2"]);
        let mut rows = Vec::new();
        run("read", filtered.as_slice(), &mut rows).unwrap();
        assert_eq!(
            rows,
            br#"[["v1","r2","A","B","P","E"],["v2","r2","A","B","P","E"]]"#
        );
    }

    #[test]
    fn broken_unselected_reference_is_not_hidden() {
        let mut input: Delivery = read_json(SAMPLE, LIMIT).unwrap();
        // No reviews remain. Unused citations still have to resolve.
        input.records.retain(|r| r.kind() != "review");
        let mut output = Vec::new();
        let valid = serde_json::to_vec(&input).unwrap();
        run("filter", valid.as_slice(), &mut output).unwrap();
        assert!(
            read_json::<Delivery>(output.as_slice(), LIMIT)
                .unwrap()
                .records
                .is_empty()
        );
        input.records.retain(|r| r.id() != "B");
        let bad = serde_json::to_vec(&input).unwrap();
        output.clear();
        assert!(run("filter", bad.as_slice(), &mut output).is_err());
        assert!(output.is_empty());
    }
}
