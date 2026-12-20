#![no_std]
#![no_main]

// One hart, QEMU virt, M-mode, DRAM loaded directly from ELF. No interrupts.
use core::{
    arch::global_asm,
    fmt::{self, Write},
    panic::PanicInfo,
    ptr,
};
use meros::{
    DefaultMerosCore, MerosError, Multiplicity::ExactlyOne, ObjectId, Provenance, QueryEngine,
    RoleTarget, query::Query,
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

#[cfg(feature = "admission")]
mod admission;
mod heap;
#[cfg(feature = "stress")]
mod stress;

#[global_allocator]
static HEAP: heap::Heap = heap::Heap::new();

fn report(label: &str) {
    let stats = HEAP.usage();
    let _ = writeln!(
        Serial,
        "{label} budget={} live={} occupied={} peak={} peak_occupied={} allocated={} freed={} denied={} last_denied={}",
        heap::BYTES,
        stats.live,
        stats.occupied,
        stats.peak,
        stats.peak_occupied,
        stats.allocated,
        stats.freed,
        stats.denied,
        stats.last_denied
    );
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    // Keep diagnostics allocation-free, including at allocator exhaustion.
    let _ = writeln!(Serial, "PANIC {}", info.message());
    #[cfg(feature = "allocation")]
    {
        let (free, largest) = HEAP.space();
        let _ = writeln!(Serial, "LIMIT free={free} largest={largest}");
    }
    report("ABORT");
    finish(false)
}

fn fixture() -> Result<(DefaultMerosCore, ObjectId, ObjectId, ObjectId), MerosError> {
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
    Ok((core, a, b, edge))
}

fn exercise() -> Result<bool, MerosError> {
    let (core, a, b, edge) = fixture()?;
    let view = Query::new(core.store());
    let direct = view.involving_role("path", "to", b)?.eq([edge]);
    let indexed = core.query().involving_role(core.store(), "path", "to", b)?;
    let _ = writeln!(
        Serial,
        "from={a} to={b} edge={edge} direct={direct} indexed_count={}",
        indexed.len()
    );
    if *view.get::<u64>(a)? != 11 || *view.get::<u64>(b)? != 22 || !direct || indexed != [edge] {
        return Ok(false);
    }
    drop(indexed);
    #[cfg(feature = "stress")]
    {
        let mut core = core;
        stress::run(&mut core, a, b, edge)?;
    }
    Ok(true)
}

#[unsafe(no_mangle)]
extern "C" fn boot() -> ! {
    let _ = writeln!(Serial, "INIT budget={}", heap::BYTES);
    let valid = matches!(exercise(), Ok(true));
    #[cfg(feature = "admission")]
    let valid = valid && admission::run().is_ok();
    let stats = HEAP.usage();
    let ok = valid && stats.live == 0 && stats.occupied == 0 && stats.allocated == stats.freed;
    report(if ok { "PASS" } else { "FAIL" });
    finish(ok)
}
