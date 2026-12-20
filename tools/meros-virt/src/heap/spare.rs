//! A single-hart secondary allocation path carved from the same heap.
//! Live rescue allocations (including rebuilt indexes) stay in the ordinary
//! bitmap when protection is dropped. A spill never counts as a null return.
use super::{reservation::Refusal, *};
use core::ops::Range;

pub(super) struct Band {
    pub(super) active: bool,
    pub(super) blocks: [Range<usize>; 2],
    enabled: bool,
    persistent: bool,
    stats: Stats,
}

impl Band {
    // Keep the whole arena zero-initialized in .bss, including its tag.
    pub(super) const EMPTY: Self = Self {
        active: false,
        blocks: [0..0, 0..0],
        enabled: false,
        persistent: false,
        stats: Stats {
            failed: 0,
            first: 0,
            served: 0,
            peak: 0,
        },
    };
}

#[derive(Default, Clone, Copy)]
pub struct Stats {
    pub failed: usize,
    pub first: usize,
    pub served: usize,
    pub peak: usize,
}

pub struct Guard<'a>(&'a Heap);

impl Guard<'_> {
    // Keep the spare inaccessible until the protected phase starts.
    pub fn arm(&self, nth: usize, persistent: bool) {
        self.0.with_map(|map| {
            let band = &mut map.spare;
            band.enabled = true;
            band.persistent = persistent;
            map.countdown = nth;
        });
    }

    #[cfg(any(feature = "endurance", test))]
    pub fn occupied(&self) -> usize {
        self.0.with_map(|map| {
            map.spare
                .blocks
                .iter()
                .cloned()
                .flatten()
                .filter(|&i| map.bits[i / WORD] & (1 << (i % WORD)) != 0)
                .count()
                * UNIT
        })
    }

    // All requests here are aligned to at most UNIT. Count neither
    // future frees nor the primary path as available for restoring indexes.
    #[cfg(any(feature = "endurance", test))]
    pub fn fits(&self, requests: &[usize]) -> bool {
        self.simulate(requests, false)
    }

    // This fixture knows that *all* surviving rescue objects belong to
    // the one restored edge. Its next delete first copies the bindings
    // and then frees the original before pushing the undo record.
    #[cfg(any(feature = "endurance", test))]
    pub fn fits_replace(&self, requests: &[usize]) -> bool {
        self.simulate(requests, true)
    }

    #[cfg(any(feature = "endurance", test))]
    fn simulate(&self, requests: &[usize], replace: bool) -> bool {
        self.0.with_map(|map| {
            let mut bits = map.bits;
            for (n, &size) in requests.iter().enumerate() {
                if n == 1 && replace {
                    for (word, old) in bits.iter_mut().zip(map.bits) {
                        *word &= !old;
                    }
                }
                let count = size.div_ceil(UNIT);
                if count == 0 {
                    return false;
                }
                let start = map.spare.blocks.iter().find_map(|run| {
                    let last = run.end.checked_sub(count)?;
                    (run.start..=last)
                        .find(|&i| (i..i + count).all(|j| bits[j / WORD] & (1 << (j % WORD)) == 0))
                });
                let Some(first) = start else { return false };
                for i in first..first + count {
                    bits[i / WORD] |= 1 << (i % WORD);
                }
            }
            true
        })
    }

    pub fn stats(&self) -> Stats {
        self.0.with_map(|map| map.spare.stats)
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.with_map(|map| {
            map.countdown = 0;
            map.spare = Band::EMPTY;
        });
    }
}

impl Heap {
    #[cfg(all(feature = "joint", not(test)))]
    pub fn gaps(&self) -> impl Iterator<Item = usize> {
        let bits = self.with_map(|map| map.bits);
        let mut next = 0;
        core::iter::from_fn(move || {
            let free = |i: usize| bits[i / WORD] & (1 << (i % WORD)) == 0;
            let first = (next..BLOCKS).find(|&i| free(i))?;
            next = (first + 1..BLOCKS).find(|&i| !free(i)).unwrap_or(BLOCKS);
            Some((next - first) * UNIT)
        })
    }

    pub fn spilled(&self) -> bool {
        self.with_map(|map| map.spare.stats.served != 0)
    }

    // Claim a free aligned run outside the existing window. A zero-byte
    // guard is the negative control, with the same primary fault schedule.
    pub fn spare(&self, bytes: usize) -> Result<Guard<'_>, Refusal> {
        self.spare_parts([bytes, 0])
    }

    pub fn spare_parts(&self, parts: [usize; 2]) -> Result<Guard<'_>, Refusal> {
        self.with_map(|map| {
            if map.spare.active {
                return Err(Refusal::Busy);
            }
            let mut runs = [0..0, 0..0];
            for (n, bytes) in parts.into_iter().enumerate() {
                let blocks = bytes.div_ceil(UNIT);
                if blocks > BLOCKS {
                    return Err(Refusal::Total);
                }
                let mut start = BLOCKS;
                if blocks != 0 {
                    let mut count = 0;
                    let mut available = 0;
                    for i in (0..BLOCKS).rev() {
                        let mask = 1 << (i % WORD);
                        let reserved = map.window.as_ref().is_some_and(|w| {
                            (w.start..w.end).contains(&i) && w.excluded[i / WORD] & mask == 0
                        });
                        if !reserved && !runs[0].contains(&i) && map.bits[i / WORD] & mask == 0 {
                            count += 1;
                            available += 1;
                            if count == blocks {
                                start = i;
                                break;
                            }
                        } else {
                            count = 0;
                        }
                    }
                    if start == BLOCKS {
                        return Err(if available < blocks {
                            Refusal::Total
                        } else {
                            Refusal::Fragmented
                        });
                    }
                }
                runs[n] = start..start + blocks;
            }
            map.spare = Band {
                blocks: runs,
                active: true,
                ..Band::EMPTY
            };
            Ok(Guard(self))
        })
    }
}

impl Map {
    pub(super) fn rescue(
        &mut self,
        base: *mut u8,
        layout: Layout,
        blocks: usize,
        injected: bool,
    ) -> Option<usize> {
        let band = &mut self.spare;
        if !band.enabled {
            return None;
        }
        if injected && band.persistent {
            self.countdown = 1;
        }
        let stats = &mut band.stats;
        if stats.failed == 0 {
            stats.first = layout.size();
        }
        stats.failed = stats.failed.saturating_add(1);
        let vacant = |i: usize| self.bits[i / WORD] & (1 << (i % WORD)) == 0;
        let start = band.blocks.iter().find_map(|run| {
            let last = run.end.checked_sub(blocks)?;
            (run.start..=last).find(|&i| {
                base.wrapping_add(i * UNIT).align_offset(layout.align()) == 0
                    && (i..i + blocks).all(vacant)
            })
        })?;
        stats.served = stats.served.saturating_add(1);
        let occupied = band
            .blocks
            .clone()
            .into_iter()
            .flatten()
            .filter(|&i| !vacant(i))
            .count();
        stats.peak = stats.peak.max((occupied + blocks) * UNIT);
        Some(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rescue_does_not_overlap_the_window_or_lose_live_blocks_on_drop() {
        let heap = Heap::new();
        let amount = BYTES / 2;
        let layout = Layout::from_size_align(amount, UNIT).unwrap();
        let window = heap.reserve(amount).unwrap();
        assert_eq!(heap.spare(amount + UNIT).err(), Some(Refusal::Total));
        let guard = heap.spare(amount).unwrap();
        assert_eq!(heap.spare(1).err(), Some(Refusal::Busy));
        assert_eq!(heap.space(), (amount, amount));
        guard.arm(1, true);
        // SAFETY: Both disjoint successful allocations are freed with the original layout.
        unsafe {
            let x = heap.alloc(layout);
            assert!(!x.is_null() && heap.spilled());
            x.write(42);
            assert!(heap.alloc(layout).is_null());
            assert_eq!((guard.stats().served, guard.stats().failed), (1, 2));
            drop(guard);
            let y = heap.alloc(layout);
            assert!(!y.is_null() && y != x);
            y.write(21);
            assert_eq!(x.read(), 42);
            drop(window);
            assert!(heap.alloc(layout).is_null());
            heap.dealloc(x, layout);
            heap.dealloc(y, layout);
        }
        assert_eq!(heap.space(), (BYTES, BYTES));
    }
    #[test]
    fn spare_segments_are_disjoint_and_reclaimable() {
        let heap = Heap::new();
        let layout = Layout::from_size_align(UNIT, UNIT).unwrap();
        let guard = heap.spare_parts([UNIT, UNIT]).unwrap();
        guard.arm(1, true);
        // SAFETY: Only dereference non-null regions until their matching deallocation.
        unsafe {
            let a = heap.alloc(layout);
            let b = heap.alloc(layout);
            assert!(!a.is_null() && !b.is_null() && a != b);
            assert!(heap.alloc(layout).is_null());
            heap.dealloc(a, layout);
            let c = heap.alloc(layout);
            assert_eq!(a, c);
            heap.dealloc(b, layout);
            heap.dealloc(c, layout);
        }
        assert_eq!(guard.stats().peak, UNIT * 2);
        drop(guard);
        assert_eq!(heap.space(), (BYTES, BYTES));
    }

    #[test]
    fn real_primary_exhaustion_and_late_arming_are_distinct() {
        let heap = Heap::new();
        let unit = Layout::from_size_align(UNIT, UNIT).unwrap();
        let guard = heap.spare(BYTES).unwrap();
        assert_eq!(heap.space(), (0, 0));
        // SAFETY: The successful allocation is freed with its original layout.
        unsafe {
            assert!(heap.alloc(unit).is_null());
            guard.arm(0, false);
            let x = heap.alloc(unit);
            assert!(!x.is_null());
            assert_eq!(guard.stats().peak, UNIT);
            heap.dealloc(x, unit);
        }
        drop(guard);
        assert_eq!(heap.space(), (BYTES, BYTES));
    }

    #[test]
    fn old_bindings_must_survive_the_copy_and_release_before_the_next_log() {
        let sequence = [48, 480, 104, 456, 456];
        for first in [592, 640, 688] {
            let heap = Heap::new();
            let guard = heap.spare_parts([first, 928]).unwrap();
            assert_eq!(guard.fits(&sequence), first >= 640);
            if first < 640 {
                continue;
            }
            guard.arm(1, true);
            let layouts = sequence.map(|n| Layout::from_size_align(n, 8).unwrap());
            // SAFETY: allocate each item once and free it with the original layout.
            unsafe {
                let starts = layouts.map(|layout| heap.alloc(layout));
                assert!(starts.iter().all(|p| !p.is_null()));
                heap.dealloc(starts[1], layouts[1]);
                assert_eq!(guard.occupied(), 1088);
                assert!(!guard.fits(&sequence));
                assert_eq!(guard.fits_replace(&sequence), first == 688);
                assert_eq!(guard.occupied(), 1088);
                for i in [0, 2, 3, 4] {
                    heap.dealloc(starts[i], layouts[i]);
                }
            }
            assert_eq!(guard.occupied(), 0);
        }
    }
}
