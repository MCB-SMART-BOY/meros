//! Keep the 216 original shapes and the five existing injection groups.
//! New groups also put the 14-position probe inside a planned window.
use super::{CONTROL, Path, Trial, build, field, planned};
use std::path::PathBuf;

const SIZES: [usize; 14] = [24, 480, 64, 40, 64, 40, 64, 40, 64, 40, 960, 48, 456, 64];
const UNDO: [usize; 3] = [104, 456, 456];

fn build_joint(bytes: usize) -> PathBuf {
    let (mut cmd, elf) = build::cargo(bytes, &format!("joint/{bytes}"), "build", "joint");
    assert!(cmd.status().expect("build joint firmware").success());
    elf
}

fn trial(index: usize, policy: usize, fault: usize) -> Trial {
    Trial {
        bytes: 16384,
        index,
        policy,
        fault,
        recovery: true,
    }
}

fn check_header(case: Trial, log: &str) -> impl Iterator<Item = &str> {
    let Trial {
        bytes,
        index,
        policy,
        fault,
        ..
    } = case;
    let mut lines = log.lines();
    assert_eq!(lines.next().unwrap(), format!("INIT budget={bytes}"));
    assert_eq!(
        lines.next().unwrap(),
        "from=1 to=2 edge=3 direct=true indexed_count=1"
    );
    assert_eq!(
        lines.next().unwrap(),
        format!("CASE index={index} policy={policy} fault={fault}")
    );
    let (layout, largest) = if index == 4 {
        ("Compact", 5264)
    } else {
        ("Striped", 1024)
    };
    assert_eq!(
        lines.next().unwrap(),
        format!(
            "PLAN nodes=2 width=64 batch=4 layout={layout} free=5264 largest={largest} budget=4352 revision=6"
        )
    );
    lines
}

fn check_pass(line: &str, denied: usize) {
    assert!(line.starts_with("PASS budget=16384 live=0 occupied=0 "));
    assert_eq!(field(line, "denied"), denied);
    assert_eq!(field(line, "allocated"), field(line, "freed"));
    assert!(
        field(line, "peak") <= field(line, "peak_occupied")
            && field(line, "peak_occupied") <= 16384
    );
}

// The probe has one extra scratch buffer compared with the matrix transaction.
fn calibrate(elf: &Path) -> Vec<u64> {
    let case = trial(4, 5, 0);
    let (code, log) = case.boot(elf, &[]);
    assert_eq!(code, 0);
    let mut lines = check_header(case, &log).skip_while(|line| line.starts_with("STAGE "));
    let mut data = vec![(0x80 << 56) | (2 << 48) | (64 << 32) | (4 << 16) | 14];
    for bytes in SIZES {
        let line = lines.next().unwrap();
        assert!(line.starts_with("NEED "));
        assert_eq!(field(line, "bytes"), bytes);
        data.push(
            bytes as u64
                | ((field(line, "align") as u64) << 16)
                | ((field(line, "release") as u64) << 32),
        );
    }
    check_pass(lines.next().unwrap(), 0);
    assert!(lines.next().is_none());
    data
}

fn check_abort<'a>(
    mut lines: impl Iterator<Item = &'a str>,
    code: i32,
    bytes: usize,
    denied: usize,
) {
    assert_eq!(code, 1);
    assert_eq!(
        lines.next().unwrap(),
        format!("PANIC memory allocation of {bytes} bytes failed")
    );
    assert!(lines.next().unwrap().starts_with("LIMIT "));
    let end = lines.next().unwrap();
    assert!(end.starts_with("ABORT budget=16384 "));
    assert_eq!(field(end, "denied"), denied);
    assert_eq!(field(end, "last_denied"), bytes);
    assert!(lines.next().is_none());
}

fn check_rollback<'a>(
    mut lines: impl Iterator<Item = &'a str>,
    code: i32,
    issued: usize,
    denied: usize,
) {
    assert_eq!(code, 0);
    assert_eq!(
        lines.next().unwrap(),
        format!(
            "ROLLBACK issued={issued} revision=6 retry=7 next={}",
            4 + issued
        )
    );
    check_pass(lines.next().unwrap(), denied);
    assert!(lines.next().is_none());
}

fn probe(elf: &Path, index: usize, policy: usize, fault: usize, data: &[u64]) -> bool {
    let case = trial(index, policy, fault);
    let (code, log) = case.boot(elf, if policy % 10 == 3 { data } else { &[] });
    let mut lines = check_header(case, &log).peekable();
    let spare = [0, 64, 464, 464, 512][policy / 10 - 1];
    let sticky = policy >= 40;
    let primary = lines.next().unwrap();
    assert!(primary.starts_with(&format!("PRIMARY spare={spare} ")));
    assert!(primary.ends_with(&format!("persistent={sticky}")));
    let free = field(primary, "free");
    assert_eq!(
        free,
        match policy % 10 {
            0 => 5264 - spare,
            1 | 2 => 4352,
            3 => 2384,
            _ => unreachable!(),
        }
    );
    let mut last = "";
    while let Some(stage) = lines.next_if(|l| l.starts_with("STAGE ")) {
        last = stage;
    }
    if fault == 0 {
        assert_eq!(code, 0);
        assert!(last.starts_with("STAGE name=commit "));
        assert_eq!(lines.next().unwrap(), "CONTROL attempts=14 revision=7");
        check_pass(lines.next().unwrap(), 0);
        assert!(lines.next().is_none());
        return true;
    }
    let first = SIZES[fault - 1];
    let stage = match fault {
        1 | 2 => "update",
        3 | 5 | 7 | 9 => "payload",
        4 | 6 | 8 | 10 | 11 => "insert",
        12 | 13 => "relation",
        14 => "scratch",
        _ => unreachable!(),
    };
    assert!(last.starts_with(&format!("STAGE name={stage} ")));
    // Follow the rest of the current Store method only. The application
    // stops after the first method that touched the emergency allocator.
    let extra = usize::from(sticky && matches!(fault, 1 | 10 | 12));
    let mut served = 0;
    let mut peak = 0;
    for pos in fault..=fault + extra {
        let size = SIZES[pos - 1];
        let aligned = size.next_multiple_of(16);
        if peak + aligned <= spare {
            served += 1;
            peak += aligned;
        } else if matches!(pos, 1 | 4 | 6 | 8 | 10 | 13) {
            check_abort(lines, code, size, 1);
            return false;
        } else if matches!(pos, 2 | 11 | 12) {
            let site = if pos == 12 {
                "relation bindings"
            } else {
                "undo log"
            };
            let marker = lines.next().unwrap();
            assert!(marker.starts_with(&format!("STORE site={site} ")));
            assert!(marker.ends_with(&format!("size={size} write=rejected commit=rejected")));
        }
    }
    let failed = 1 + extra;
    let null = failed - served;
    let attempts = match fault {
        1 | 10 | 12 if served > 0 => fault + 1,
        _ => fault,
    };
    assert_eq!(
        lines.next().unwrap(),
        format!(
            "SPARE failed={failed} first={first} served={served} peak={peak} null={null} attempts={attempts}"
        )
    );
    let issued = match fault {
        1..=3 => 0,
        4..=9 => (fault - 2) / 2,
        10 if !sticky => 4,
        10 | 11 => 3,
        12 if served == 0 => 4,
        _ => 5,
    };
    check_rollback(lines, code, issued, null);
    true
}

fn restore(elf: &Path, index: usize, policy: usize, fault: usize) {
    let case = trial(index, policy, fault);
    let (code, log) = case.boot(elf, &[]);
    check_restore(case, code, &log);
}

fn check_restore(case: Trial, code: i32, log: &str) {
    let Trial {
        index,
        policy,
        fault,
        ..
    } = case;
    let mut lines = check_header(case, log);
    let spare = [0, 464, 1024, 1040, 1040][policy - 70];
    if policy == 73 && index == 5 {
        assert_eq!(code, 0);
        assert_eq!(
            lines.next().unwrap(),
            "REJECT reason=Fragmented revision=6 retry=7 next=4"
        );
        check_pass(lines.next().unwrap(), 0);
        assert!(lines.next().is_none());
        return;
    }
    assert_eq!(
        lines.next().unwrap(),
        format!("RESTORE spare={spare} removed=3 first=48 write=rejected")
    );
    let mut failed = 0;
    let mut peak = 0;
    let mut first = 0;
    for (i, bytes) in UNDO.into_iter().enumerate() {
        if fault == CONTROL || fault == i + 1 {
            if first == 0 {
                first = bytes;
            }
            failed += 1;
            peak += bytes.next_multiple_of(16);
            if peak > spare {
                check_abort(lines, code, bytes, 2);
                return;
            }
        }
    }
    for bytes in UNDO {
        assert_eq!(
            lines.next().unwrap(),
            format!("UNDO bytes={bytes} align=8 release=0")
        );
    }
    assert_eq!(
        lines.next().unwrap(),
        format!(
            "SPARE failed={failed} first={first} served={failed} peak={peak} null=1 attempts=6"
        )
    );
    check_rollback(lines, code, 0, 1);
}

fn controls(elf: &Path, ordinary: &planned::Profile) {
    let case = trial(4, 63, 0);
    let (code, log) = case.boot(elf, &ordinary.words());
    let mut lines = check_header(case, &log);
    assert_eq!(code, 0);
    assert_eq!(
        lines.next().unwrap(),
        "REJECT reason=Mismatch revision=6 retry=7 next=4"
    );
    check_pass(lines.next().unwrap(), 0);
    assert!(lines.next().is_none());
    for (mode, spare, served, peak, null) in [(64, 464, 1, 32, 1), (65, 512, 2, 512, 0)] {
        let case = trial(4, mode, 0);
        let (code, log) = case.boot(elf, &[]);
        let mut lines = check_header(case, &log);
        assert_eq!(
            lines.next().unwrap(),
            format!("PRIMARY spare={spare} free=16 largest=16 persistent=false")
        );
        for stage in ["begin", "update"] {
            assert!(
                lines
                    .next()
                    .unwrap()
                    .starts_with(&format!("STAGE name={stage} "))
            );
        }
        if null != 0 {
            assert!(lines.next().unwrap().starts_with("STORE site=undo log "));
        }
        assert_eq!(
            lines.next().unwrap(),
            format!("SPARE failed=2 first=24 served={served} peak={peak} null={null} attempts=2")
        );
        check_rollback(lines, code, 0, null);
    }
}

pub(super) fn main() {
    let calibration = build_joint(65536);
    let profiles: Vec<_> = (0..72)
        .step_by(3)
        .map(|i| planned::run_history(&calibration, 65536, i, 0, None).0)
        .collect();
    let histories: Vec<_> = (1..=4)
        .map(|h| {
            (0..72)
                .step_by(3)
                .map(|i| planned::run_history(&calibration, 65536, i, h, None).0)
                .collect::<Vec<_>>()
        })
        .collect();
    let changed: Vec<_> = (0..24)
        .filter(|&i| histories[0][i].requests != histories[3][i].requests)
        .map(|i| 3 * i)
        .collect();
    assert_eq!(changed, [54, 57, 66, 69]);
    for bytes in [16384, 24576, 32768] {
        let elf = build_joint(bytes);
        for i in 0..72 {
            let committed = planned::run_history(&elf, bytes, i, 0, Some(&profiles[i / 3])).1;
            assert!(
                committed || !(planned::baseline_committed(bytes, i) || (bytes, i) == (24576, 10)),
                "lost a commit at heap={bytes}, index={i}"
            );
        }
        for (n, history) in histories.iter().enumerate() {
            for (i, p) in history.iter().enumerate() {
                let committed = planned::run_history(&elf, bytes, i * 3, n + 1, Some(p)).1;
                if bytes == 32768 {
                    assert!(committed);
                }
            }
        }
        if bytes != 16384 {
            continue;
        }
        for &i in &changed {
            assert!(!planned::run_history(&elf, bytes, i, 4, Some(&histories[0][i / 3])).1);
        }
        let data = calibrate(&elf);
        controls(&elf, &profiles[1]);
        for (index, kind) in [(4, 0), (4, 1), (4, 2), (5, 0), (5, 2), (4, 3), (5, 3)] {
            for (mode, recovered) in [(10, 8), (20, 13), (30, 14), (40, 13), (50, 14)] {
                let policy = mode + kind;
                assert!(probe(&elf, index, policy, 0, &data));
                let count = (1..=14)
                    .filter(|&fault| probe(&elf, index, policy, fault, &data))
                    .count();
                assert_eq!(count, recovered);
            }
        }
        for index in [4, 5] {
            for policy in 70..=74 {
                for fault in [0, 1, 2, 3, CONTROL] {
                    restore(&elf, index, policy, fault);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_needs_the_original_error_the_rebuilt_indexes_and_a_new_commit() {
        let case = trial(5, 74, CONTROL);
        let log = "INIT budget=16384
from=1 to=2 edge=3 direct=true indexed_count=1
CASE index=5 policy=74 fault=65535
PLAN nodes=2 width=64 batch=4 layout=Striped free=5264 largest=1024 budget=4352 revision=6
RESTORE spare=1040 removed=3 first=48 write=rejected
UNDO bytes=104 align=8 release=0
UNDO bytes=456 align=8 release=0
UNDO bytes=456 align=8 release=0
SPARE failed=3 first=104 served=3 peak=1040 null=1 attempts=6
ROLLBACK issued=0 revision=6 retry=7 next=4
PASS budget=16384 live=0 occupied=0 peak=16132 peak_occupied=16240 allocated=64 freed=64 denied=1 last_denied=48
";
        check_restore(case, 0, log);
        for (old, new) in [
            ("write=rejected", "write=allowed"),
            ("served=3", "served=2"),
            ("retry=7", "retry=6"),
            ("UNDO bytes=104", "UNDO bytes=456"),
            ("next=4", "next=5"),
        ] {
            let damaged = log.replace(old, new);
            assert!(std::panic::catch_unwind(|| check_restore(case, 0, &damaged)).is_err());
        }
    }
}
