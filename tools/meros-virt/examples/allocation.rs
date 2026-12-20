//! Run each matrix case and each fault in an independent QEMU process.
//! Check admission from the measured free space and each fault against the
//! successful probe's actual sequence of allocator calls.
#[path = "runner/build.rs"]
mod build;
#[path = "allocation/endurance.rs"]
mod endurance;
#[path = "allocation/joint.rs"]
mod joint;
#[path = "allocation/planned.rs"]
mod planned;

use std::{path::Path, process::Command};

const CONTROL: usize = u16::MAX as usize;
const POLICIES: [&str; 3] = ["direct", "contiguous", "segmented"];

#[derive(Clone, Copy, Debug)]
struct Trial {
    bytes: usize,
    index: usize,
    policy: usize,
    fault: usize,
    recovery: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Commit,
    Total,
    Fragmented,
    Abort,
    Rollback,
}
use Outcome::*;

struct Observation {
    space: (usize, usize),
    outcome: Outcome,
    attempts: usize,
    stages: Vec<(String, usize)>,
}

fn field(line: &str, key: &str) -> usize {
    let prefix = format!("{key}=");
    line.split_whitespace()
        .find_map(|token| token.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("missing {key} in {line}"))
        .parse()
        .expect("integer field")
}

impl Trial {
    fn launch(self, elf: &Path, control: Option<&Observation>) -> Observation {
        let (code, log) = self.boot(elf, &[]);
        self.check(code, &log, control)
    }

    fn boot(self, elf: &Path, data: &[u64]) -> (i32, String) {
        let word = self.index | (self.policy << 8) | (self.fault << 16);
        let output = Command::new("timeout")
            .args([
                "15s",
                "qemu-system-riscv64",
                "-machine",
                "virt",
                "-smp",
                "1",
                "-m",
                "128M",
                "-bios",
                "none",
                "-display",
                "none",
                "-serial",
                "stdio",
                "-monitor",
                "none",
                "-nic",
                "none",
                "-no-reboot",
                "-kernel",
            ])
            .arg(elf)
            .args(
                (self.policy >= 100)
                    .then_some(["-icount", "shift=0,sleep=off"])
                    .into_iter()
                    .flatten(),
            )
            .arg("-device")
            .arg(format!("loader,addr=0x80100000,data={word},data-len=4"))
            .args(data.iter().enumerate().flat_map(|(i, value)| {
                [
                    "-device".to_owned(),
                    format!(
                        "loader,addr={},data={value},data-len=8",
                        0x8010_0008_u64 + 8 * i as u64
                    ),
                ]
            }))
            .output()
            .expect("start QEMU");
        let log = String::from_utf8(output.stdout).expect("UART");
        print!("{log}");
        if !output.stderr.is_empty() {
            eprintln!("{}", String::from_utf8_lossy(&output.stderr));
        }
        let code = output.status.code().expect("QEMU exit code");
        println!("EXIT code={code}");
        (code, log)
    }

    fn check(self, code: i32, log: &str, control: Option<&Observation>) -> Observation {
        let Self {
            bytes,
            index,
            policy,
            fault,
            recovery,
        } = self;
        let mut lines = log.lines().peekable();
        assert_eq!(lines.next().unwrap(), format!("INIT budget={bytes}"));
        assert_eq!(
            lines.next().unwrap(),
            "from=1 to=2 edge=3 direct=true indexed_count=1"
        );
        assert_eq!(
            lines.next().unwrap(),
            format!("CASE index={index} policy={policy} fault={fault}")
        );
        let nodes = [2, 10, 18][index / 24];
        let width = [64, 512][index / 12 % 2];
        let batch = [1, 4, 8, 16][index / 3 % 4];
        let layout = ["Open", "Compact", "Striped"][index % 3];
        let budget = 2048 + batch * (width + 512);
        let revision = nodes + 4;
        let plan = lines.next().unwrap();
        let free = field(plan, "free");
        let largest = field(plan, "largest");
        assert_eq!(
            plan,
            format!(
                "PLAN nodes={nodes} width={width} batch={batch} layout={layout} free={free} largest={largest} budget={budget} revision={revision}"
            )
        );
        assert!(1024 <= largest && largest <= free && free < bytes);
        assert_eq!(largest, if layout == "Striped" { 1024 } else { free });
        let mut seen = Observation {
            space: (free, largest),
            outcome: Commit,
            attempts: 0,
            stages: Vec::new(),
        };
        let refusal = if policy != 0 && free < budget {
            Some(Total)
        } else if policy == 1 && largest < budget {
            Some(Fragmented)
        } else {
            None
        };
        let mut denied_size = 0;
        if let Some(reason) = refusal {
            assert_eq!(fault, 0);
            assert_eq!(
                lines.next().unwrap(),
                format!(
                    "REJECT reason={reason:?} revision={revision} retry={} next={}",
                    revision + 1,
                    nodes + 2
                )
            );
            seen.outcome = reason;
        } else {
            let begin = lines.next().unwrap();
            let start = field(begin, "allocated");
            let segments = match policy {
                0 => 0,
                2 if layout == "Striped" => budget.div_ceil(1024),
                _ => 1,
            };
            assert_eq!(
                begin,
                format!("BEGIN segments={segments} allocated={start}")
            );
            while let Some(stage) = lines.next_if(|l| l.starts_with("STAGE name=")) {
                let name = stage
                    .split_whitespace()
                    .nth(1)
                    .unwrap()
                    .trim_start_matches("name=");
                seen.stages
                    .push((name.to_owned(), field(stage, "allocated") - start));
            }
            let injected = (1..CONTROL).contains(&fault);
            assert_eq!(injected, control.is_some());
            if let Some(reference) = control {
                assert_eq!(seen.space, reference.space);
                let prefix = reference
                    .stages
                    .partition_point(|(_, before)| *before < fault);
                assert_eq!(seen.stages, reference.stages[..prefix]);
            }
            let stage = seen.stages.last().map(|(name, _)| name.as_str());
            let store_site = if recovery && injected {
                match (stage, fault - seen.stages.last().unwrap().1) {
                    (Some("update" | "insert"), 2) => Some("undo log"),
                    (Some("relation"), 1) => Some("relation bindings"),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(site) = store_site {
                let marker = lines.next().unwrap();
                denied_size = field(marker, "size");
                assert!(denied_size > 0);
                assert_eq!(
                    marker,
                    format!(
                        "STORE site={site} allocated={} size={denied_size} write=rejected commit=rejected",
                        start + fault - 1
                    )
                );
            }
            let result = lines.next().unwrap();
            if store_site.is_some() || (injected && matches!(stage, Some("payload" | "scratch"))) {
                if store_site.is_none() {
                    assert_eq!(seen.stages.last().unwrap().1 + 1, fault);
                    denied_size = width;
                }
                let issued = seen
                    .stages
                    .iter()
                    .filter(|(name, _)| name == "insert" || name == "relation")
                    .count()
                    - usize::from(matches!(stage, Some("insert" | "relation")));
                assert_eq!(
                    result,
                    format!(
                        "ROLLBACK issued={issued} revision={revision} retry={} next={}",
                        revision + 1,
                        nodes + 2 + issued
                    )
                );
                seen.outcome = Rollback;
            } else if let Some(panic) = result.strip_prefix("PANIC memory allocation of ") {
                assert!(injected || (fault == 0 && segments != 1));
                denied_size = panic
                    .strip_suffix(" bytes failed")
                    .unwrap()
                    .parse()
                    .unwrap();
                let limit = lines.next().unwrap();
                assert!(limit.starts_with("LIMIT free="));
                let available = field(limit, "free");
                let run = field(limit, "largest");
                let upper = if segments == 0 { free } else { budget };
                assert!(run <= available && available <= upper && denied_size > 0);
                assert_eq!(denied_size <= run, injected);
                seen.outcome = Abort;
            } else {
                assert!(!injected);
                assert_eq!(result, "VERIFY");
                let commit = lines.next().unwrap();
                seen.attempts = field(commit, "attempts");
                assert!(seen.attempts > 0);
                let span = field(commit, "span");
                assert_eq!(
                    commit,
                    format!(
                        "COMMIT attempts={} span={span} revision={}",
                        seen.attempts,
                        revision + 1
                    )
                );
                assert!(match segments {
                    0 => span == 0,
                    1 => span > 0 && span <= budget,
                    _ => span > 0 && span <= budget + (segments - 1) * 1024,
                });
            }
            if fault == CONTROL {
                let mut expected = vec!["begin", "update"];
                for _ in 0..batch {
                    expected.extend(["payload", "insert"]);
                }
                expected.extend(["relation", "scratch", "commit"]);
                assert!(
                    seen.stages
                        .iter()
                        .map(|(name, _)| name.as_str())
                        .eq(expected)
                );
                assert!(seen.stages.iter().map(|(_, i)| i).is_sorted());
                for pair in seen.stages.windows(2) {
                    if matches!(pair[0].0.as_str(), "payload" | "scratch") {
                        assert_eq!(pair[1].1, pair[0].1 + 1);
                    }
                }
                assert!(seen.stages.last().unwrap().1 <= seen.attempts && seen.attempts < CONTROL);
            } else if fault == 0 {
                assert!(seen.stages.is_empty());
            }
            if injected && seen.outcome == Abort {
                assert_eq!(field(lines.peek().unwrap(), "allocated") + 1, start + fault);
            }
        }
        let stats = lines.next().unwrap();
        assert!(lines.next().is_none());
        assert_eq!(field(stats, "budget"), bytes);
        assert_eq!(field(stats, "denied"), usize::from(denied_size != 0));
        assert_eq!(field(stats, "last_denied"), denied_size);
        assert!(
            0 < field(stats, "peak")
                && field(stats, "peak") <= field(stats, "peak_occupied")
                && field(stats, "peak_occupied") <= bytes
        );
        if seen.outcome == Abort {
            assert_eq!(code, 1);
            assert!(stats.starts_with("ABORT "));
        } else {
            assert_eq!(code, 0);
            assert!(stats.starts_with("PASS "));
            assert_eq!(field(stats, "live"), 0);
            assert_eq!(field(stats, "occupied"), 0);
            assert_eq!(field(stats, "allocated"), field(stats, "freed"));
        }
        seen
    }
}

#[derive(Default)]
struct Totals {
    commits: usize,
    total: usize,
    fragmented: usize,
    aborts: usize,
}

fn matrix(bytes: usize, elf: &Path) {
    let mut counts: [Totals; 3] = Default::default();
    let mut pressured = 0;
    for index in 0..72 {
        let mut reference = None;
        for (policy, totals) in counts.iter_mut().enumerate() {
            let seen = Trial {
                bytes,
                index,
                policy,
                fault: 0,
                recovery: false,
            }
            .launch(elf, None);
            assert_eq!(*reference.get_or_insert(seen.space), seen.space);
            let (free, largest) = seen.space;
            if index % 3 == 0 {
                pressured = free - (largest / 1024).div_ceil(2) * 1024;
            } else {
                assert_eq!(free, pressured);
            }
            match seen.outcome {
                Commit => totals.commits += 1,
                Total => totals.total += 1,
                Fragmented => totals.fragmented += 1,
                Abort => totals.aborts += 1,
                Rollback => unreachable!(),
            }
        }
    }
    for (policy, c) in POLICIES.into_iter().zip(counts) {
        println!(
            "CHECKED heap={bytes} policy={policy} commits={} total={} fragmented={} retries={} aborts={}",
            c.commits,
            c.total,
            c.fragmented,
            c.total + c.fragmented,
            c.aborts
        );
    }
}

fn faults(bytes: usize, elf: &Path, recovery: bool) {
    // 2 nodes, 4 x 64 B. The contiguous policy refuses Striped before
    // there is any in-transaction allocation to inject into.
    for (index, policy) in [(4, 0), (4, 1), (4, 2), (5, 0), (5, 2)] {
        let trial = Trial {
            bytes,
            index,
            policy,
            fault: CONTROL,
            recovery,
        };
        let reference = trial.launch(elf, None);
        assert_eq!(reference.attempts, 14, "recheck the wave 8 injection sites");
        let mut recovered = 0;
        for fault in 1..=reference.attempts {
            let seen = Trial { fault, ..trial }.launch(elf, Some(&reference));
            let expected =
                matches!(fault, 3 | 5 | 7 | 9 | 14) || (recovery && matches!(fault, 2 | 11 | 12));
            assert_eq!(seen.outcome == Rollback, expected, "allocation {fault}");
            recovered += usize::from(seen.outcome == Rollback);
        }
        assert_eq!(recovered, if recovery { 8 } else { 5 });
        assert!(reference.attempts > recovered);
        println!(
            "INJECTED heap={bytes} index={index} policy={} positions={} recovered={recovered} aborts={}",
            POLICIES[policy],
            reference.attempts,
            reference.attempts - recovered
        );
    }
}

fn main() {
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => (),
        [mode] if mode == "planned" => return planned::main(),
        [mode] if mode == "endurance" => return endurance::main(),
        [mode] if mode == "joint" => return joint::main(),
        [mode] if mode == "recovery" => {
            let (mut command, elf) = build::cargo(16384, "recovery", "build", "recovery");
            assert!(command.status().expect("build recovery firmware").success());
            return faults(16384, &elf, true);
        }
        _ => panic!("expected no argument, planned, recovery, joint or endurance"),
    }
    for bytes in [16384, 24576, 32768] {
        let (mut command, elf) =
            build::cargo(bytes, &format!("allocation/{bytes}"), "build", "allocation");
        assert!(command.status().expect("build firmware").success());
        matrix(bytes, &elf);
        if bytes == 16384 {
            faults(bytes, &elf, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::catch_unwind;

    const HEADER: &str = "INIT budget=16384\nfrom=1 to=2 edge=3 direct=true indexed_count=1\n";
    const PASS: &str = "PASS budget=16384 live=0 occupied=0 peak=16132 peak_occupied=16240 allocated=61 freed=61 denied=1 last_denied=64\n";

    #[test]
    fn accepts_only_measured_oom_during_the_write() {
        let trial = Trial {
            bytes: 16384,
            index: 26,
            policy: 2,
            fault: 0,
            recovery: false,
        };
        let log = format!("{HEADER}CASE index=26 policy=2 fault=0
PLAN nodes=10 width=64 batch=1 layout=Striped free=6032 largest=1024 budget=2624 revision=14
BEGIN segments=3 allocated=59
PANIC memory allocation of 728 bytes failed
LIMIT free=1360 largest=576
ABORT budget=16384 live=11420 occupied=11616 peak=15300 peak_occupied=15472 allocated=64 freed=27 denied=1 last_denied=728
");
        assert_eq!(trial.check(1, &log, None).outcome, Abort);
        for code in [0, 124] {
            assert!(catch_unwind(|| trial.check(code, &log, None)).is_err());
        }
        for bad in [
            log.replace("PANIC", "VERIFY\nPANIC"),
            log.replace("memory allocation", "other error"),
            log.replace("largest=576", "largest=768"),
            log.replace("denied=728", "denied=1"),
            log.replace("segments=3", "segments=2"),
        ] {
            assert!(catch_unwind(|| trial.check(1, &bad, None)).is_err());
        }
    }

    #[test]
    fn requires_a_matching_probe_prefix_rollback_and_same_boot_retry() {
        let trial = Trial {
            bytes: 16384,
            index: 4,
            policy: 0,
            fault: 3,
            recovery: false,
        };
        let control = Observation {
            space: (5264, 5264),
            outcome: Commit,
            attempts: 14,
            stages: vec![
                ("begin".into(), 0),
                ("update".into(), 0),
                ("payload".into(), 2),
                ("insert".into(), 3),
            ],
        };
        let log = format!(
            "{HEADER}CASE index=4 policy=0 fault=3
PLAN nodes=2 width=64 batch=4 layout=Compact free=5264 largest=5264 budget=4352 revision=6
BEGIN segments=0 allocated=52
STAGE name=begin allocated=52
STAGE name=update allocated=52
STAGE name=payload allocated=54
ROLLBACK issued=0 revision=6 retry=7 next=4
{PASS}"
        );
        assert_eq!(trial.check(0, &log, Some(&control)).outcome, Rollback);
        for bad in [
            log.replace("allocated=54", "allocated=53"),
            log.replace("retry=7", "retry=6"),
            log.replace("next=4", "next=5"),
            log.replace("ROLLBACK", &format!("{HEADER}ROLLBACK")),
            log.replace("live=0", "live=64"),
        ] {
            assert!(catch_unwind(|| trial.check(0, &bad, Some(&control))).is_err());
        }
    }

    #[test]
    fn store_refusal_requires_rejected_write_and_commit_at_the_exact_site() {
        let trial = Trial {
            bytes: 16384,
            index: 4,
            policy: 0,
            fault: 2,
            recovery: true,
        };
        let control = Observation {
            space: (5264, 5264),
            outcome: Commit,
            attempts: 14,
            stages: vec![
                ("begin".into(), 0),
                ("update".into(), 0),
                ("payload".into(), 2),
            ],
        };
        let log = format!("{HEADER}CASE index=4 policy=0 fault=2
PLAN nodes=2 width=64 batch=4 layout=Compact free=5264 largest=5264 budget=4352 revision=6
BEGIN segments=0 allocated=52
STAGE name=begin allocated=52
STAGE name=update allocated=52
STORE site=undo log allocated=53 size=480 write=rejected commit=rejected
ROLLBACK issued=0 revision=6 retry=7 next=4
PASS budget=16384 live=0 occupied=0 peak=16132 peak_occupied=16240 allocated=60 freed=60 denied=1 last_denied=480
");
        assert_eq!(trial.check(0, &log, Some(&control)).outcome, Rollback);
        for bad in [
            log.replace("undo log", "relation bindings"),
            log.replace("allocated=53", "allocated=54"),
            log.replace("write=rejected", "write=ok"),
            log.replace("commit=rejected", "commit=ok"),
            log.replace("size=480", "size=48"),
        ] {
            assert!(catch_unwind(|| trial.check(0, &bad, Some(&control))).is_err());
        }
    }
}
