//! The host obtains each profile on an unpressured 64 KiB firmware build.
//! No addresses are transferred. The new heap chooses its own placement.
use super::*;
use crate::heap::{
    self, Refusal,
    planner::{MAX, Request, Trace},
};

fn load(index: usize) -> u64 {
    // SAFETY: The host writes aligned profile words to QEMU virt DRAM
    // immediately after the case selector, outside the linked image.
    // Only the header and up to MAX words are read, on a single hart.
    unsafe { core::ptr::without_provenance::<u64>(0x8010_0008 + 8 * index).read_volatile() }
}

pub(super) fn profile(
    case: &Case,
    history: usize,
    buffer: &mut [Request; MAX],
) -> Result<usize, Refusal> {
    let header = load(0);
    if header == 0 {
        return Err(Refusal::Unknown);
    }
    let key = ((history as u64) << 56)
        | (case.nodes << 48)
        | ((case.width as u64) << 32)
        | (case.batch << 16);
    if header & !0xffff != key {
        return Err(Refusal::Mismatch);
    }
    let count = (header & 0xffff) as usize;
    if !(1..=MAX).contains(&count) {
        return Err(Refusal::Invalid);
    }
    for (i, req) in buffer[..count].iter_mut().enumerate() {
        let word = load(i + 1);
        *req = Request {
            bytes: word as u16,
            align: (word >> 16) as u16,
            release: (word >> 32) as u16,
        };
    }
    Ok(count)
}

pub fn measure(index: usize, calibrate: bool, history: usize) -> Result<(), MerosError> {
    // Include one unseen shape for checking missing and mismatched profiles.
    let (nodes, width, batch, layout) = if index == 72 {
        (11, 64, 4, Layout::Open)
    } else {
        super::allocation::workload(index)
    };
    let (case, mut core) = Case::setup(nodes, width, batch)?;
    #[cfg(feature = "joint")]
    let case = super::joint::churn(case, &mut core, history)?;
    let pages = pressure(layout);
    case.plan(&core, layout)?;
    let before = HEAP.usage();
    let mut requests = [Request::default(); MAX];
    let mut length = 0;
    let window = if calibrate {
        assert_eq!(heap::BYTES, 64 * KIB);
        assert!(matches!(layout, Layout::Open));
        None
    } else {
        let result = profile(&case, history, &mut requests).and_then(|count| {
            length = count;
            HEAP.planned(&requests[..count])
        });
        assert_eq!(HEAP.usage(), before);
        match result {
            Ok(guard) => {
                let (bytes, largest) = HEAP.space();
                let _ = writeln!(
                    Serial,
                    "RESERVE segments={} bytes={bytes} largest={largest}",
                    guard.segments()
                );
                Some(guard)
            }
            Err(reason) => {
                let revision = core.store().revision().as_u64();
                let id = case.recover(&mut core, pages, 0)?;
                let _ = writeln!(
                    Serial,
                    "REJECT reason={reason:?} revision={revision} retry={} next={id}",
                    core.store().revision().as_u64()
                );
                return Ok(());
            }
        }
    };
    HEAP.begin_trace();
    case.write(&mut core)?;
    let trace = HEAP.end_trace();
    let span = window.as_ref().map_or(0, |w| w.span());
    drop(window);
    if calibrate {
        let _ = writeln!(
            Serial,
            "METADATA trace={} request={} heap={}",
            size_of::<Trace>(),
            size_of::<Request>(),
            size_of::<heap::Heap>()
        );
        for req in trace.requests() {
            let _ = writeln!(
                Serial,
                "NEED bytes={} align={} release={}",
                req.bytes, req.align, req.release
            );
        }
    } else {
        // A profile describes one observed implementation and input shape.
        // Detect drift after a successful write, never infer safety from it.
        assert_eq!(trace.requests(), &requests[..length]);
    }
    assert_eq!(HEAP.usage().denied, 0);
    case.check(&core, State::Written)?;
    assert!(pages.iter().flatten().all(|&v| v == 0x7b));
    let _ = writeln!(
        Serial,
        "COMMIT attempts={} span={span} revision={}",
        trace.requests().len(),
        core.store().revision().as_u64()
    );
    Ok(())
}
