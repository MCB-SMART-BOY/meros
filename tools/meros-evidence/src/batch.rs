//! A checkpoint selects whole attempts. Arrival order never changes that choice.

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    version: String,
    current: String,
    runs: BTreeMap<String, String>,
    batches: BTreeMap<String, Vec<String>>,
    issued: Vec<Issue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Issue {
    id: String,
    run: String,
    batch: String,
    seq: u32,
    build: String,
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

type Cases<'a> = BTreeSet<&'a str>;

struct Batch<'a> {
    cases: Cases<'a>,
    // Every issued attempt lists every case once, even with no events.
    min_bytes: usize,
}

#[derive(Debug, PartialEq, Eq)]
enum EventIssue {
    Attempt,
    Unknown,
    Binding,
    Case,
    Status,
    ResultConflict,
    EndCount,
    EndState,
    EndConflict,
    Kind,
    Overflow,
}

#[derive(Debug, PartialEq, Eq)]
struct RejectedEvent {
    index: usize,
    reason: EventIssue,
}

impl std::error::Error for RejectedEvent {}

impl std::fmt::Display for RejectedEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let detail = match self.reason {
            EventIssue::Attempt => "missing attempt ID",
            EventIssue::Unknown => "unknown attempt",
            EventIssue::Binding => "invalid event fields, snapshot or build",
            EventIssue::Case => "case outside attempt batch",
            EventIssue::Status => "invalid result status",
            EventIssue::ResultConflict => "conflicting result",
            EventIssue::EndCount => "invalid end count",
            EventIssue::EndState => "invalid end state or count",
            EventIssue::EndConflict => "conflicting end",
            EventIssue::Kind => "invalid event kind",
            EventIssue::Overflow => "more distinct results than declared",
        };
        write!(f, "event {}: {detail}", self.index + 1)
    }
}

struct Attempt<'a> {
    issue: &'a Issue,
    batch: Rc<Batch<'a>>,
    snapshot: &'a str,
    results: BTreeMap<&'a str, bool>,
    end: Option<(&'static str, usize)>,
}

impl<'a> Attempt<'a> {
    // Both event shapes have exactly six required fields. The caller has
    // matched "attempt"; check each remaining one before accepting a slot.
    fn receive(&mut self, event: &'a Value) -> Result<bool, EventIssue> {
        let cases = &self.batch.cases;
        if event.as_object().is_none_or(|row| row.len() != 6)
            || event["snapshot"] != self.snapshot
            || event["build"] != self.issue.build
        {
            return Err(EventIssue::Binding);
        }
        let duplicate = match event["kind"].as_str() {
            Some("result") => {
                let case = event["case"]
                    .as_str()
                    .filter(|c| cases.contains(c))
                    .ok_or(EventIssue::Case)?;
                let pass = match event["status"].as_str() {
                    Some("pass") => true,
                    Some("fail") => false,
                    _ => return Err(EventIssue::Status),
                };
                match self.results.insert(case, pass) {
                    Some(old) if old != pass => return Err(EventIssue::ResultConflict),
                    old => old.is_some(),
                }
            }
            Some("end") => {
                let count = event["count"]
                    .as_u64()
                    .filter(|&n| n <= 1_000_000)
                    .ok_or(EventIssue::EndCount)? as usize;
                let state = match event["state"].as_str() {
                    Some("finished") if count == cases.len() => "finished",
                    Some("aborted") if count <= cases.len() => "aborted",
                    _ => return Err(EventIssue::EndState),
                };
                match self.end.replace((state, count)) {
                    Some(old) if old != (state, count) => return Err(EventIssue::EndConflict),
                    old => old.is_some(),
                }
            }
            _ => return Err(EventIssue::Kind),
        };
        if self.end.is_some_and(|(_, n)| self.results.len() > n) {
            return Err(EventIssue::Overflow);
        }
        Ok(duplicate)
    }

    fn state(&self) -> &'static str {
        match self.end {
            None => "open",
            Some((_, n)) if self.results.len() < n => "partial",
            Some((state, _)) => state,
        }
    }
}

struct Schedule<'a> {
    all_cases: Cases<'a>,
    chosen: BTreeMap<&'a str, Option<&'a str>>,
    attempts: BTreeMap<&'a str, Attempt<'a>>,
}

fn schedule(cp: &Checkpoint) -> Result<Schedule<'_>, String> {
    if cp.version != "schedule/1" || !cp.runs.contains_key(&cp.current) || cp.batches.is_empty() {
        return Err("expected schedule/1 with a known current run and nonempty batches".into());
    }
    let mut snapshots = BTreeSet::new();
    for (run, snapshot) in &cp.runs {
        if !identifier(run) || !identifier(snapshot) || !snapshots.insert(snapshot) {
            return Err("invalid run or repeated snapshot".into());
        }
    }
    let mut batches = BTreeMap::new();
    let mut all_cases = Cases::new();
    for (batch, members) in &cp.batches {
        if !identifier(batch) || members.is_empty() {
            return Err("invalid batch".into());
        }
        let mut cases = Cases::new();
        for case in members {
            if !identifier(case) || !all_cases.insert(case) {
                return Err("invalid or repeated case in partition".into());
            }
            cases.insert(case);
        }
        let min_bytes = members.iter().map(|case| case.len() + 2).sum();
        batches.insert(batch.as_str(), Rc::new(Batch { cases, min_bytes }));
    }

    let mut budget = crate::LIMIT;
    let mut attempts = BTreeMap::new();
    let mut issued = BTreeMap::new();
    for issue in &cp.issued {
        let snapshot = cp.runs.get(&issue.run).ok_or("unknown issued run")?;
        let batch = batches.get(issue.batch.as_str()).ok_or("unknown batch")?;
        // Avoid expanding a small checkpoint into a quadratic history.
        budget = budget
            .checked_sub(batch.min_bytes)
            .ok_or("attempt history exceeds output limit")?;
        if !identifier(&issue.id)
            || !identifier(&issue.build)
            || !(1..=1_000_000).contains(&issue.seq)
        {
            return Err("invalid attempt, build or sequence number".into());
        }
        let by_seq = issued
            .entry((&issue.run, &issue.batch))
            .or_insert_with(BTreeMap::new);
        if by_seq.insert(issue.seq, issue.id.as_str()).is_some() {
            return Err("repeated sequence number".into());
        }
        let record = Attempt {
            issue,
            batch: Rc::clone(batch),
            snapshot,
            results: BTreeMap::new(),
            end: None,
        };
        if attempts.insert(issue.id.as_str(), record).is_some() {
            return Err("repeated attempt ID".into());
        }
    }
    let mut chosen: BTreeMap<_, _> = batches.keys().map(|&batch| (batch, None)).collect();
    for ((run, batch), by_seq) in issued {
        // Unique positive numbers with maximum N must be exactly 1..=N.
        if let Some((seq, latest)) = by_seq.last_key_value() {
            if *seq as usize != by_seq.len() {
                return Err("sequence gap".into());
            }
            if run == &cp.current {
                chosen.insert(batch.as_str(), Some(*latest));
            }
        }
    }
    Ok(Schedule {
        all_cases,
        chosen,
        attempts,
    })
}

pub(crate) fn reconcile(checkpoint: Value, events: Value) -> crate::Result<Value> {
    // Derived structs also accept positional arrays; this format requires names.
    if !checkpoint["issued"]
        .as_array()
        .is_some_and(|rows| rows.iter().all(Value::is_object))
    {
        return Err("expected checkpoint with an array of issued attempt objects".into());
    }
    let cp: Checkpoint =
        serde_json::from_value(checkpoint).map_err(meros_proto::JsonError::Decode)?;
    let mut plan = schedule(&cp)?;
    let mut duplicates = 0usize;
    let events = events.as_array().ok_or("expected an event array")?;
    for (index, event) in events.iter().enumerate() {
        let duplicate = event["attempt"]
            .as_str()
            .ok_or(EventIssue::Attempt)
            .and_then(|key| plan.attempts.get_mut(key).ok_or(EventIssue::Unknown))
            .and_then(|attempt| attempt.receive(event))
            .map_err(|reason| RejectedEvent { index, reason })?;
        duplicates += usize::from(duplicate);
    }

    let mut attempts = serde_json::Map::new();
    let mut history_complete = true;
    let mut passed = Cases::new();
    let mut failed = Cases::new();
    let mut pending = plan.all_cases;
    for (key, attempt) in plan.attempts {
        let batch = attempt.issue.batch.as_str();
        let selected = plan.chosen[batch] == Some(key);
        let role = if attempt.issue.run != cp.current {
            "historical"
        } else if selected {
            "selected"
        } else {
            "superseded"
        };
        let state = attempt.state();
        history_complete &= matches!(state, "finished" | "aborted");
        let end = attempt
            .end
            .map(|(state, count)| json!({ "state": state, "count": count }));
        let mut local_passed = Vec::new();
        let mut local_failed = Vec::new();
        let mut unseen = Vec::new();
        for &case in &attempt.batch.cases {
            match attempt.results.get(case) {
                Some(true) => local_passed.push(case),
                Some(false) => local_failed.push(case),
                None => unseen.push(case),
            }
        }
        if selected && state == "finished" {
            for case in &attempt.batch.cases {
                pending.remove(case);
            }
            passed.extend(local_passed.iter().copied());
            failed.extend(local_failed.iter().copied());
        }
        attempts.insert(
            key.to_owned(),
            json!({
                "role": role, "state": state, "end": end,
                "passed": local_passed, "failed": local_failed, "unseen": unseen
            }),
        );
    }
    let complete = pending.is_empty();
    let mut report = json!({
        "duplicates": duplicates, "chosen": plan.chosen,
        "passed": passed, "failed": failed, "pending": pending,
        "history_complete": history_complete, "complete": complete,
        "success": complete && failed.is_empty()
    });
    report["attempts"] = Value::Object(attempts);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkpoint() -> Value {
        json!({
            "version":"schedule/1", "current":"run", "runs":{"run":"S", "old":"T"},
            "batches":{"only":["z","B"]},
            "issued":[
                {"id":"new","run":"run","batch":"only","seq":2,"build":"b"},
                {"id":"prior","run":"run","batch":"only","seq":1,"build":"b"},
                {"id":"old","run":"old","batch":"only","seq":1,"build":"b"}
            ]
        })
    }

    fn delivery() -> Value {
        json!([
            {"attempt":"new","snapshot":"S","build":"b","kind":"end","state":"finished","count":2},
            {"attempt":"new","snapshot":"S","build":"b","kind":"result","case":"z","status":"fail"},
            {"attempt":"new","snapshot":"S","build":"b","kind":"result","case":"B","status":"pass"}
        ])
    }

    #[test]
    fn selection_precedes_deliveries() -> crate::Result<()> {
        let mut events = delivery();
        for event in events.as_array_mut().unwrap() {
            event["attempt"] = json!("prior");
        }
        let report = reconcile(checkpoint(), events)?;
        assert_eq!(report["chosen"], json!({"only":"new"}));
        assert_eq!(report["attempts"]["new"]["state"], "open");
        assert_eq!(report["attempts"]["prior"]["role"], "superseded");
        assert_eq!(report["attempts"]["old"]["role"], "historical");
        assert_eq!(report["pending"], json!(["B", "z"]));
        Ok(())
    }

    #[test]
    fn delivery_order_and_duplicates_do_not_change_verdicts() -> crate::Result<()> {
        let e = delivery();
        let events = json!([e[0], e[1], e[0], e[1]]);
        let partial = reconcile(checkpoint(), events)?;
        assert_eq!(partial["duplicates"], 2);
        assert_eq!(partial["attempts"]["new"]["state"], "partial");
        assert_eq!(partial["attempts"]["new"]["failed"], json!(["z"]));
        assert_eq!(partial["pending"], json!(["B", "z"]));
        let result = reconcile(checkpoint(), e.clone())?;
        assert_eq!(result, reconcile(checkpoint(), json!([e[2], e[1], e[0]]))?);
        assert_eq!(result["complete"], true);
        assert_eq!(result["history_complete"], false);
        assert_eq!(result["success"], false);
        assert_eq!(result["failed"], json!(["z"]));
        Ok(())
    }

    #[test]
    fn aborted_even_with_all_results_stays_pending() -> crate::Result<()> {
        let mut e = delivery();
        e[0]["state"] = json!("aborted");
        let result = reconcile(checkpoint(), e.clone())?;
        assert_eq!(result["attempts"]["new"]["state"], "aborted");
        assert_eq!(result["pending"], json!(["B", "z"]));
        e[0]["count"] = json!(1);
        assert!(reconcile(checkpoint(), e.clone()).is_err());
        assert!(reconcile(checkpoint(), json!([e[2], e[1], e[0]])).is_err());
        Ok(())
    }

    #[test]
    fn reject_historical_conflict_and_invalid_sequence() {
        let mut event = delivery()[1].take();
        event["attempt"] = json!("old");
        event["snapshot"] = json!("T");
        let mut other = event.clone();
        other["status"] = json!("pass");
        assert_eq!(
            reconcile(checkpoint(), json!([event, other]))
                .unwrap_err()
                .downcast_ref::<RejectedEvent>(),
            Some(&RejectedEvent {
                index: 1,
                reason: EventIssue::ResultConflict
            })
        );
        for seq in [json!(0), json!(1), json!(3), json!(2.0), json!(true)] {
            let mut cp = checkpoint();
            cp["issued"][0]["seq"] = seq;
            assert!(reconcile(cp, json!([])).is_err());
        }
    }
    #[test]
    fn reject_positional_fields_and_extra_keys() {
        let mut cp = checkpoint();
        cp["issued"][0] = json!(["new", "run", "only", 2, "b"]);
        assert!(reconcile(cp, json!([])).is_err());
        let mut events = delivery();
        events[1]["state"] = json!("finished");
        assert!(reconcile(checkpoint(), events).is_err());
    }

    #[test]
    fn reject_untrusted_fields_without_repeating_them() {
        let mut cp = checkpoint();
        cp["private_key"] = json!("secret");
        let failure = reconcile(cp, json!([])).unwrap_err();
        assert!(failure.source().unwrap().is::<serde_json::Error>());
        assert!(!failure.to_string().contains("private_key"));
    }

    #[test]
    fn reject_oversized_history_before_enumerating_unseen_cases() {
        let mut cp = checkpoint();
        cp["batches"]["only"] = json!(["a".repeat(crate::LIMIT / 3 + 1)]);
        assert_eq!(
            reconcile(cp, json!([])).unwrap_err().to_string(),
            "attempt history exceeds output limit"
        );
    }
}
