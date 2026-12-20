//! Joint feature only. The same arena supplies ordinary and rescue memory.
//! A secondary allocation is a reason to stop at the next application
//! boundary, never permission to publish the provisional write.
use super::*;
use crate::heap::planner::{MAX, Request};

pub(super) fn churn(
    mut case: Case,
    core: &mut DefaultMerosCore,
    history: usize,
) -> Result<Case, MerosError> {
    if history == 0 {
        return Ok(case);
    }
    let store = core.store_mut();
    let first = case.nodes + 2;
    case.churn = 12;
    let ids = first..first + case.churn;
    for i in ids.clone() {
        let id = store.insert(i, Provenance::Declared)?;
        assert_eq!(id.as_raw(), i);
        if history == 1 {
            store.remove(id)?;
        }
    }
    if history != 1 {
        for offset in 0..case.churn {
            let raw = if history == 2 {
                first + offset
            } else {
                ids.end - 1 - offset
            };
            store.remove(ObjectId::from_raw(raw).unwrap())?;
        }
    }
    if history == 4 {
        // Reinsert the unrelated live nodes in reverse via the real undo log.
        let mut tx = store.begin_transaction();
        for id in 4..first {
            tx.remove(ObjectId::from_raw(id).unwrap())?;
        }
        tx.rollback();
    }
    case.check(core, State::Initial)?;
    let _ = writeln!(
        Serial,
        "HISTORY kind={history} deleted={} restored={} next={}",
        case.churn,
        if history == 4 { first - 4 } else { 0 },
        ids.end
    );
    for bytes in HEAP.gaps() {
        let _ = writeln!(Serial, "GAP bytes={bytes}");
    }
    Ok(case)
}

pub(super) fn run(index: usize, policy: usize, fault: usize) -> Result<(), MerosError> {
    if policy >= 80 {
        assert_eq!(fault, 0);
        return planned::measure(index, policy < 90, policy % 10);
    }
    let (nodes, width, batch, layout) = allocation::workload(index);
    let (case, mut core) = Case::setup(nodes, width, batch)?;
    let pages = pressure(layout);
    let budget = case.plan(&core, layout)?;
    if policy == 5 {
        HEAP.begin_trace();
        assert!(case.probe(&mut core)?.is_none());
        let trace = HEAP.end_trace();
        for req in trace.requests() {
            let _ = writeln!(
                Serial,
                "NEED bytes={} align={} release={}",
                req.bytes, req.align, req.release
            );
        }
        case.check(&core, State::Written)?;
        return Ok(());
    }
    let before = HEAP.usage();
    let (issued, stats) = if policy >= 70 {
        let parts = [[0, 0], [464, 0], [1024, 0], [1040, 0], [112, 928]][policy - 70];
        let bytes = parts[0] + parts[1];
        let spare = match HEAP.spare_parts(parts) {
            Ok(guard) => guard,
            Err(crate::heap::Refusal::Fragmented) => {
                assert_eq!(before, HEAP.usage());
                let id = case.recover(&mut core, pages, 0)?;
                let _ = writeln!(
                    Serial,
                    "REJECT reason=Fragmented revision=6 retry=7 next={id}"
                );
                return Ok(());
            }
            Err(reason) => panic!("unexpected spare rejection {reason:?}"),
        };
        let mut tx = core.store_mut().begin_transaction();
        tx.remove(case.edge)?;
        // A real null return from the allocator reaches try_reserve_exact.
        // Keep the preallocated spare out of reach until rollback starts.
        HEAP.deny_nth(1);
        let error = MerosError::AllocationFailed("relation bindings");
        let failure = tx.insert_relation(
            "path",
            &[("from", case.source), ("to", case.target)],
            Provenance::Observed,
        );
        assert_eq!(failure, Err(error.clone()));
        assert_eq!(
            tx.update_payload(case.source, 99_u64, Provenance::Declared),
            Err(error.clone())
        );
        assert_eq!(HEAP.usage().denied, 1);
        let _ = writeln!(
            Serial,
            "RESTORE spare={bytes} removed={} first={} write=rejected",
            case.edge,
            HEAP.usage().last_denied
        );
        let sticky = fault == u16::MAX as usize;
        HEAP.begin_trace();
        spare.arm(if sticky { 1 } else { fault }, sticky);
        assert_eq!(tx.commit(), Err(error));
        let trace = HEAP.end_trace();
        for req in trace.requests() {
            let _ = writeln!(
                Serial,
                "UNDO bytes={} align={} release={}",
                req.bytes, req.align, req.release
            );
        }
        (0, spare.stats())
    } else {
        let mut requests = [Request::default(); MAX];
        let window = match policy % 10 {
            0 => None,
            1 => Some(HEAP.reserve(budget).unwrap()),
            2 => Some(HEAP.segmented(budget).unwrap()),
            3 => {
                // A probe has the same dimensions as a normal batch but
                // adds one allocation. Give it a distinct profile key.
                let count = match planned::profile(&case, 0x80, &mut requests) {
                    Ok(count) => count,
                    Err(reason) => {
                        assert_eq!(before, HEAP.usage());
                        let id = case.recover(&mut core, pages, 0)?;
                        let _ = writeln!(
                            Serial,
                            "REJECT reason={reason:?} revision=6 retry=7 next={id}"
                        );
                        return Ok(());
                    }
                };
                Some(HEAP.planned(&requests[..count]).unwrap())
            }
            // The first 24-byte allocation physically cannot fit this window.
            4 | 5 => Some(HEAP.reserve(16).unwrap()),
            _ => unreachable!(),
        };
        let bytes = match policy {
            64 => 464,
            65 => 512,
            _ => [0, 64, 464, 464, 512][policy / 10 - 1],
        };
        let sticky = (40..60).contains(&policy);
        let spare = HEAP.spare(bytes).unwrap();
        let (free, largest) = HEAP.space();
        let _ = writeln!(
            Serial,
            "PRIMARY spare={bytes} free={free} largest={largest} persistent={sticky}"
        );
        spare.arm(fault, sticky);
        let result = case.probe(&mut core)?;
        let stats = spare.stats();
        drop(spare);
        drop(window);
        if fault == 0 && policy < 60 {
            assert_eq!(result, None);
            assert_eq!(stats.failed, 0);
            let attempts = HEAP.usage().allocated - before.allocated;
            case.check(&core, State::Written)?;
            assert!(pages.iter().flatten().all(|&v| v == 0x7b));
            let _ = writeln!(Serial, "CONTROL attempts={attempts} revision=7");
            return Ok(());
        }
        (result.unwrap(), stats)
    };
    let after = HEAP.usage();
    let attempts = after.allocated - before.allocated + after.denied;
    let revision = core.store().revision().as_u64();
    let _ = writeln!(
        Serial,
        "SPARE failed={} first={} served={} peak={} null={} attempts={attempts}",
        stats.failed, stats.first, stats.served, stats.peak, after.denied
    );
    let id = case.recover(&mut core, pages, issued)?;
    let _ = writeln!(
        Serial,
        "ROLLBACK issued={issued} revision={revision} retry={} next={id}",
        core.store().revision().as_u64()
    );
    Ok(())
}
