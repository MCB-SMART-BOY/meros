//! Host runner for the optional QEMU budget matrix. Inspect both UART and
//! exit code, so a build error, a timeout or a different panic cannot pass.
use std::{
    env,
    path::PathBuf,
    process::{Command, ExitCode},
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Expected {
    InitOom,
    FirstWriteOom,
    Recover,
    Fits,
    ActiveOom,
}

use Expected::*;

fn check(expected: Expected, bytes: usize, status: Option<i32>, uart: &str) -> bool {
    let mut lines = uart.lines();
    if lines.next() != Some(format!("INIT budget={bytes}").as_str()) {
        return false;
    }
    if expected != InitOom
        && (lines.next() != Some("from=1 to=2 edge=3 direct=true indexed_count=1")
            || !lines
                .next()
                .is_some_and(|v| v.starts_with("READY revision=5 "))
            || lines.next() != Some("BEGIN revision=5 round=0"))
    {
        return false;
    }
    if matches!(expected, Recover | Fits | ActiveOom) {
        let recovered = if expected == Recover { 256 } else { 0 };
        let checked =
            format!("CHECKED rounds=512 revision=1029 payload=523 recovered={recovered} ");
        if !lines.next().is_some_and(|v| v.starts_with(&checked)) {
            return false;
        }
    }
    if expected == ActiveOom
        && !lines.next().is_some_and(|v| {
            v.starts_with("OPEN revision=1029 transient_edge=") && v.ends_with(" denied=0")
        })
    {
        return false;
    }
    let ok = match expected {
        Recover | Fits => {
            let suffix = if expected == Recover {
                " denied=256 last_denied=8192"
            } else {
                " denied=0 last_denied=0"
            };
            status == Some(0)
                && lines.next().is_some_and(|v| {
                    v.starts_with(&format!("PASS budget={bytes} live=0 occupied=0 "))
                        && v.ends_with(suffix)
                })
        }
        InitOom | FirstWriteOom | ActiveOom => {
            let Some(size) = lines
                .next()
                .and_then(|v| v.strip_prefix("PANIC memory allocation of "))
                .and_then(|v| v.strip_suffix(" bytes failed"))
                .and_then(|v| v.parse::<usize>().ok())
            else {
                return false;
            };
            size != 0
                && status == Some(1)
                && lines.next().is_some_and(|v| {
                    v.starts_with(&format!("ABORT budget={bytes} "))
                        && v.ends_with(&format!(" denied=1 last_denied={size}"))
                })
        }
    };
    ok && lines.next().is_none()
}

fn main() -> ExitCode {
    let root = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into()),
    );
    // Do not replace the default release ELF with the final abort fixture.
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(|p| env::current_dir().expect("host working directory").join(p))
        .unwrap_or_else(|| root.join("target"))
        .join("budgets");
    for (kib, expected) in [
        (2, InitOom),
        (5, FirstWriteOom),
        (6, Recover),
        (8, Recover),
        (12, Recover),
        (14, Fits),
        (16, Fits),
        (32, Fits),
        (64, Fits),
        (16, ActiveOom),
    ] {
        let bytes = kib * 1024;
        let feature = if expected == ActiveOom {
            "exhaust"
        } else {
            "stress"
        };
        let output = Command::new(env!("CARGO"))
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &target)
            .env("MEROS_HEAP_BYTES", bytes.to_string())
            .args([
                "run",
                "--quiet",
                "--locked",
                "--release",
                "--target",
                "riscv64gc-unknown-none-elf",
                "--config",
                "qemu.toml",
                "--features",
                feature,
            ])
            .output()
            .expect("start Cargo");
        let uart = String::from_utf8_lossy(&output.stdout);
        println!("CASE {expected:?} budget={bytes}");
        print!("{uart}");
        println!("{}", output.status);
        if !check(expected, bytes, output.status.code(), &uart) {
            eprintln!(
                "unexpected firmware result for {kib} KiB ({expected:?})\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
#[path = "../src/heap.rs"]
mod heap;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heap::{BYTES, Heap};
    use std::alloc::{GlobalAlloc, Layout};

    #[test]
    fn coalesces_free_blocks_and_preserves_live_neighbors() {
        let heap = Heap::new();
        let quarter = Layout::from_size_align(BYTES / 4, 16).unwrap();
        let half = Layout::from_size_align(BYTES / 2, 16).unwrap();
        let full = Layout::from_size_align(BYTES, 16).unwrap();
        // SAFETY: Every pointer is checked, all accesses are in-bounds, and
        // each successful allocation is returned once with the same layout.
        unsafe {
            let a = heap.alloc(quarter);
            let b = heap.alloc(quarter);
            let c = heap.alloc(quarter);
            let d = heap.alloc(quarter);
            assert!(!a.is_null() && !b.is_null() && !c.is_null() && !d.is_null());
            a.write(17);
            c.write(23);
            heap.dealloc(b, quarter);
            heap.dealloc(d, quarter);
            assert!(heap.alloc(half).is_null());
            assert_eq!(a.read(), 17);
            assert_eq!(c.read(), 23);
            heap.dealloc(c, quarter);
            let pair = heap.alloc(half);
            assert_eq!(pair, b);
            pair.write_bytes(0x5a, half.size());
            assert_eq!(a.read(), 17);
            heap.dealloc(a, quarter);
            heap.dealloc(pair, half);
            let all = heap.alloc(full);
            assert_eq!(all, a);
            heap.dealloc(all, full);
        }
        let u = heap.usage();
        assert_eq!(
            (u.live, u.occupied, u.peak, u.peak_occupied),
            (0, 0, BYTES, BYTES)
        );
        assert_eq!(
            (u.allocated, u.freed, u.denied, u.last_denied),
            (6, 6, 1, half.size())
        );
    }

    #[test]
    fn honors_alignment_and_reports_unavailable_growth_without_data_loss() {
        let heap = Heap::new();
        for alignment in [1, 2, 16, 64, 256, 512] {
            let layout = Layout::from_size_align(17, alignment).unwrap();
            // SAFETY: The layout is nonempty and the realloc request is
            // within isize::MAX. A failed realloc leaves the input live.
            unsafe {
                let ptr = heap.alloc(layout);
                assert!(!ptr.is_null());
                assert!(ptr.addr().is_multiple_of(alignment));
                ptr.write_bytes(4, 17);
                assert!(heap.realloc(ptr, layout, BYTES + 1).is_null());
                assert_eq!(ptr.add(16).read(), 4);
                assert_eq!(heap.usage().occupied, 32);
                heap.dealloc(ptr, layout);
            }
        }
        assert_eq!(heap.usage().live, 0);
    }

    #[test]
    fn rejects_timeout_wrong_denial_unrelated_panic_and_truncated_runs() {
        let uart = "INIT budget=2048\nPANIC memory allocation of 888 bytes failed\nABORT budget=2048 live=1 denied=1 last_denied=888\n";
        assert!(check(InitOom, 2048, Some(1), uart));
        assert!(!check(InitOom, 2048, Some(124), uart));
        assert!(!check(
            InitOom,
            2048,
            Some(1),
            &uart.replace("denied=888", "denied=1")
        ));
        assert!(!check(
            InitOom,
            2048,
            Some(1),
            &uart.replace("memory allocation", "assertion")
        ));
        assert!(!check(ActiveOom, 2048, Some(1), uart));
        assert!(!check(Fits, 2048, Some(0), "INIT budget=2048\n"));
    }
}
