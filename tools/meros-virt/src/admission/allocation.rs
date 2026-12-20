//! Exactly one transaction experiment per boot. The host owns the schedule,
//! so a panic cannot hide later cases or be mistaken for a rollback.
use super::*;

fn stage(name: &str) {
    let _ = writeln!(
        Serial,
        "STAGE name={name} allocated={}",
        HEAP.usage().allocated
    );
}

impl Case {
    // Probe the original write with fallible application buffers, including
    // one final buffer after the relation is present but before commit.
    // On a handled refusal, return the number of IDs issued before rollback.
    fn probe(&self, core: &mut DefaultMerosCore) -> Result<Option<u64>, MerosError> {
        stage("begin");
        let mut tx = core.store_mut().begin_transaction();
        stage("update");
        tx.update_payload(self.source, 33_u64, Provenance::Observed)?;
        let mut first = None;
        for i in 0..self.batch {
            stage("payload");
            let mut bytes = Vec::<u8>::new();
            if bytes.try_reserve_exact(self.width).is_err() {
                return Ok(Some(i));
            }
            bytes.resize(self.width, i as u8);
            stage("insert");
            first.get_or_insert(tx.insert(bytes, Provenance::Declared)?);
        }
        stage("relation");
        tx.insert_relation(
            "path",
            &[("from", first.unwrap()), ("to", self.target)],
            Provenance::Observed,
        )?;
        stage("scratch");
        let mut scratch = Vec::<u8>::new();
        if scratch.try_reserve_exact(self.width).is_err() {
            return Ok(Some(self.batch + 1));
        }
        scratch.push(0x7b);
        stage("commit");
        tx.commit()?;
        assert_eq!(scratch[0], 0x7b);
        Ok(None)
    }
}

pub fn run() -> Result<(), MerosError> {
    // SAFETY: QEMU's loader places one aligned word just above the 1 MiB
    // firmware region in virt.x, in the 128 MiB DRAM of this machine.
    let word = unsafe { core::ptr::without_provenance::<u32>(0x8010_0000).read_volatile() };
    let index = (word & 255) as usize;
    let policy = (word >> 8) & 255;
    let fault = (word >> 16) as usize;
    let _ = writeln!(Serial, "CASE index={index} policy={policy} fault={fault}");
    let nodes = [2, 10, 18][index / 24];
    let width = [64, 512][index / 12 % 2];
    let batch = [1, 4, 8, 16][index / 3 % 4];
    let layout = [Layout::Open, Layout::Compact, Layout::Striped][index % 3];
    let (case, mut core) = Case::setup(nodes, width, batch)?;
    let pages = pressure(layout);
    let budget = case.plan(&core, layout)?;
    let before = HEAP.usage();
    let reservation = match policy {
        0 => Ok(None),
        1 => HEAP.reserve(budget).map(Some),
        2 => HEAP.segmented(budget).map(Some),
        _ => panic!("unknown policy"),
    };
    let window = match reservation {
        Ok(window) => window,
        Err(reason) => {
            assert_eq!(HEAP.usage(), before);
            assert_eq!(fault, 0);
            let after = core.store().revision().as_u64();
            let id = case.recover(&mut core, pages, 0)?;
            let _ = writeln!(
                Serial,
                "REJECT reason={reason:?} revision={after} retry={} next={id}",
                core.store().revision().as_u64()
            );
            return Ok(());
        }
    };
    let segments = window.as_ref().map_or(0, |w| w.segments());
    let _ = writeln!(
        Serial,
        "BEGIN segments={segments} allocated={}",
        before.allocated
    );
    let rolled_back = if fault == 0 {
        case.write(&mut core)?;
        None
    } else {
        // 0xffff runs the same probe without a fault to enumerate positions.
        if fault != u16::MAX as usize {
            HEAP.deny_nth(fault);
        }
        let result = case.probe(&mut core)?;
        HEAP.deny_nth(0);
        result
    };
    let span = window.as_ref().map_or(0, |w| w.span());
    drop(window);
    let after = HEAP.usage();
    let attempts = after.allocated - before.allocated + after.denied;
    if let Some(issued) = rolled_back {
        assert_eq!(after.denied, 1);
        assert_eq!(after.last_denied, width);
        let revision = core.store().revision().as_u64();
        let id = case.recover(&mut core, pages, issued)?;
        let _ = writeln!(
            Serial,
            "ROLLBACK issued={issued} revision={revision} retry={} next={id}",
            core.store().revision().as_u64()
        );
    } else {
        assert_eq!(after.denied, 0);
        let _ = writeln!(Serial, "VERIFY");
        case.check(&core, State::Written)?;
        assert!(pages.iter().flatten().all(|&v| v == 0x7b));
        let _ = writeln!(
            Serial,
            "COMMIT attempts={attempts} span={span} revision={}",
            core.store().revision().as_u64()
        );
    }
    Ok(())
}
