//! Collect 24 successful unpressured traces and replay them on 216 new
//! layouts. Check the firmware's bitmap placement with a host slot model.
use super::{Path, Trial, build, field};
use std::path::PathBuf;

#[derive(Debug, PartialEq)]
pub(super) struct Profile {
    history: usize,
    nodes: usize,
    width: usize,
    batch: usize,
    // bytes, alignment, last allocation count before release (zero = live)
    pub(super) requests: Vec<(usize, usize, usize)>,
}

impl Profile {
    pub(super) fn words(&self) -> Vec<u64> {
        let header = ((self.history as u64) << 56)
            | ((self.nodes as u64) << 48)
            | ((self.width as u64) << 32)
            | ((self.batch as u64) << 16)
            | self.requests.len() as u64;
        std::iter::once(header)
            .chain(self.requests.iter().map(|&(size, align, release)| {
                size as u64 | ((align as u64) << 16) | ((release as u64) << 32)
            }))
            .collect()
    }

    fn place(&self, free: usize, striped: bool) -> Result<(usize, usize, usize), &'static str> {
        // Occupancy and release are expressed as allocation ordinals.
        // A single sentinel suffices between disjoint 1 KiB gaps.
        let mut slots = Vec::new();
        for i in 0..free / 16 {
            if striped && i != 0 && i % 64 == 0 {
                slots.push(usize::MAX);
            }
            slots.push(0);
        }
        self.place_slots(slots)
    }

    fn place_slots(&self, mut slots: Vec<usize>) -> Result<(usize, usize, usize), &'static str> {
        for (i, &(bytes, align, release)) in self.requests.iter().enumerate() {
            assert!(bytes > 0 && bytes <= u16::MAX as usize);
            assert!(align.is_power_of_two() && align <= 16);
            assert!(release == 0 || (i + 1..=self.requests.len()).contains(&release));
            let blocks = bytes.div_ceil(16);
            let Some(offset) = slots
                .windows(blocks)
                .position(|s| s.iter().all(|&v| v <= i))
            else {
                return Err(if slots.iter().filter(|&&v| v <= i).count() < blocks {
                    "Total"
                } else {
                    "Fragmented"
                });
            };
            slots[offset..offset + blocks].fill(if release == 0 {
                self.requests.len() + 1
            } else {
                release
            });
        }
        let runs: Vec<_> = slots
            .split(|&x| x == 0 || x == usize::MAX)
            .filter(|s| !s.is_empty())
            .map(|s| s.len() * 16)
            .collect();
        Ok((runs.len(), runs.iter().sum(), *runs.iter().max().unwrap()))
    }
}

fn firmware(bytes: usize) -> PathBuf {
    let (mut command, elf) = build::cargo(bytes, &format!("planned/{bytes}"), "build", "planned");
    assert!(command.status().expect("build planned firmware").success());
    elf
}

fn run(elf: &Path, bytes: usize, index: usize, supplied: Option<&Profile>) -> (Profile, bool) {
    run_history(elf, bytes, index, 0, supplied)
}

pub(super) fn run_history(
    elf: &Path,
    bytes: usize,
    index: usize,
    history: usize,
    supplied: Option<&Profile>,
) -> (Profile, bool) {
    let calibrate = bytes == 65536;
    let policy = match (history, calibrate) {
        (0, true) => 3,
        (0, false) => 4,
        (_, true) => 80 + history,
        (_, false) => 90 + history,
    };
    let trial = Trial {
        bytes,
        index,
        policy,
        fault: 0,
        recovery: false,
    };
    let data = supplied.map(Profile::words).unwrap_or_default();
    let (code, log) = trial.boot(elf, &data);
    assert_eq!(code, 0);
    let mut lines = log.lines().peekable();
    assert_eq!(lines.next().unwrap(), format!("INIT budget={bytes}"));
    assert_eq!(
        lines.next().unwrap(),
        "from=1 to=2 edge=3 direct=true indexed_count=1"
    );
    assert_eq!(
        lines.next().unwrap(),
        format!("CASE index={index} policy={policy} fault=0")
    );
    let (nodes, width, batch) = if index == 72 {
        (11, 64, 4)
    } else {
        (
            [2, 10, 18][index / 24],
            [64, 512][index / 12 % 2],
            [1, 4, 8, 16][index / 3 % 4],
        )
    };
    let layout = ["Open", "Compact", "Striped"][index % 3];
    let churn = if history == 0 { 0 } else { 12 };
    let mut gaps = Vec::new();
    if history != 0 {
        let restored = if history == 4 { nodes - 2 } else { 0 };
        assert_eq!(
            lines.next().unwrap(),
            format!(
                "HISTORY kind={history} deleted=12 restored={restored} next={}",
                nodes + 2 + churn
            )
        );
        while let Some(line) = lines.next_if(|s| s.starts_with("GAP ")) {
            let size = field(line, "bytes");
            assert!(size > 0 && size.is_multiple_of(16) && size <= bytes);
            gaps.push(size);
        }
    }
    let plan = lines.next().unwrap();
    let free = field(plan, "free");
    let largest = if history != 0 {
        assert_eq!(gaps.iter().sum::<usize>(), free);
        *gaps.iter().max().unwrap()
    } else if layout == "Striped" {
        1024
    } else {
        free
    };
    assert!(largest <= free && free < bytes);
    let budget = 2048 + batch * (width + 512);
    let revision = nodes + 4 + 2 * churn;
    assert_eq!(
        plan,
        format!(
            "PLAN nodes={nodes} width={width} batch={batch} layout={layout} free={free} largest={largest} budget={budget} revision={revision}"
        )
    );
    let mut profile = Profile {
        history,
        nodes,
        width,
        batch,
        requests: Vec::new(),
    };
    let placement = if calibrate {
        assert!(lines.next().unwrap().starts_with("METADATA trace="));
        while let Some(line) = lines.next_if(|s| s.starts_with("NEED ")) {
            profile.requests.push((
                field(line, "bytes"),
                field(line, "align"),
                field(line, "release"),
            ));
        }
        assert!((1..=64).contains(&profile.requests.len()));
        assert!(profile.place(free, false).is_ok());
        Ok((0, 0, 0))
    } else {
        match supplied {
            None => Err("Unknown"),
            Some(p) if (p.nodes, p.width, p.batch, p.history) != (nodes, width, batch, history) => {
                Err("Mismatch")
            }
            Some(p) if history != 0 => {
                let mut slots = Vec::new();
                for gap in gaps {
                    slots.extend(std::iter::repeat_n(0, gap / 16));
                    slots.push(usize::MAX);
                }
                p.place_slots(slots)
            }
            Some(p) => p.place(free, layout == "Striped"),
        }
    };
    match placement {
        Ok((segments, used, run)) => {
            if !calibrate {
                assert_eq!(
                    lines.next().unwrap(),
                    format!("RESERVE segments={segments} bytes={used} largest={run}")
                );
            }
            let commit = lines.next().unwrap();
            let attempts = supplied.unwrap_or(&profile).requests.len();
            let span = field(commit, "span");
            assert!(if calibrate {
                span == 0
            } else {
                span >= used && span <= bytes
            });
            assert_eq!(
                commit,
                format!(
                    "COMMIT attempts={attempts} span={span} revision={}",
                    revision + 1
                )
            );
        }
        Err(reason) => {
            assert_eq!(
                lines.next().unwrap(),
                format!(
                    "REJECT reason={reason} revision={revision} retry={} next={}",
                    revision + 1,
                    nodes + 2 + churn
                )
            );
        }
    }
    let stats = lines.next().unwrap();
    assert!(stats.starts_with(&format!("PASS budget={bytes} live=0 occupied=0 ")));
    assert!(stats.ends_with(" denied=0 last_denied=0"));
    assert_eq!(field(stats, "allocated"), field(stats, "freed"));
    assert!(
        field(stats, "peak") <= field(stats, "peak_occupied")
            && field(stats, "peak_occupied") <= bytes
    );
    assert!(lines.next().is_none());
    (profile, placement.is_ok())
}

// Wave 8 direct allocation, grouped by the largest heap that still
// aborted. All other cases must keep committing, including the segmented
// counterexamples 26, 29 and 38 at each budget. Allow further improvements.
pub(super) fn baseline_committed(bytes: usize, index: usize) -> bool {
    let last_abort = match index {
        8 | 11 | 20 | 22 | 23 | 32 | 35 | 44 | 46 | 47 | 56 | 59 | 68 | 70 | 71 => 32768,
        10 | 34 | 58 => 24576,
        19 | 21 | 41 | 43 | 45 | 57 | 67 | 69 => 16384,
        _ => 0,
    };
    bytes > last_abort
}

pub(super) fn main() {
    let elf = firmware(65536);
    let profiles: Vec<_> = (0..72)
        .step_by(3)
        .map(|i| run(&elf, 65536, i, None).0)
        .collect();
    for bytes in [16384, 24576, 32768] {
        let elf = firmware(bytes);
        let commits = (0..72)
            .filter(|&i| {
                let committed = run(&elf, bytes, i, Some(&profiles[i / 3])).1;
                assert!(
                    committed || !baseline_committed(bytes, i),
                    "lost a direct commit at heap={bytes}, index={i}"
                );
                committed
            })
            .count();
        println!(
            "PLANNED heap={bytes} commits={commits} retries={} aborts=0",
            72 - commits
        );
        if bytes == 16384 {
            assert!(!run(&elf, bytes, 72, None).1);
            assert!(!run(&elf, bytes, 72, Some(&profiles[9])).1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_baseline_includes_the_nine_segmented_counterexamples() {
        for (bytes, count) in [(16384, 46), (24576, 54), (32768, 57)] {
            assert_eq!(
                (0..72).filter(|&i| baseline_committed(bytes, i)).count(),
                count
            );
            for i in [26, 29, 38] {
                assert!(baseline_committed(bytes, i));
            }
        }
    }

    #[test]
    fn matching_size_totals_can_differ_by_lifetime_and_shape() {
        let mut p = Profile {
            history: 0,
            nodes: 2,
            width: 64,
            batch: 1,
            requests: vec![(1024, 8, 1), (1024, 8, 0)],
        };
        assert_eq!(p.place(1024, false), Ok((1, 1024, 1024)));
        p.requests[0].2 = 0;
        assert_eq!(p.place(1024, false), Err("Total"));
        assert_eq!(p.place(2048, true), Ok((2, 2048, 1024)));
        p.requests = vec![(2048, 8, 0)];
        assert_eq!(p.place(2048, true), Err("Fragmented"));
    }
}
