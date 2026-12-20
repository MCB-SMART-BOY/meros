//! Compare three blind admissions with an independent direct execution.
//! Neither the case generator nor the control tells the planner the history.
use super::{Path, Trial, build, field};
use std::path::PathBuf;

const SEEDS: [usize; 8] = [3, 15, 28, 71, 109, 194, 530, 997];
const ROUNDS: usize = 16;

fn firmware(bytes: usize) -> PathBuf {
    let (mut cmd, elf) = build::cargo(bytes, &format!("endurance/{bytes}"), "build", "endurance");
    assert!(cmd.status().expect("build endurance firmware").success());
    elf
}

fn header(log: &str, t: Trial) -> impl Iterator<Item = &str> {
    let mut lines = log.lines();
    assert_eq!(lines.next().unwrap(), format!("INIT budget={}", t.bytes));
    assert_eq!(
        lines.next().unwrap(),
        "from=1 to=2 edge=3 direct=true indexed_count=1"
    );
    assert_eq!(
        lines.next().unwrap(),
        format!(
            "CASE index={} policy={} fault={}",
            t.index, t.policy, t.fault
        )
    );
    assert_eq!(lines.next().unwrap(), "CLOCK delta=65");
    lines
}

fn finish(line: &str, bytes: usize, code: i32, denied: usize) {
    assert_eq!(field(line, "budget"), bytes);
    assert_eq!(field(line, "denied"), denied);
    assert!(
        field(line, "peak") <= field(line, "peak_occupied")
            && field(line, "peak_occupied") <= bytes
    );
    if code == 0 {
        assert!(line.starts_with("PASS "));
        assert_eq!(field(line, "live"), 0);
        assert_eq!(field(line, "occupied"), 0);
        assert_eq!(field(line, "allocated"), field(line, "freed"));
    } else {
        assert_eq!(code, 1);
        assert!(line.starts_with("ABORT "));
    }
}

// Independent slot model. Gaps are separated by one inaccessible slot.
// A log expansion frees its predecessor only after placing the new log.
fn simulate(
    gaps: &[usize],
    width: usize,
    batch: usize,
    phases: usize,
) -> Result<(usize, usize), &'static str> {
    let mut empty = vec![];
    for &gap in gaps {
        assert!(gap > 0 && gap.is_multiple_of(16));
        empty.extend(std::iter::repeat_n(0, gap / 16));
        empty.push(usize::MAX);
    }
    let mut touched = vec![false; empty.len()];
    for first in (1..=7).filter(|i| phases & (1 << (i - 1)) != 0) {
        let mut slots = empty.clone();
        let mut log = None;
        let mut order = vec![24, 480];
        for i in 1..=batch + 1 {
            if i == batch + 1 {
                order.extend([48, 456]);
            } else {
                order.extend([width, 40]);
                if matches!(i, 4 | 8 | 16) {
                    order.push(240 * i);
                }
            }
            if i % 7 == first % 7 {
                order.push(632);
            }
        }
        for (i, bytes) in order.into_iter().enumerate() {
            let blocks = bytes.div_ceil(16);
            let start = slots
                .windows(blocks)
                .position(|s| s.iter().all(|&v| v == 0))
                .ok_or_else(|| {
                    if slots.iter().filter(|&&v| v == 0).count() < blocks {
                        "Total"
                    } else {
                        "Fragmented"
                    }
                })?;
            slots[start..start + blocks].fill(i + 1);
            touched[start..start + blocks].fill(true);
            if matches!(bytes, 480 | 960 | 1920 | 3840)
                && let Some(previous) = log.replace(i + 1)
            {
                for id in &mut slots {
                    if *id == previous {
                        *id = 0;
                    }
                }
            }
        }
    }
    let runs = touched.split(|&v| !v).map(|s| s.len() * 16);
    Ok((runs.clone().sum(), runs.max().unwrap()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Commit(usize),
    Reject,
    Abort,
    Rollback,
}
use Kind::*;

struct Sample {
    kind: Kind,
    history: usize,
    gaps: Vec<usize>,
    instructions: usize,
}

fn check(t: Trial, code: i32, log: &str) -> Sample {
    let Trial {
        bytes,
        index,
        policy,
        fault,
        ..
    } = t;
    let mut lines = header(log, t).peekable();
    let (revision, history) = if fault == 0 {
        (22, 0)
    } else {
        let restored = lines.next().unwrap();
        assert!(restored.starts_with("RESTORED ") && field(restored, "next") == 32);
        let history = field(restored, "mask");
        assert!((1..=65535).contains(&history));
        (46, history)
    };
    let plan = lines.next().unwrap();
    let width = [64, 512][index / 12 % 2];
    let batch = [1, 4, 8, 16][index / 3 % 4];
    let layout = ["Open", "Compact", "Striped"][index % 3];
    let free = field(plan, "free");
    let largest = field(plan, "largest");
    let budget = 2048 + batch * (width + 512);
    assert_eq!(
        plan,
        format!(
            "PLAN nodes=18 width={width} batch={batch} layout={layout} free={free} largest={largest} budget={budget} revision={revision}"
        )
    );
    let mut gaps = vec![];
    while let Some(line) = lines.next_if(|l| l.starts_with("GAP ")) {
        gaps.push(field(line, "bytes"));
    }
    assert_eq!(gaps.iter().sum::<usize>(), free);
    assert_eq!(gaps.iter().max(), Some(&largest));
    let choice = lines.next().unwrap();
    assert!(choice.starts_with("CHOICE "));
    let footprint = field(choice, "footprint");
    assert!(free + footprint <= bytes);
    if layout == "Open" {
        assert_eq!(free + footprint, bytes);
    }
    let phases = match (policy, footprint) {
        (100, _) => 0,
        (101, _) => 64,
        (103, 6864) => 31,
        (103, 7504) => 112,
        _ => 127,
    };
    assert_eq!(field(choice, "phases"), phases);
    let expected = if phases == 0 {
        Ok((free, largest))
    } else {
        simulate(&gaps, width, batch, phases)
    };
    let decision = lines.next().unwrap();
    let instructions = field(decision, "ticks");
    assert!(instructions > 0);
    let kind = match expected {
        Err(reason) => {
            assert_eq!(
                decision,
                format!(
                    "REJECT reason={reason} ticks={instructions} retry={} next=32",
                    revision + 1
                )
            );
            Reject
        }
        Ok((reserved, run)) => {
            assert_eq!(
                decision,
                format!("ADMIT bytes={reserved} largest={run} ticks={instructions}")
            );
            let line = lines.next().unwrap();
            if line.starts_with("COMMIT ") {
                assert_eq!(field(line, "revision"), revision + 1);
                let mask = field(line, "mask");
                assert!((1..=127).contains(&mask));
                assert!(field(line, "ticks") > 0);
                if fault == 0 {
                    assert_ne!(mask & 64, 0);
                }
                if policy >= 102 {
                    assert_ne!(mask & phases, 0);
                }
                Commit(mask)
            } else if line.starts_with("ROLLED ") {
                assert_eq!(field(line, "revision"), revision);
                Rollback
            } else {
                assert!(line.starts_with("PANIC memory allocation of "));
                let limit = lines.next().unwrap();
                assert!(
                    limit.starts_with("LIMIT ")
                        && field(limit, "largest")
                            < line.split_whitespace().nth(4).unwrap().parse().unwrap()
                );
                Abort
            }
        }
    };
    assert_eq!(code, i32::from(kind == Abort));
    finish(
        lines.next().unwrap(),
        bytes,
        code,
        usize::from(matches!(kind, Abort | Rollback)),
    );
    assert!(lines.next().is_none());
    Sample {
        kind,
        gaps,
        history,
        instructions,
    }
}

fn persistent(elf: &Path, index: usize, policy: usize) {
    let t = Trial {
        bytes: 16384,
        index,
        policy,
        fault: ROUNDS,
        recovery: true,
    };
    let (code, log) = t.boot(elf, &[]);
    let mut lines = header(&log, t);
    let plan = lines.next().unwrap();
    assert_eq!(field(plan, "revision"), 6);
    assert_eq!(field(plan, "free"), 5264);
    let band = lines.next().unwrap();
    let capacity = [1040, 1520, 1568, 2048, 2112, 3072, 1520, 1568, 1616, 2048][policy - 110];
    assert_eq!(field(band, "bytes"), capacity);
    assert!(field(band, "ticks") > 0);
    let mut issued = 0;
    if policy == 116 {
        assert_eq!(code, 1);
        assert_eq!(
            lines.next().unwrap(),
            "PANIC memory allocation of 456 bytes failed"
        );
        assert!(lines.next().unwrap().starts_with("LIMIT "));
        let last = lines.next().unwrap();
        assert_eq!(field(last, "last_denied"), 456);
        finish(last, t.bytes, code, 1);
    } else {
        assert_eq!(code, 0);
        let mut failed = 0;
        for cycle in 0..ROUNDS {
            let line = lines.next().unwrap();
            assert!(line.starts_with("STEP "));
            let restore = match policy {
                110 | 111 => false,
                115 | 118 | 119 => true,
                _ => cycle == 0,
            };
            let id = match policy {
                110 | 111 | 114 | 115 => true,
                118 | 119 => cycle % 2 == 1,
                _ => false,
            };
            issued += usize::from(id);
            failed += 2 + 5 * usize::from(restore);
            let null = cycle + 1 - issued;
            let live = if policy < 112 { 0 } else { 1088 };
            for (key, value) in [
                ("cycle", cycle),
                ("restore", usize::from(restore)),
                ("live", live),
                ("failed", failed),
                ("served", failed - null),
                ("null", null),
                ("issued", issued),
                ("revision", 6),
            ] {
                assert_eq!(field(line, key), value);
            }
            assert!(field(line, "peak") <= capacity && field(line, "peak") >= live);
            for key in ["checked", "undo", "retry"] {
                assert!(field(line, key) > 0);
            }
        }
        assert_eq!(
            lines.next().unwrap(),
            format!("FINISH retry=7 next={}", 4 + issued)
        );
        finish(lines.next().unwrap(), t.bytes, code, ROUNDS - issued);
    }
    assert!(lines.next().is_none());
}

#[derive(Default)]
struct Counts {
    commits: usize,
    rejects: usize,
    aborts: usize,
    rollbacks: usize,
    conservative: usize,
    cost: usize,
}

pub(super) fn main() {
    let elf = firmware(65536);
    for index in (48..72).step_by(3) {
        let t = Trial {
            bytes: 65536,
            index,
            policy: 100,
            fault: 0,
            recovery: true,
        };
        let (code, log) = t.boot(&elf, &[]);
        assert!(matches!(check(t, code, &log).kind, Commit(_)));
    }
    let mut totals: [Counts; 4] = Default::default();
    for bytes in [16384, 24576, 32768] {
        let elf = firmware(bytes);
        if bytes == 16384 {
            for policy in 110..=119 {
                persistent(&elf, 4, policy);
                if !matches!(policy, 114 | 115) {
                    persistent(&elf, 5, policy);
                }
            }
        }
        for index in 48..72 {
            for fault in SEEDS {
                let mut reference = None;
                for (offset, total) in totals.iter_mut().enumerate() {
                    let t = Trial {
                        bytes,
                        index,
                        policy: 100 + offset,
                        fault,
                        recovery: true,
                    };
                    let (code, log) = t.boot(&elf, &[]);
                    let sample = check(t, code, &log);
                    let control = reference
                        .get_or_insert_with(|| (sample.history, sample.gaps.clone(), sample.kind));
                    assert_eq!((sample.history, &sample.gaps), (control.0, &control.1));
                    total.cost += sample.instructions;
                    if let Commit(mask) = sample.kind {
                        assert_eq!(control.2, Commit(mask));
                    }
                    match sample.kind {
                        Commit(_) => total.commits += 1,
                        Reject => {
                            total.rejects += 1;
                            total.conservative += usize::from(matches!(control.2, Commit(_)));
                        }
                        Abort => total.aborts += 1,
                        Rollback => total.rollbacks += 1,
                    }
                }
            }
        }
    }
    for (i, t) in totals.iter().enumerate() {
        println!(
            "SUMMARY policy={} commits={} rejects={} aborts={} rollbacks={} conservative={} instructions={}",
            100 + i,
            t.commits,
            t.rejects,
            t.aborts,
            t.rollbacks,
            t.conservative,
            t.cost
        );
        if i >= 2 {
            assert_eq!(t.aborts + t.rollbacks, 0);
        }
    }
    assert!(totals[1].aborts > 0);
    assert!(totals[3].commits >= totals[2].commits);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_split_can_exceed_a_fitting_single_trace() {
        assert_eq!(simulate(&[1136], 64, 1, 64), Ok((1136, 1136)));
        assert_eq!(simulate(&[1136], 64, 1, 127), Err("Total"));
        assert_eq!(simulate(&[1136], 64, 1, 112), Ok((1136, 1136)));
        assert_eq!(simulate(&[1136, 640], 64, 1, 127), Ok((1776, 1136)));
    }
}
