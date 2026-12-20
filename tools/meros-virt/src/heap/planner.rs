//! Record only allocations issued by this transaction. An existing object's
//! storage stays out of the reservation even if the transaction frees it.
use super::{
    reservation::{Refusal, Reservation},
    *,
};

pub const MAX: usize = 64;

// A nonzero release index means "freed after this many allocations".
// Entries with release == 0 were still alive at the end of the write.
#[derive(Clone, Copy, Default, Eq, PartialEq, Debug)]
pub struct Request {
    pub bytes: u16,
    pub align: u16,
    pub release: u16,
}

pub struct Trace {
    requests: [Request; MAX],
    starts: [u16; MAX],
    count: usize,
    overflow: bool,
    active: bool,
}

impl Trace {
    // All-zero inactive state keeps the arena in .bss on the target.
    pub(super) const fn new() -> Self {
        Self {
            requests: [Request {
                bytes: 0,
                align: 0,
                release: 0,
            }; MAX],
            starts: [0; MAX],
            count: 0,
            overflow: false,
            active: false,
        }
    }

    pub fn requests(&self) -> &[Request] {
        assert!(!self.overflow, "trace capacity exceeded");
        &self.requests[..self.count]
    }

    pub(super) fn record(&mut self, start: usize, layout: Layout) {
        if !self.active {
            return;
        }
        if self.count == MAX
            || layout.size() > u16::MAX as usize
            || layout.align() > u16::MAX as usize
        {
            self.overflow = true;
            return;
        }
        self.starts[self.count] = start as u16;
        self.requests[self.count] = Request {
            bytes: layout.size() as u16,
            align: layout.align() as u16,
            release: 0,
        };
        self.count += 1;
    }

    pub(super) fn release(&mut self, start: usize) {
        for i in (0..self.count).rev() {
            if self.starts[i] as usize == start && self.requests[i].release == 0 {
                self.requests[i].release = self.count as u16;
                break;
            }
        }
    }
}

impl Map {
    // Dry run first-fit using the real alignment and the current gaps.
    // Track the union of touched blocks, independently of their lifetimes.
    fn simulate(&mut self, base: *mut u8, requests: &[Request]) -> Result<Window, Refusal> {
        let mut starts = [0u16; MAX];
        let mut selected = Window {
            start: BLOCKS,
            end: 0,
            span: 0,
            excluded: [usize::MAX; BLOCKS / WORD],
            segments: 0,
        };
        for (i, req) in requests.iter().enumerate() {
            let count = (req.bytes as usize).div_ceil(UNIT);
            let Some(start) = self.find(base, count, req.align as usize) else {
                let occupied: usize = self.bits.iter().map(|w| w.count_ones() as usize).sum();
                return Err(if BLOCKS - occupied < count {
                    Refusal::Total
                } else {
                    Refusal::Fragmented
                });
            };
            self.mark(start, count, true);
            starts[i] = start as u16;
            selected.start = selected.start.min(start);
            selected.end = selected.end.max(start + count);
            for block in start..start + count {
                selected.excluded[block / WORD] &= !(1 << (block % WORD));
            }
            for (j, earlier) in requests[..=i].iter().enumerate() {
                if earlier.release as usize == i + 1 {
                    self.mark(
                        starts[j] as usize,
                        (earlier.bytes as usize).div_ceil(UNIT),
                        false,
                    );
                }
            }
        }
        selected.count_segments();
        Ok(selected)
    }
}

impl Window {
    fn count_segments(&mut self) {
        self.segments = 0;
        let mut inside = false;
        for i in self.start..self.end {
            let used = self.excluded[i / WORD] & (1 << (i % WORD)) == 0;
            self.segments += usize::from(used && !inside);
            inside = used;
        }
    }
}

impl Heap {
    pub fn begin_trace(&self) {
        self.with_map(|map| map.trace.active = true);
    }

    pub fn end_trace(&self) -> Trace {
        let trace = self.with_map(|map| core::mem::replace(&mut map.trace, Trace::new()));
        assert!(trace.active);
        trace
    }

    // Each trial starts with the same bitmap. Keep the union of all
    // touched intervals only if every candidate fits. Each first-fit
    // choice is still available in the union and no earlier free slot
    // can have been introduced. This is conditional on a complete model.
    #[cfg(any(feature = "endurance", test))]
    pub fn alternatives(&self, candidates: &[&[Request]]) -> Result<Reservation<'_>, Refusal> {
        for requests in candidates {
            Self::validate(requests)?;
        }
        self.with_map(|map| {
            if map.spare.active || map.window.is_some() {
                return Err(Refusal::Busy);
            }
            let mut combined: Option<Window> = None;
            let saved = map.bits;
            for requests in candidates {
                let next = map.simulate(self.base(), requests);
                map.bits = saved;
                let next = next?;
                if let Some(ref mut window) = combined {
                    window.start = window.start.min(next.start);
                    window.end = window.end.max(next.end);
                    for (a, b) in window.excluded.iter_mut().zip(next.excluded) {
                        *a &= b;
                    }
                } else {
                    combined = Some(next);
                }
            }
            let mut window = combined.ok_or(Refusal::Invalid)?;
            window.count_segments();
            map.window = Some(window);
            Ok(Reservation(self))
        })
    }

    fn validate(requests: &[Request]) -> Result<(), Refusal> {
        if requests.is_empty()
            || requests.len() > MAX
            || requests.iter().enumerate().any(|(i, r)| {
                r.bytes == 0
                    || !r.align.is_power_of_two()
                    || (r.release != 0 && !(i + 1..=requests.len()).contains(&(r.release as usize)))
            })
        {
            return Err(Refusal::Invalid);
        }
        Ok(())
    }

    pub fn planned(&self, requests: &[Request]) -> Result<Reservation<'_>, Refusal> {
        Self::validate(requests)?;
        self.with_map(|map| {
            #[cfg(any(test, feature = "joint"))]
            if map.spare.active {
                return Err(Refusal::Busy);
            }
            if map.window.is_some() {
                return Err(Refusal::Busy);
            }
            let original = map.bits;
            let result = map.simulate(self.base(), requests);
            map.bits = original;
            map.window = Some(result?);
            Ok(Reservation(self))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuse_after_release_preserves_neighbors_and_restricts_the_union() {
        let heap = Heap::new();
        let req = Request {
            bytes: 32,
            align: 16,
            release: 1,
        };
        let later = Request { release: 0, ..req };
        let layout = Layout::from_size_align(32, 16).unwrap();
        // SAFETY: Both successful allocations are freed with the original layout.
        unsafe {
            heap.begin_trace();
            let window = heap.planned(&[req, later]).unwrap();
            assert_eq!(heap.space(), (32, 32));
            let a = heap.alloc(layout);
            assert!(!a.is_null());
            heap.dealloc(a, layout);
            let b = heap.alloc(layout);
            assert_eq!(b, a);
            assert!(heap.alloc(layout).is_null());
            assert_eq!(heap.end_trace().requests(), &[req, later]);
            drop(window);
            heap.dealloc(b, layout);
        }
        assert_eq!(heap.space(), (BYTES, BYTES));
    }

    #[test]
    fn invalid_or_unplaceable_traces_leave_heap_and_counters_untouched() {
        let heap = Heap::new();
        let req = Request {
            bytes: (BYTES / 2 + 1) as u16,
            align: 16,
            release: 0,
        };
        let before = heap.usage();
        assert_eq!(heap.planned(&[req, req]).err(), Some(Refusal::Total));
        for invalid in [
            Request { align: 3, ..req },
            Request { release: 2, ..req },
            Request { bytes: 0, ..req },
        ] {
            assert_eq!(heap.planned(&[invalid]).err(), Some(Refusal::Invalid));
        }
        assert_eq!(heap.usage(), before);
        assert_eq!(heap.space(), (BYTES, BYTES));
    }

    #[test]
    fn alternate_windows_share_slots_and_reject_as_a_unit() {
        let heap = Heap::new();
        let req = |bytes| Request {
            bytes,
            align: 8,
            release: 0,
        };
        let small = [req(48)];
        let large = [req(16), req(64)];
        let fails = [req((BYTES / 2 + 1) as u16); 2];
        assert_eq!(heap.alternatives(&[]).err(), Some(Refusal::Invalid));
        assert_eq!(
            heap.alternatives(&[&small, &fails]).err(),
            Some(Refusal::Total)
        );
        assert_eq!(heap.space(), (BYTES, BYTES));
        let guard = heap.alternatives(&[&small, &large]).unwrap();
        assert_eq!(heap.space(), (80, 80));
        assert_eq!(heap.alternatives(&[&large]).err(), Some(Refusal::Busy));
        drop(guard);
        assert_eq!(heap.space(), (BYTES, BYTES));
    }
}
