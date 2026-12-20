//! Recompute admission decisions from UART measurements, requiring a
//! successful small commit on every refusal, even under fragmentation.
mod runner;
use std::process::ExitCode;

#[derive(Default)]
struct Totals {
    committed: usize,
    total: usize,
    fragmented: usize,
}

fn number<'a>(line: &'a str, key: &str) -> Option<(usize, &'a str)> {
    let (value, rest) = line.strip_prefix(key)?.split_once(' ')?;
    Some((value.parse().ok()?, rest))
}

impl Totals {
    fn record(
        &mut self,
        nodes: usize,
        free: usize,
        largest: usize,
        budget: usize,
        result: &str,
    ) -> Option<()> {
        let revision = nodes + 4;
        if budget <= largest {
            let (span, rest) = number(result, "COMMIT span=")?;
            if span == 0 || span > budget || rest != format!("revision={}", revision + 1) {
                return None;
            }
            self.committed += 1;
        } else {
            let (reason, counter) = if budget > free {
                ("Total", &mut self.total)
            } else {
                ("Fragmented", &mut self.fragmented)
            };
            if result
                != format!(
                    "REJECT reason={reason} revision={revision} retry={} next={}",
                    revision + 1,
                    nodes + 2
                )
            {
                return None;
            }
            *counter += 1;
        }
        Some(())
    }
}

fn check(bytes: usize, status: Option<i32>, log: &str) -> Option<Totals> {
    let mut totals = Totals::default();
    let mut lines = log.lines();
    if status != Some(0)
        || lines.next()? != format!("INIT budget={bytes}")
        || lines.next()? != "from=1 to=2 edge=3 direct=true indexed_count=1"
    {
        return None;
    }
    for nodes in [2, 10, 18] {
        for width in [64, 512] {
            for batch in [1, 4, 8, 16] {
                let budget = 2048 + batch * (width + 512);
                let mut pressured = 0;
                for layout in ["Open", "Compact", "Striped"] {
                    let prefix = format!(
                        "PLAN nodes={nodes} width={width} batch={batch} layout={layout} free="
                    );
                    let (free, rest) = number(lines.next()?, &prefix)?;
                    let (largest, rest) = number(rest, "largest=")?;
                    if free >= bytes
                        || largest > free
                        || largest < 1024
                        || rest != format!("budget={budget} revision={}", nodes + 4)
                    {
                        return None;
                    }
                    match layout {
                        "Open" => pressured = free - (largest / 1024).div_ceil(2) * 1024,
                        "Compact" if pressured == free && largest == free => (),
                        "Striped" if pressured == free && largest == 1024 => (),
                        _ => return None,
                    }
                    totals.record(nodes, free, largest, budget, lines.next()?)?;
                }
            }
        }
    }
    let rest = lines
        .next()?
        .strip_prefix(&format!("PASS budget={bytes} live=0 occupied=0 "))?;
    let (peak, rest) = number(rest, "peak=")?;
    let (occupied, rest) = number(rest, "peak_occupied=")?;
    let (allocated, rest) = number(rest, "allocated=")?;
    let (freed, rest) = number(rest, "freed=")?;
    (lines.next().is_none()
        && peak > 0
        && peak <= occupied
        && occupied <= bytes
        && allocated > 0
        && allocated == freed
        && rest == "denied=0 last_denied=0"
        && totals.committed > 0
        && totals.total > 0
        && totals.fragmented > 0)
        .then_some(totals)
}

fn main() -> ExitCode {
    for kib in [16, 24, 32] {
        let bytes = kib * 1024;
        let output = runner::launch(bytes, "admission", "admission");
        let uart = String::from_utf8_lossy(&output.stdout);
        print!("{uart}");
        let Some(totals) = check(bytes, output.status.code(), &uart) else {
            eprintln!(
                "invalid admission run for {kib} KiB ({})\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            return ExitCode::FAILURE;
        };
        println!(
            "CHECKED heap={kib}KiB committed={} total_refusals={} fragmented_refusals={} retries={}",
            totals.committed,
            totals.total,
            totals.fragmented,
            totals.total + totals.fragmented
        );
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguish_the_same_amount_of_free_space_and_check_retry_and_identity() {
        let mut totals = Totals::default();
        let commit = "COMMIT span=2384 revision=7";
        let reject = "REJECT reason=Fragmented revision=6 retry=7 next=4";
        assert!(totals.record(2, 5264, 5264, 4352, commit).is_some());
        assert!(totals.record(2, 5264, 1024, 4352, reject).is_some());
        assert!(totals.record(2, 5264, 1024, 4352, commit).is_none());
        assert!(totals.record(2, 5264, 1024, 5504, reject).is_none());
        for bad in [
            reject.replace("retry=7", "retry=6"),
            reject.replace("next=4", "next=5"),
            reject.replace("revision=6", "revision=7"),
        ] {
            assert!(totals.record(2, 5264, 1024, 4352, &bad).is_none());
        }
        assert!(totals.record(2, 5264, 5264, 2048, commit).is_none());
        assert_eq!(
            (totals.committed, totals.fragmented, totals.total),
            (1, 1, 0)
        );
    }

    #[test]
    fn full_matrix_and_successful_exit_are_both_required() {
        let header = "INIT budget=16384\nfrom=1 to=2 edge=3 direct=true indexed_count=1\n";
        for status in [None, Some(0), Some(1), Some(124)] {
            assert!(check(16384, status, header).is_none());
        }
    }
}
