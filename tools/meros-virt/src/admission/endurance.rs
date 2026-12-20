//! No history tag crosses the admission boundary. Only the fixture generator
//! sees the seed. The ordinary profile and all candidate split positions
//! are fixed independently of those held-out executions.
use super::*;
use crate::heap::planner::{MAX, Request};

fn stamp() -> usize {
    let value;
    // SAFETY: the machine-mode virt target exposes instret. No memory
    // flags: the counter reads bracket observable work in the same hart.
    unsafe { core::arch::asm!("rdinstret {}", out(reg) value) }
    value
}

fn check_counter() {
    let (a, b): (usize, usize);
    // SAFETY: one read, 64 no-ops and a second read in one basic block.
    unsafe {
        core::arch::asm!("rdinstret {}", ".rept 64","nop",".endr","rdinstret {}",out(reg)a,out(reg)b)
    }
    let _ = writeln!(Serial, "CLOCK delta={}", b - a);
    assert_eq!(b - a, 65);
}

fn churn(case: &mut Case, core: &mut DefaultMerosCore, seed: usize) -> Result<(), MerosError> {
    let mut state = seed as u32;
    let mut choose = |count: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % count
    };
    let store = core.store_mut();
    let mut temporary = [case.edge; 12];
    let mut live = 0;
    for n in 0..12 {
        let id = store.insert(n as u64, Provenance::Declared)?;
        assert_eq!(id.as_raw(), case.nodes + 2 + n as u64);
        temporary[live] = id;
        live += 1;
        if choose(3) == 0 {
            temporary.swap(choose(live), live - 1);
            live -= 1;
            store.remove(temporary[live])?;
        }
    }
    while live > 0 {
        temporary.swap(choose(live), live - 1);
        live -= 1;
        store.remove(temporary[live])?;
    }
    // Delete a random nonempty subset of unrelated originals in random
    // order, then restore them using Store's inverse operations.
    let mut mask = 0;
    let mut pool: [u64; 16] = core::array::from_fn(|i| i as u64 + 4);
    let mut tx = store.begin_transaction();
    for i in 0..1 + choose(pool.len()) {
        let target = i + choose(pool.len() - i);
        pool.swap(i, target);
        mask |= 1u32 << (pool[i] - 4);
        tx.remove(ObjectId::from_raw(pool[i]).unwrap())?;
    }
    tx.rollback();
    drop(tx);
    case.churn = 12;
    let _ = writeln!(Serial, "RESTORED mask={mask} next=32");
    case.check(core, State::Initial)
}

// Specific to the 18-node fixture and this toolchain. The calibration
// has a 632-byte leaf split every seven monotonically issued IDs. Vary
// the first split across all seven positions; include the final relation.
// The host checks the generated sequence against an actual unchurned run.
fn model(batch: usize, width: usize, first: usize, out: &mut [Request; MAX]) -> usize {
    let mut cursor = 0;
    let mut undo = 0;
    for i in 0..=batch + 1 {
        for (bytes, align) in if i == 0 {
            [(24, 8), (0, 0)]
        } else if i <= batch {
            [(width, 1), (40, 8)]
        } else {
            [(48, 8), (456, 8)]
        } {
            if bytes > 0 {
                out[cursor] = Request {
                    bytes: bytes as u16,
                    align,
                    release: 0,
                };
                cursor += 1;
            }
        }
        if matches!(i, 0 | 4 | 8 | 16) && i <= batch {
            if i != 0 {
                out[undo].release = (cursor + 1) as u16;
            }
            undo = cursor;
            out[cursor] = Request {
                bytes: 480 * i.max(2) as u16 / 2,
                align: 8,
                release: 0,
            };
            cursor += 1;
        }
        if i >= first && (i - first).is_multiple_of(7) {
            out[cursor] = Request {
                bytes: 632,
                align: 8,
                release: 0,
            };
            cursor += 1;
        }
    }
    out[undo].release = cursor as u16;
    cursor
}

fn blind(index: usize, policy: usize, seed: usize) -> Result<(), MerosError> {
    let (nodes, width, batch, layout) = allocation::workload(index);
    assert_eq!(nodes, 18);
    let (mut case, mut core) = Case::setup(nodes, width, batch)?;
    if seed != 0 {
        churn(&mut case, &mut core, seed)?;
    }
    let footprint = HEAP.usage().occupied;
    let pages = pressure(layout);
    case.plan(&core, layout)?;
    for bytes in HEAP.gaps() {
        let _ = writeln!(Serial, "GAP bytes={bytes}");
    }
    let before = HEAP.usage();
    let start = stamp();
    let mut phases = 0;
    let decision = match policy {
        100 => Ok(None),
        101 => {
            let mut requests = [Request::default(); MAX];
            phases = 64;
            let count = model(batch as usize, width, 7, &mut requests);
            HEAP.planned(&requests[..count]).map(Some)
        }
        102 | 103 => {
            // This isolated 19-entry fixture can have two or three
            // leaves, with 5..=11 keys each and one separator per pair.
            // For two leaves the right one holds 7..=11 keys, for three
            // leaves 5..=7. These occupancy signatures are toolchain-
            // and workload-specific. On other footprints use all phases.
            let (start, end) = match (policy, footprint) {
                (103, 6864) => (1, 5),
                (103, 7504) => (5, 7),
                _ => (1, 7),
            };
            let mut traces = [[Request::default(); MAX]; 7];
            let mut plans: [&[Request]; 7] = [&[]; 7];
            let count = end - start + 1;
            for (i, trace) in traces[..count].iter_mut().enumerate() {
                let first = start + i;
                phases |= 1usize << (first - 1);
                let n = model(batch as usize, width, first, trace);
                plans[i] = &trace[..n];
            }
            HEAP.alternatives(&plans[..count]).map(Some)
        }
        _ => unreachable!(),
    };
    let cost = stamp() - start;
    assert_eq!(HEAP.usage(), before);
    let _ = writeln!(Serial, "CHOICE footprint={footprint} phases={phases}");
    let window = match decision {
        Err(reason) => {
            let id = case.recover(&mut core, pages, 0)?;
            let _ = writeln!(
                Serial,
                "REJECT reason={reason:?} ticks={cost} retry={} next={id}",
                core.store().revision().as_u64()
            );
            return Ok(());
        }
        Ok(value) => value,
    };
    let (reserved, largest) = HEAP.space();
    let _ = writeln!(
        Serial,
        "ADMIT bytes={reserved} largest={largest} ticks={cost}"
    );
    HEAP.begin_trace();
    let start = stamp();
    let result = case.write(&mut core);
    let ticks = stamp() - start;
    let trace = HEAP.end_trace();
    drop(window);
    if let Err(MerosError::AllocationFailed(_)) = result {
        assert_eq!(HEAP.usage().denied, 1);
        case.check(&core, State::Initial)?;
        let _ = writeln!(
            Serial,
            "ROLLED ticks={ticks} revision={}",
            core.store().revision().as_u64()
        );
    } else {
        result?;
        let mut candidates = [Request::default(); MAX];
        let mut mask = 0;
        for first in 1..=7 {
            let n = model(batch as usize, width, first, &mut candidates);
            if candidates[..n] == *trace.requests() {
                mask |= 1 << (first - 1);
            }
        }
        let _ = writeln!(
            Serial,
            "COMMIT ticks={ticks} requests={} mask={mask} revision={}",
            trace.requests().len(),
            core.store().revision().as_u64()
        );
        assert_ne!(mask, 0);
        if seed == 0 {
            assert_ne!(mask & 64, 0);
        }
        if policy >= 102 {
            assert_ne!(mask & phases, 0);
        }
        case.check(&core, State::Written)?;
    }
    assert!(pages.iter().flatten().all(|&v| v == 0x7b));
    Ok(())
}

pub(super) fn run(index: usize, policy: usize, seed: usize) -> Result<(), MerosError> {
    check_counter();
    if policy >= 110 {
        return persistent(index, policy, seed);
    }
    blind(index, policy, seed)
}

fn persistent(index: usize, policy: usize, rounds: usize) -> Result<(), MerosError> {
    let (nodes, width, batch, layout) = allocation::workload(index);
    let (case, mut core) = Case::setup(nodes, width, batch)?;
    let pages = pressure(layout);
    case.plan(&core, layout)?;
    let parts = [
        [112, 928],
        [592, 928],
        [640, 928],
        [1024, 1024],
        [2112, 0],
        [3072, 0],
        [592, 928],
        [640, 928],
        [688, 928],
        [1024, 1024],
    ][policy - 110];
    let bytes = parts[0] + parts[1];
    let start = stamp();
    let spare = HEAP.spare_parts(parts).unwrap();
    let setup = stamp() - start;
    let _ = writeln!(Serial, "BAND bytes={bytes} ticks={setup}");
    let mut issued = 0;
    let mut restored = false;
    // One arming for the entire sequence, including progress checks.
    spare.arm(1, true);
    for cycle in 0..rounds {
        let before = spare.stats();
        let count = HEAP.usage().allocated;
        let start = stamp();
        // Negative control 116 omits the copy of the old bindings.
        let restore = if policy == 116 {
            spare.fits(&[480, 104, 456, 456])
        } else if policy >= 117 && restored {
            spare.fits_replace(&[48, 480, 104, 456, 456])
        } else {
            spare.fits(&[48, 480, 104, 456, 456])
        };
        let planned = stamp() - start;
        HEAP.begin_trace();
        let start = stamp();
        if restore {
            let mut tx = core.store_mut().begin_transaction();
            tx.remove(case.edge)?;
            assert!(spare.stats().served > before.served);
            drop(tx);
            restored = true;
        }
        let undo = stamp() - start;
        let trace = HEAP.end_trace();
        if restore {
            let expected = [(48, 0), (480, 5), (104, 0), (456, 0), (456, 0)];
            assert!(
                trace
                    .requests()
                    .iter()
                    .map(|r| (r.bytes, r.release))
                    .eq(expected)
            );
        } else {
            assert!(trace.requests().is_empty());
        }
        let saved = spare.occupied();
        // A provisional object requires one ordinary Arc before the
        // fallible undo reservation, so guard at least that first allocation.
        assert!(spare.fits(&[24]));
        let start = stamp();
        let mut tx = core.store_mut().begin_transaction();
        let error = MerosError::AllocationFailed("undo log");
        let failed = match tx.insert(99_u64, Provenance::Declared) {
            Ok(id) => {
                assert_eq!(id.as_raw(), 4 + issued);
                issued += 1;
                drop(tx);
                false
            }
            Err(err) => {
                assert_eq!(err, error);
                assert_eq!(
                    tx.update_payload(case.source, 88_u64, Provenance::Declared),
                    Err(error.clone())
                );
                assert_eq!(tx.commit(), Err(error));
                true
            }
        };
        let retry = stamp() - start;
        assert_eq!(saved, spare.occupied());
        // No temporary allocations are permitted in the in-fault check.
        let store = core.store();
        assert_eq!(store.revision().as_u64(), 6);
        assert_eq!(*store.get::<u64>(case.source)?, 11);
        assert_eq!(*store.get::<u64>(case.target)?, 22);
        assert_eq!(store.provenance_of(case.source), Some(Provenance::Declared));
        assert!(store.objects_of_type("node").eq([case.source, case.target]));
        assert!(store.relations_of("path")?.eq([case.edge]));
        assert!(
            store
                .involving_role("path", "from", case.source)?
                .eq([case.edge])
        );
        assert!(
            store
                .involving_role("path", "to", case.target)?
                .eq([case.edge])
        );
        assert!(
            store
                .bindings_of(case.edge)?
                .eq([("from", case.source), ("to", case.target)])
        );
        assert!(pages.iter().flatten().all(|&v| v == 0x7b));
        let stats = spare.stats();
        let delivered = stats.served - before.served;
        assert_eq!(HEAP.usage().allocated - count, delivered);
        assert_eq!(
            delivered,
            usize::from(restore) * 5 + 2 - usize::from(failed)
        );
        assert_eq!(stats.failed - before.failed, 2 + usize::from(restore) * 5);
        assert_eq!(saved, if restored { 1088 } else { 0 });
        let _ = writeln!(
            Serial,
            "STEP cycle={cycle} checked={planned} restore={} undo={undo} retry={retry} live={saved} peak={} failed={} served={} null={} issued={issued} revision=6",
            usize::from(restore),
            stats.peak,
            stats.failed,
            stats.served,
            HEAP.usage().denied
        );
    }
    drop(spare);
    let next = case.recover(&mut core, pages, issued)?;
    let _ = writeln!(Serial, "FINISH retry=7 next={next}");
    Ok(())
}
