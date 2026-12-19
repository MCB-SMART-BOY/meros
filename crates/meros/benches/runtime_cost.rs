//! cargo xtask bench runtime-cost
//! Each mode overwrites the same 16 counters in the same order. The worker
//! and fixture are created outside the timer. All paths return Arc<Commit<_>>.

use std::collections::VecDeque;
use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use meros::runtime::{Runtime, SharedCommit, Ticket};
use meros::{MerosError, ObjectId, Provenance, Revision, Store, Transaction, commit};

const WIDTH: usize = 16;
const WINDOW: usize = 8;

#[derive(Clone, Copy, Debug)]
enum Mode {
    Direct,
    Execute,
    SubmitWait,
    Pipeline8,
}

fn init(store: &mut Store) -> ([ObjectId; WIDTH], Revision) {
    store.register_type::<u64>("bench.counter").unwrap();
    let ids = std::array::from_fn(|_| store.insert(0u64, Provenance::Declared).unwrap());
    (ids, store.revision())
}

type Body = (Instant, Instant);

fn measure<const BATCH: usize>(mode: Mode, round: usize, writes: usize) {
    let worker =
        (!matches!(mode, Mode::Direct)).then(|| Runtime::new("cost", WINDOW, Store::new).unwrap());
    let mut local = Store::new();
    let (ids, mut revision) = match &worker {
        Some(rt) => rt.execute(init).unwrap(),
        None => init(&mut local),
    };
    let commits = writes / BATCH;
    let mut latencies = Vec::with_capacity(commits);
    let mut stages = [Duration::ZERO; 4];
    let mut pending: VecDeque<(Instant, Ticket<SharedCommit<Body>>)> =
        VecDeque::with_capacity(WINDOW);

    let mut receive = |sent: Instant, result: SharedCommit<Body>| {
        let receipt = result.unwrap();
        let received = Instant::now();
        // Local distribution cost after the owner-to-caller transfer.
        drop(black_box(std::array::from_fn::<_, 4, _>(|_| {
            Arc::clone(&receipt)
        })));
        let shared = Instant::now();
        assert_eq!(receipt.base_revision, revision);
        revision = revision.after_one_advance();
        assert_eq!(receipt.revision, revision);
        let (entered, left) = receipt.value;
        // Includes opening the transaction. After the body we count commit,
        // result delivery and, with multiple outstanding jobs, FIFO collection lag.
        stages[0] += entered - sent;
        stages[1] += left - entered;
        stages[2] += received - left;
        stages[3] += shared - received;
        latencies.push(received - sent);
    };

    let start = Instant::now();
    for i in (0..writes).step_by(BATCH) {
        let targets: [ObjectId; BATCH] = std::array::from_fn(|j| ids[(i + j) % WIDTH]);
        let update = move |tx: &mut Transaction<'_>| -> Result<Body, MerosError> {
            let entered = Instant::now();
            for (j, id) in targets.into_iter().enumerate() {
                tx.update_payload(id, (i + j + 1) as u64, Provenance::Observed)?;
            }
            Ok((entered, Instant::now()))
        };
        let sent = Instant::now();
        match mode {
            Mode::Direct => receive(sent, commit(&mut local, update).map(Arc::new)),
            Mode::Execute => {
                let rt = worker.as_ref().unwrap();
                receive(
                    sent,
                    rt.execute(move |s| commit(s, update).map(Arc::new))
                        .unwrap(),
                );
            }
            Mode::SubmitWait | Mode::Pipeline8 => {
                let ticket = worker.as_ref().unwrap().submit_commit(update).unwrap();
                if matches!(mode, Mode::SubmitWait) {
                    receive(sent, ticket.wait().unwrap());
                } else {
                    pending.push_back((sent, ticket));
                    if pending.len() == WINDOW {
                        let (sent, ticket) = pending.pop_front().unwrap();
                        receive(sent, ticket.wait().unwrap());
                    }
                }
            }
        }
    }
    for (sent, ticket) in pending {
        receive(sent, ticket.wait().unwrap());
    }
    let wall = start.elapsed();
    assert_eq!(latencies.len(), commits);
    let verify = move |s: &mut Store| {
        assert_eq!(s.revision(), revision);
        for (i, id) in ids.into_iter().enumerate() {
            assert_eq!(*s.get::<u64>(id).unwrap(), (writes - WIDTH + i + 1) as u64);
        }
    };
    if let Some(rt) = worker {
        rt.execute(verify).unwrap();
        rt.shutdown().unwrap();
    } else {
        verify(&mut local);
    }

    if round != 0 {
        latencies.sort_unstable();
        let percentile = |p: usize| latencies[(commits * p).div_ceil(100) - 1].as_nanos();
        let [pre, body, post, share] = stages.map(|t| t.as_nanos() as f64 / commits as f64);
        let per_write = wall.as_nanos() as f64 / writes as f64;
        println!(
            "{round},{mode:?},{BATCH},{commits},{per_write:.1},{pre:.1},{body:.1},{post:.1},{share:.1},{},{}",
            percentile(50),
            percentile(95)
        );
    }
}

fn main() {
    if !std::env::args_os().any(|arg| arg == "--bench") {
        return; // cargo test --all-targets builds this driver too
    }
    let rounds = std::env::var("MEROS_RUNTIME_ROUNDS").map_or(3, |n| n.parse::<usize>().unwrap());
    assert!(rounds > 0, "at least one measured round is required");
    let mut modes = [
        Mode::Direct,
        Mode::Execute,
        Mode::SubmitWait,
        Mode::Pipeline8,
    ];
    println!(
        "round,mode,batch,commits,wall_ns_per_write,pre_mean_ns,body_mean_ns,post_mean_ns,arc4_mean_ns,receipt_p50_ns,receipt_p95_ns"
    );
    for round in 0..=rounds {
        let writes = if round == 0 { 1024 } else { 16_384 };
        for mode in modes {
            measure::<1>(mode, round, writes);
            measure::<WIDTH>(mode, round, writes);
        }
        modes.rotate_left(1);
    }
}
