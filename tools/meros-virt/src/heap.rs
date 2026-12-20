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
}

impl Map {
    fn find(&self, base: *mut u8, blocks: usize, align: usize) -> Option<usize> {
        let mut start = 0;
        let last = BLOCKS.checked_sub(blocks)?;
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
