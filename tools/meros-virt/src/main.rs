#![no_std]
#![no_main]

// One hart, QEMU virt, M-mode, DRAM loaded directly from ELF. No interrupts.
use core::{
    alloc::{GlobalAlloc, Layout},
    arch::global_asm,
    cell::UnsafeCell,
    fmt::{self, Write},
    panic::PanicInfo,
    ptr,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};
use meros::{
    DefaultMerosCore, MerosError, Multiplicity::ExactlyOne, Provenance, QueryEngine, RoleTarget,
    query::Query,
};

global_asm!(
    r#"
    .section .text.init, "ax"
    .global _start
    .type _start, @function
_start:
    .option push
    .option norelax
    la gp, __global_pointer$
    la sp, __stack_top
    .option pop
    li t0, 0x6000
    csrs mstatus, t0
    la t0, __bss_start
    la t1, __bss_end
1:  bgeu t0, t1, 2f
    sd zero, 0(t0)
    addi t0, t0, 8
    j 1b
2:  call boot
"#
);

const BYTES: usize = 64 * 1024;
struct Heap {
    next: AtomicUsize,
    arena: UnsafeCell<[u8; BYTES]>,
}

// SAFETY: Only the allocator accesses the arena. Each reservation is disjoint
// and never reused for the lifetime of this single-shot program.
unsafe impl Sync for Heap {}

// SAFETY: The monotonic cursor reserves aligned, in-bounds byte ranges. No
// panics or recursive allocations, and exhaustion returns a null pointer.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let base = self.arena.get().cast::<u8>();
        let mut offset = self.next.load(Relaxed);
        loop {
            let padding = base.wrapping_add(offset).align_offset(layout.align());
            let Some(end) = offset
                .checked_add(padding)
                .and_then(|n| n.checked_add(layout.size()))
            else {
                return ptr::null_mut();
            };
            if end > BYTES {
                return ptr::null_mut();
            }
            match self
                .next
                .compare_exchange_weak(offset, end, Relaxed, Relaxed)
            {
                Ok(_) => return base.wrapping_add(end - layout.size()),
                Err(new) => offset = new,
            }
        }
    }

    unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}
}

#[global_allocator]
static HEAP: Heap = Heap {
    next: AtomicUsize::new(0),
    arena: UnsafeCell::new([0; BYTES]),
};

struct Serial;
impl Write for Serial {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let uart = ptr::without_provenance_mut::<u8>(0x1000_0000);
        for byte in s.bytes() {
            // SAFETY: QEMU virt maps UART0 here. Register 5 bit 5 is TX ready.
            unsafe {
                while uart.wrapping_add(5).read_volatile() & 0x20 == 0 {}
                uart.write_volatile(byte);
            }
        }
        Ok(())
    }
}

fn finish(ok: bool) -> ! {
    let status = if ok { 0x5555 } else { 0x1_3333 };
    // SAFETY: QEMU virt maps the SiFive test device here, 32-bit aligned.
    unsafe { ptr::without_provenance_mut::<u32>(0x10_0000).write_volatile(status) };
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    let _ = writeln!(Serial, "PANIC");
    finish(false)
}

fn exercise() -> Result<bool, MerosError> {
    let mut core = DefaultMerosCore::default();
    let store = core.store_mut();
    store.register_type::<u64>("node")?;
    store.register_schema(
        "path",
        [
            ("from", RoleTarget::Any, ExactlyOne),
            ("to", RoleTarget::Any, ExactlyOne),
        ],
    )?;
    let a = store.insert(11_u64, Provenance::Declared)?;
    let b = store.insert(22_u64, Provenance::Declared)?;
    let edge = store
        .insert_relation("path", &[("from", a), ("to", b)], Provenance::Observed)?
        .object_id();
    let view = Query::new(core.store());
    let direct = view.involving_role("path", "to", b)?.eq([edge]);
    let indexed = core.query().involving_role(core.store(), "path", "to", b)?;
    let _ = writeln!(
        Serial,
        "from={a} to={b} edge={edge} direct={direct} indexed_count={}",
        indexed.len()
    );
    Ok(*view.get::<u64>(a)? == 11 && *view.get::<u64>(b)? == 22 && direct && indexed == [edge])
}

#[unsafe(no_mangle)]
extern "C" fn boot() -> ! {
    let ok = matches!(exercise(), Ok(true));
    let _ = writeln!(
        Serial,
        "{} heap_cursor={}",
        if ok { "PASS" } else { "FAIL" },
        HEAP.next.load(Relaxed)
    );
    finish(ok)
}
