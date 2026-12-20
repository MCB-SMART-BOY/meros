//! A first-fit allocator for the single-hart firmware fixture.
//! The arena contains only payloads. A separate bit per 16 bytes marks
//! occupied blocks, so freeing neighboring runs coalesces them automatically.
use core::{
    alloc::{GlobalAlloc, Layout},
    cell::UnsafeCell,
    mem::MaybeUninit,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

pub const BYTES: usize = include!(concat!(env!("OUT_DIR"), "/heap_bytes.rs"));
const UNIT: usize = 16;
const BLOCKS: usize = BYTES / UNIT;
const WORD: usize = usize::BITS as usize;
const _: () = assert!(BLOCKS.is_multiple_of(WORD));

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Usage {
    pub live: usize,
    pub occupied: usize,
    pub peak: usize,
    pub peak_occupied: usize,
    pub allocated: usize,
    pub freed: usize,
    pub denied: usize,
    pub last_denied: usize,
}

#[cfg(any(test, feature = "planned"))]
#[path = "heap/planner.rs"]
pub mod planner;

#[cfg(any(test, feature = "joint"))]
#[path = "heap/spare.rs"]
mod spare;

struct Map {
    #[cfg(any(test, feature = "joint"))]
    spare: spare::Band,
    #[cfg(any(test, feature = "planned"))]
    trace: planner::Trace,
    bits: [usize; BLOCKS / WORD],
    usage: Usage,
    #[cfg(any(test, feature = "admission"))]
    window: Option<Window>,
    #[cfg(any(test, feature = "allocation"))]
    countdown: usize,
}

impl Map {
    fn free(&self, i: usize) -> bool {
        #[cfg(any(test, feature = "joint"))]
        if self.spare.blocks.iter().any(|run| run.contains(&i)) {
            return false;
        }
        let bits = self.bits[i / WORD];
        #[cfg(any(test, feature = "allocation"))]
        let bits = bits | self.window.as_ref().map_or(0, |w| w.excluded[i / WORD]);
        bits & (1 << (i % WORD)) == 0
    }

    fn limits(&self) -> (usize, usize) {
        #[cfg(any(test, feature = "admission"))]
        if let Some(w) = &self.window {
            return (w.start, w.end);
        }
        (0, BLOCKS)
    }

    fn find(&self, base: *mut u8, blocks: usize, align: usize) -> Option<usize> {
        let (mut start, limit) = self.limits();
        let last = limit.checked_sub(blocks)?;
        while start <= last {
            let pad = base.wrapping_add(start * UNIT).align_offset(align);
            // The arena is aligned to UNIT. For align > UNIT any
            // additional padding is an integral number of blocks.
            if pad > (last - start) * UNIT {
                return None;
            }
            start += pad / UNIT;
            if let Some(taken) = (start..start + blocks).find(|&i| !self.free(i)) {
                start = taken + 1;
            } else {
                return Some(start);
            }
        }
        None
    }

    fn mark(&mut self, start: usize, blocks: usize, in_use: bool) {
        for i in start..start + blocks {
            let mask = 1 << (i % WORD);
            if in_use {
                self.bits[i / WORD] |= mask;
            } else {
                self.bits[i / WORD] &= !mask;
            }
        }
    }
}

#[repr(C, align(16))]
struct Arena(UnsafeCell<MaybeUninit<[u8; BYTES]>>);

pub struct Heap {
    busy: AtomicBool,
    map: UnsafeCell<Map>,
    arena: Arena,
}

// SAFETY: The map is accessed only under the lock. The arena is accessed
// via disjoint client allocations, never by a shared reference to its bytes.
unsafe impl Sync for Heap {}

impl Heap {
    pub const fn new() -> Self {
        Self {
            busy: AtomicBool::new(false),
            map: UnsafeCell::new(Map {
                #[cfg(any(test, feature = "joint"))]
                spare: spare::Band::EMPTY,
                bits: [0; BLOCKS / WORD],
                #[cfg(any(test, feature = "planned"))]
                trace: planner::Trace::new(),
                #[cfg(any(test, feature = "admission"))]
                window: None,
                #[cfg(any(test, feature = "allocation"))]
                countdown: 0,
                usage: Usage {
                    live: 0,
                    occupied: 0,
                    peak: 0,
                    peak_occupied: 0,
                    allocated: 0,
                    freed: 0,
                    denied: 0,
                    last_denied: 0,
                },
            }),
            arena: Arena(UnsafeCell::new(MaybeUninit::uninit())),
        }
    }

    fn base(&self) -> *mut u8 {
        self.arena.0.get().cast()
    }

    // No interrupts, allocation, formatting, panic or nested lock here.
    fn with_map<T>(&self, f: impl FnOnce(&mut Map) -> T) -> T {
        while self.busy.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        // SAFETY: The lock grants exclusive access until release. The
        // closure cannot return a reference into the map.
        let value = f(unsafe { &mut *self.map.get() });
        self.busy.store(false, Ordering::Release);
        value
    }

    // One-shot refusal, counted from this point only. Zero cancels it.
    #[cfg(any(test, feature = "allocation"))]
    pub fn deny_nth(&self, n: usize) {
        self.with_map(|map| map.countdown = n);
    }

    pub fn usage(&self) -> Usage {
        self.with_map(|map| map.usage)
    }
}

// SAFETY: Layout requires a power-of-two alignment and the GlobalAlloc
// caller supplies a nonzero size. find checks the entire aligned run,
// and mark reserves it atomically with respect to all other operations.
// A deallocation uses the original base pointer and layout exactly once.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let blocks = layout.size().div_ceil(UNIT);
        self.with_map(|map| {
            #[cfg(any(test, feature = "allocation"))]
            let inject = {
                let refuse = map.countdown == 1;
                map.countdown = map.countdown.saturating_sub(1);
                refuse
            };
            #[cfg(not(any(test, feature = "allocation")))]
            let inject = false;
            let primary = map
                .find(self.base(), blocks, layout.align())
                .filter(|_| !inject);
            #[cfg(not(any(test, feature = "joint")))]
            let start = primary;
            #[cfg(any(test, feature = "joint"))]
            let start = primary.or_else(|| map.rescue(self.base(), layout, blocks, inject));
            let Some(start) = start else {
                map.usage.denied = map.usage.denied.saturating_add(1);
                map.usage.last_denied = layout.size();
                return ptr::null_mut();
            };
            #[cfg(any(test, feature = "planned"))]
            map.trace.record(start, layout);
            map.mark(start, blocks, true);
            #[cfg(any(test, feature = "admission"))]
            if let Some(w) = &mut map.window
                && primary.is_some()
            {
                w.span = w.span.max((start + blocks - w.start) * UNIT);
            }
            let usage = &mut map.usage;
            usage.live += layout.size();
            usage.occupied += blocks * UNIT;
            usage.peak = usage.peak.max(usage.live);
            usage.peak_occupied = usage.peak_occupied.max(usage.occupied);
            usage.allocated = usage.allocated.saturating_add(1);
            self.base().wrapping_add(start * UNIT)
        })
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        let start = (pointer.addr() - self.base().addr()) / UNIT;
        let blocks = layout.size().div_ceil(UNIT);
        self.with_map(|map| {
            #[cfg(any(test, feature = "planned"))]
            map.trace.release(start);
            map.mark(start, blocks, false);
            map.usage.live -= layout.size();
            map.usage.occupied -= blocks * UNIT;
            map.usage.freed = map.usage.freed.saturating_add(1);
        });
    }
}

// Only the admission experiment and the host tests use a bounded write window.
// Single hart, no interrupts. While the guard lives, primary allocations
// stay in the selected intervals. Only joint can arm a disjoint spare.
// Deallocation still works across the whole arena (e.g. on commit).
#[cfg(any(test, feature = "admission"))]
mod reservation {
    use super::*;

    pub(super) struct Window {
        pub start: usize,
        pub end: usize,
        pub span: usize,
        #[cfg(any(test, feature = "allocation"))]
        pub excluded: [usize; BLOCKS / WORD],
        #[cfg(any(test, feature = "allocation"))]
        pub segments: usize,
    }

    #[derive(Debug, PartialEq, Eq)]
    pub enum Refusal {
        Total,
        Fragmented,
        Busy,
        #[cfg(any(test, feature = "planned"))]
        Invalid,
        #[cfg(all(feature = "planned", not(test)))]
        Unknown,
        #[cfg(all(feature = "planned", not(test)))]
        Mismatch,
    }

    pub struct Reservation<'a>(pub(super) &'a Heap);

    impl Reservation<'_> {
        #[cfg(any(test, feature = "allocation"))]
        pub fn segments(&self) -> usize {
            self.0.with_map(|map| map.window.as_ref().unwrap().segments)
        }

        // Highest end offset reached during this reservation, in bytes.
        pub fn span(&self) -> usize {
            self.0.with_map(|map| map.window.as_ref().unwrap().span)
        }
    }

    impl Drop for Reservation<'_> {
        fn drop(&mut self) {
            self.0.with_map(|map| map.window = None);
        }
    }

    impl Heap {
        // Available bytes and largest run for align <= UNIT. During a
        // reservation only the blocks usable by this write are counted.
        pub fn space(&self) -> (usize, usize) {
            self.with_map(|map| {
                let mut run = 0;
                let mut largest = 0;
                let mut free = 0;
                let (start, end) = map.limits();
                for i in start..end {
                    if map.free(i) {
                        free += UNIT;
                        run += UNIT;
                        largest = largest.max(run);
                    } else {
                        run = 0;
                    }
                }
                (free, largest)
            })
        }

        pub fn reserve(&self, bytes: usize) -> Result<Reservation<'_>, Refusal> {
            self.open_window(bytes, false)
        }

        #[cfg(any(test, feature = "allocation"))]
        pub fn segmented(&self, bytes: usize) -> Result<Reservation<'_>, Refusal> {
            self.open_window(bytes, true)
        }

        fn open_window(&self, bytes: usize, segmented: bool) -> Result<Reservation<'_>, Refusal> {
            self.with_map(|map| {
                #[cfg(any(test, feature = "joint"))]
                if map.spare.active {
                    return Err(Refusal::Busy);
                }
                if map.window.is_some() {
                    return Err(Refusal::Busy);
                }
                if bytes == 0 || bytes > BYTES - map.usage.occupied {
                    return Err(Refusal::Total);
                }
                let blocks = bytes.div_ceil(UNIT);
                #[cfg(any(test, feature = "allocation"))]
                if segmented {
                    // Admit the first "blocks" free slots. The snapshot excludes
                    // pre-existing objects even if the transaction frees them.
                    let mut remaining = blocks;
                    let mut start = BLOCKS;
                    let mut end = 0;
                    let mut segments = 0;
                    for i in 0..BLOCKS {
                        if map.bits[i / WORD] & (1 << (i % WORD)) == 0 {
                            if i != end || remaining == blocks {
                                segments += 1;
                            }
                            start = start.min(i);
                            end = i + 1;
                            remaining -= 1;
                            if remaining == 0 {
                                break;
                            }
                        }
                    }
                    map.window = Some(Window {
                        start,
                        end,
                        span: 0,
                        excluded: map.bits,
                        segments,
                    });
                    return Ok(Reservation(self));
                }
                #[cfg(not(any(test, feature = "allocation")))]
                let _ = segmented;
                let start = map
                    .find(self.base(), blocks, UNIT)
                    .ok_or(Refusal::Fragmented)?;
                map.window = Some(Window {
                    start,
                    end: start + blocks,
                    span: 0,
                    #[cfg(any(test, feature = "allocation"))]
                    excluded: [0; BLOCKS / WORD],
                    #[cfg(any(test, feature = "allocation"))]
                    segments: 1,
                });
                Ok(Reservation(self))
            })
        }
    }
}
#[cfg(all(feature = "planned", not(test)))]
pub use reservation::Refusal;
#[cfg(any(test, feature = "admission"))]
use reservation::Window;

#[cfg(test)]
mod window_tests {
    use super::{reservation::Refusal, *};

    #[test]
    fn segments_do_not_join_through_a_freed_gap_or_spill_past_the_budget() {
        let heap = Heap::new();
        let q = BYTES / 4;
        let quarter = Layout::from_size_align(q, UNIT).unwrap();
        let big = Layout::from_size_align(q + UNIT, UNIT).unwrap();
        // SAFETY: Each returned region is disjoint and freed with its original layout.
        unsafe {
            let first = heap.alloc(quarter);
            let gap = heap.alloc(quarter);
            assert!(!first.is_null() && !gap.is_null());
            heap.dealloc(first, quarter);
            let reservation = heap.segmented(2 * q).unwrap();
            assert_eq!(reservation.segments(), 2);
            heap.dealloc(gap, quarter);
            assert_eq!(heap.space(), (2 * q, q));
            assert!(heap.alloc(big).is_null());
            let a = heap.alloc(quarter);
            let b = heap.alloc(quarter);
            assert_eq!(a, first);
            assert_eq!(b, first.wrapping_add(2 * q));
            assert!(heap.alloc(quarter).is_null());
            assert_eq!(reservation.span(), 3 * q);
            drop(reservation);
            heap.dealloc(a, quarter);
            heap.dealloc(b, quarter);
            assert_eq!(heap.space(), (BYTES, BYTES));
        }
    }

    #[test]
    fn fault_is_one_shot_and_can_be_cancelled() {
        let heap = Heap::new();
        let layout = Layout::from_size_align(UNIT, UNIT).unwrap();
        heap.deny_nth(2);
        for i in 1..=4 {
            if i == 4 {
                heap.deny_nth(1);
                heap.deny_nth(0);
            }
            // SAFETY: Every successful allocation is released immediately.
            unsafe {
                let p = heap.alloc(layout);
                assert_eq!(p.is_null(), i == 2);
                if !p.is_null() {
                    heap.dealloc(p, layout);
                }
            }
        }
        assert_eq!(heap.usage().denied, 1);
        assert_eq!(heap.space(), (BYTES, BYTES));
    }

    #[test]
    fn reservation_only_admits_contiguous_free_blocks_and_never_spills() {
        let heap = Heap::new();
        let q = BYTES / 4;
        let quarter = Layout::from_size_align(q, UNIT).unwrap();
        let small = Layout::from_size_align(1, 1).unwrap();
        // SAFETY: All successful allocations are checked, used within bounds
        // and returned exactly once with their original layout.
        unsafe {
            let a = heap.alloc(quarter);
            let b = heap.alloc(quarter);
            let c = heap.alloc(quarter);
            assert!(!a.is_null() && !b.is_null() && !c.is_null());
            heap.dealloc(b, quarter);
            assert_eq!(heap.space(), (2 * q, q));
            assert_eq!(heap.reserve(3 * q).err(), Some(Refusal::Total));
            assert_eq!(heap.reserve(2 * q).err(), Some(Refusal::Fragmented));
            let reservation = heap.reserve(q).unwrap();
            assert_eq!(heap.reserve(1).err(), Some(Refusal::Busy));
            assert_eq!(reservation.span(), 0);
            let write = heap.alloc(quarter);
            assert_eq!(write, b);
            write.write(42);
            heap.dealloc(a, quarter);
            assert!(heap.alloc(small).is_null());
            assert_eq!(reservation.span(), q);
            drop(reservation);
            let next = heap.alloc(quarter);
            assert_eq!(next, a);
            assert_eq!(write.read(), 42);
            heap.dealloc(next, quarter);
            heap.dealloc(write, quarter);
            heap.dealloc(c, quarter);
            assert_eq!(heap.space(), (BYTES, BYTES));
        }
    }
}
