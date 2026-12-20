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

struct Map {
    bits: [usize; BLOCKS / WORD],
    usage: Usage,
    #[cfg(any(test, feature = "admission"))]
    window: Option<Window>,
}

impl Map {
    fn find(&self, base: *mut u8, blocks: usize, align: usize) -> Option<usize> {
        #[cfg(any(test, feature = "admission"))]
        let (mut start, limit) = self
            .window
            .as_ref()
            .map_or((0, BLOCKS), |w| (w.start, w.end));
        #[cfg(not(any(test, feature = "admission")))]
        let (mut start, limit) = (0, BLOCKS);
        let last = limit.checked_sub(blocks)?;
        while start <= last {
            let pad = base.wrapping_add(start * UNIT).align_offset(align);
            // The arena is aligned to UNIT. For align > UNIT any
            // additional padding is an integral number of blocks.
            if pad > (last - start) * UNIT {
                return None;
            }
            start += pad / UNIT;
            if let Some(taken) =
                (start..start + blocks).find(|i| self.bits[i / WORD] & (1 << (i % WORD)) != 0)
            {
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
                bits: [0; BLOCKS / WORD],
                #[cfg(any(test, feature = "admission"))]
                window: None,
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
            let Some(start) = map.find(self.base(), blocks, layout.align()) else {
                map.usage.denied = map.usage.denied.saturating_add(1);
                map.usage.last_denied = layout.size();
                return ptr::null_mut();
            };
            map.mark(start, blocks, true);
            #[cfg(any(test, feature = "admission"))]
            if let Some(w) = &mut map.window {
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
            map.mark(start, blocks, false);
            map.usage.live -= layout.size();
            map.usage.occupied -= blocks * UNIT;
            map.usage.freed = map.usage.freed.saturating_add(1);
        });
    }
}

// Only the admission experiment and the host tests use a bounded write window.
// Single hart, no interrupts. While the guard lives, *all* new allocations
// by this hart are restricted to a previously free contiguous interval.
// Deallocation still works across the whole arena (e.g. on commit).
#[cfg(any(test, feature = "admission"))]
mod reservation {
    use super::*;

    pub(super) struct Window {
        pub start: usize,
        pub end: usize,
        pub span: usize,
    }

    #[derive(Debug, PartialEq, Eq)]
    pub enum Refusal {
        Total,
        Fragmented,
        Busy,
    }

    pub struct Reservation<'a>(&'a Heap);

    impl Reservation<'_> {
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
        // Physical free bytes and the largest contiguous run for align <= UNIT.
        pub fn space(&self) -> (usize, usize) {
            self.with_map(|map| {
                let mut run = 0;
                let mut largest = 0;
                for i in 0..BLOCKS {
                    if map.bits[i / WORD] & (1 << (i % WORD)) == 0 {
                        run += UNIT;
                        largest = largest.max(run);
                    } else {
                        run = 0;
                    }
                }
                (BYTES - map.usage.occupied, largest)
            })
        }

        pub fn reserve(&self, bytes: usize) -> Result<Reservation<'_>, Refusal> {
            self.with_map(|map| {
                if map.window.is_some() {
                    return Err(Refusal::Busy);
                }
                if bytes == 0 || bytes > BYTES - map.usage.occupied {
                    return Err(Refusal::Total);
                }
                let blocks = bytes.div_ceil(UNIT);
                let start = map
                    .find(self.base(), blocks, UNIT)
                    .ok_or(Refusal::Fragmented)?;
                map.window = Some(Window {
                    start,
                    end: start + blocks,
                    span: 0,
                });
                Ok(Reservation(self))
            })
        }
    }
}
#[cfg(any(test, feature = "admission"))]
use reservation::Window;

#[cfg(test)]
mod window_tests {
    use super::{reservation::Refusal, *};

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
