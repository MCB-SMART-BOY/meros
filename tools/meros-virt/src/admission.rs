//! One fresh Store per case. Inspect all state before and after each decision
//! with the pressure buffers still live, including during a smaller retry.
extern crate alloc;

use super::{
    DefaultMerosCore, HEAP, MerosError, ObjectId, Provenance, QueryEngine, Serial, fixture,
};
use alloc::{vec, vec::Vec};
use core::fmt::Write;

const KIB: usize = 1024;

#[derive(Clone, Copy, Debug)]
enum Layout {
    Open,
    Compact,
    Striped,
}

// Fill the available span in 1 KiB pieces. Keep the same number of live
// buffers in both layouts. Striped leaves every other piece free.
fn pressure(layout: Layout) -> [Vec<u8>; 64] {
    let mut pages = [const { Vec::new() }; 64];
    if !matches!(layout, Layout::Open) {
        let count = HEAP.space().1 / KIB;
        assert!(count >= 2);
        for page in &mut pages[..count] {
            page.try_reserve_exact(KIB).unwrap();
            page.resize(KIB, 0x7b);
        }
        for (i, page) in pages[..count].iter_mut().enumerate() {
            if match layout {
                Layout::Compact => i >= count.div_ceil(2),
                Layout::Striped => i < 2 * (count / 2) && i.is_multiple_of(2),
                Layout::Open => unreachable!(),
            } {
                *page = Vec::new();
            }
        }
    }
    pages
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    Written,
    Retry,
}

struct Case {
    #[cfg(feature = "joint")]
    churn: u64,
    nodes: u64,
    width: usize,
    batch: u64,
    source: ObjectId,
    target: ObjectId,
    edge: ObjectId,
}

impl Case {
    fn setup(nodes: u64, width: usize, batch: u64) -> Result<(Self, DefaultMerosCore), MerosError> {
        let (mut core, source, target, edge) = fixture()?;
        let store = core.store_mut();
        store.register_type::<Vec<u8>>("blob")?;
        for raw in 4..nodes + 2 {
            store.insert(raw, Provenance::Declared)?;
        }
        Ok((
            Self {
                #[cfg(feature = "joint")]
                churn: 0,
                nodes,
                width,
                batch,
                source,
                target,
                edge,
            },
            core,
        ))
    }

    fn plan(&self, core: &DefaultMerosCore, layout: Layout) -> Result<usize, MerosError> {
        self.check(core, State::Initial)?;
        let (free, largest) = HEAP.space();
        // Fixture policy: a base allowance plus payload and bookkeeping per
        // insertion. Calibrated for this workload, not a general Store bound.
        let budget = 2 * KIB + self.batch as usize * (self.width + 512);
        let _ = writeln!(
            Serial,
            "PLAN nodes={} width={} batch={} layout={layout:?} free={free} largest={largest} budget={budget} revision={}",
            self.nodes,
            self.width,
            self.batch,
            core.store().revision().as_u64()
        );
        Ok(budget)
    }

    fn churn(&self) -> u64 {
        #[cfg(feature = "joint")]
        return self.churn;
        #[cfg(not(feature = "joint"))]
        0
    }

    fn check(&self, core: &DefaultMerosCore, state: State) -> Result<(), MerosError> {
        let store = core.store();
        let first = self.nodes + 2 + self.churn();
        let count = if state == State::Written {
            self.batch
        } else {
            0
        };
        let revision = self.nodes + 4 + 2 * self.churn() + u64::from(state != State::Initial);
        assert_eq!(store.revision().as_u64(), revision);
        let nodes = [1, 2].into_iter().chain(4..self.nodes + 2);
        for raw in self.nodes + 2..first {
            assert!(!store.exists(ObjectId::from_raw(raw).unwrap()));
        }
        assert!(
            store
                .objects_of_type("node")
                .map(ObjectId::as_raw)
                .eq(nodes)
        );
        for id in store.objects_of_type("node") {
            let (value, provenance) = if id == self.source {
                match state {
                    State::Initial => (11, Provenance::Declared),
                    State::Written => (33, Provenance::Observed),
                    State::Retry => (44, Provenance::Observed),
                }
            } else {
                (
                    if id == self.target { 22 } else { id.as_raw() },
                    Provenance::Declared,
                )
            };
            assert_eq!(*store.get::<u64>(id)?, value);
            assert_eq!(store.provenance_of(id), Some(provenance));
        }
        assert!(
            store
                .objects_of_type("blob")
                .map(ObjectId::as_raw)
                .eq(first..first + count)
        );
        for id in store.objects_of_type("blob") {
            let bytes = store.get::<Vec<u8>>(id)?;
            assert_eq!(bytes.len(), self.width);
            assert!(bytes.iter().all(|b| *b == (id.as_raw() - first) as u8));
            assert_eq!(store.provenance_of(id), Some(Provenance::Declared));
        }
        let extra = (count > 0).then(|| ObjectId::from_raw(first + count).unwrap());
        let expected = [self.edge].into_iter().chain(extra);
        assert!(store.relations_of("path")?.eq(expected.clone()));
        assert!(
            store
                .involving_role("path", "to", self.target)?
                .eq(expected.clone())
        );
        assert!(
            core.query()
                .involving_role(store, "path", "to", self.target)?
                .into_iter()
                .eq(expected.clone())
        );
        for edge in expected {
            let from = if edge == self.edge {
                self.source
            } else {
                ObjectId::from_raw(first).unwrap()
            };
            assert_eq!(store.provenance_of(edge), Some(Provenance::Observed));
            assert!(
                store
                    .bindings_of(edge)?
                    .eq([("from", from), ("to", self.target)])
            );
            assert!(store.involving_role("path", "from", from)?.eq([edge]));
        }
        Ok(())
    }

    fn write(&self, core: &mut DefaultMerosCore) -> Result<(), MerosError> {
        let mut tx = core.store_mut().begin_transaction();
        tx.update_payload(self.source, 33_u64, Provenance::Observed)?;
        let mut first = None;
        for i in 0..self.batch {
            let id = tx.insert(vec![i as u8; self.width], Provenance::Declared)?;
            first.get_or_insert(id);
        }
        tx.insert_relation(
            "path",
            &[("from", first.unwrap()), ("to", self.target)],
            Provenance::Observed,
        )?;
        tx.commit()?;
        Ok(())
    }

    fn recover(
        &self,
        core: &mut DefaultMerosCore,
        pages: [Vec<u8>; 64],
        issued: u64,
    ) -> Result<ObjectId, MerosError> {
        self.check(core, State::Initial)?;
        let first = self.nodes + 2 + self.churn();
        for raw in first..first + issued {
            assert!(!core.store().exists(ObjectId::from_raw(raw).unwrap()));
        }
        let window = HEAP.reserve(KIB).unwrap();
        let mut tx = core.store_mut().begin_transaction();
        tx.update_payload(self.source, 44_u64, Provenance::Observed)?;
        tx.commit()?;
        drop(window);
        self.check(core, State::Retry)?;
        // Drop pressure only after the smaller commit. The ID probe can
        // itself split the object map. Rolled-back IDs must not be reused.
        assert!(pages.iter().flatten().all(|&v| v == 0x7b));
        drop(pages);
        let mut probe = core.store_mut().begin_transaction();
        let id = probe.insert(first, Provenance::Declared)?;
        assert_eq!(id.as_raw(), first + issued);
        drop(probe);
        assert!(!core.store().exists(id));
        self.check(core, State::Retry)?;
        Ok(id)
    }
}

#[cfg(not(feature = "allocation"))]
fn measure(nodes: u64, width: usize, batch: u64, layout: Layout) -> Result<(), MerosError> {
    let (case, mut core) = Case::setup(nodes, width, batch)?;
    let pages = pressure(layout);
    let budget = case.plan(&core, layout)?;
    let before = HEAP.usage();
    match HEAP.reserve(budget) {
        Ok(window) => {
            case.write(&mut core)?;
            let span = window.span();
            drop(window);
            case.check(&core, State::Written)?;
            let _ = writeln!(
                Serial,
                "COMMIT span={span} revision={}",
                core.store().revision().as_u64()
            );
        }
        Err(reason) => {
            assert_eq!(HEAP.usage(), before);
            let after = core.store().revision().as_u64();
            let id = case.recover(&mut core, pages, 0)?;
            let _ = writeln!(
                Serial,
                "REJECT reason={reason:?} revision={after} retry={} next={id}",
                core.store().revision().as_u64()
            );
            return Ok(());
        }
    }
    assert!(pages.iter().flatten().all(|&v| v == 0x7b));
    Ok(())
}

#[cfg(feature = "allocation")]
mod allocation;
#[cfg(feature = "endurance")]
mod endurance;
#[cfg(feature = "joint")]
mod joint;
#[cfg(feature = "planned")]
mod planned;
#[cfg(feature = "allocation")]
pub use allocation::run;

#[cfg(not(feature = "allocation"))]
pub fn run() -> Result<(), MerosError> {
    for nodes in [2, 10, 18] {
        for width in [64, 512] {
            for batch in [1, 4, 8, 16] {
                for layout in [Layout::Open, Layout::Compact, Layout::Striped] {
                    measure(nodes, width, batch, layout)?;
                    let stats = HEAP.usage();
                    assert_eq!(stats.live, 0);
                    assert_eq!(stats.allocated, stats.freed);
                    assert_eq!(stats.denied, 0);
                }
            }
        }
    }
    Ok(())
}
