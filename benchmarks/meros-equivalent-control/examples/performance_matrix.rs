//! Meros-core performance matrix (scale x density x derivation mode).
//!
//! Default invocation re-executes this example once per scenario with
//! `--one <scenario>` so each scenario starts in a fresh process and its
//! `/proc/self/status` VmHWM/VmRSS values are isolated. Each child prints one
//! flat JSON line; the parent collects those lines and prints a readable
//! summary plus totals.
//!
//! Uses only `std` and the public `meros-core` API (no third-party crates).

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::hint::black_box;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use meros_core::{
    AlgebraicAnnotation, BoundStore, CodecError, CodecRegistry, DeriveExt, Multiplicity, ObjectId,
    Provenance, RoleTarget, StoreId, TypeKey,
};

const TYPE_KEY: &str = "n";
const ROLE_FROM: &str = "a";
const ROLE_TO: &str = "b";
const BASE_SCHEMA: &str = "e";
const SCHEMA_PARTITION: usize = 400;
const QUERY_ROUNDS: usize = 7;
const SAMPLE_COUNT: usize = 64;
const ROUND_COUNT: usize = 15;
const EXPORT_ROUNDS: usize = 3;
// CSR v1 budgets checked through the public BoundStore API.
const STREAM_BYTES: usize = 16 * 1024 * 1024;
const STREAM_LIMIT: CodecError = CodecError::ResourceLimit {
    kind: "stream",
    limit: STREAM_BYTES as u64,
};
const TYPE_KEYS_LIMIT: CodecError = CodecError::ResourceLimit {
    kind: "type_keys",
    limit: 1_000_000,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    None,
    Single,
    Multi,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Single => "single",
            Self::Multi => "multi",
        }
    }

    fn chain_len(self) -> usize {
        match self {
            Self::None => 0,
            Self::Single => 2,
            Self::Multi => 5,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Scenario {
    name: &'static str,
    scale: usize,
    density: &'static str,
    mode: Mode,
}

const LARGE_FOREST: Scenario = Scenario {
    name: "100k-multi-forest",
    scale: 100_000,
    density: "bounded-forest",
    mode: Mode::Multi,
};

const SCENARIOS: [Scenario; 8] = [
    Scenario {
        name: "10k-base-sparse",
        scale: 10_000,
        density: "sparse",
        mode: Mode::None,
    },
    Scenario {
        name: "10k-base-dense",
        scale: 10_000,
        density: "dense",
        mode: Mode::None,
    },
    Scenario {
        name: "100k-base-sparse",
        scale: 100_000,
        density: "sparse",
        mode: Mode::None,
    },
    Scenario {
        name: "100k-base-dense",
        scale: 100_000,
        density: "dense",
        mode: Mode::None,
    },
    Scenario {
        name: "10k-single-forest",
        scale: 10_000,
        density: "bounded-forest",
        mode: Mode::Single,
    },
    Scenario {
        name: "10k-multi-forest",
        scale: 10_000,
        density: "bounded-forest",
        mode: Mode::Multi,
    },
    Scenario {
        name: "100k-single-forest",
        scale: 100_000,
        density: "bounded-forest",
        mode: Mode::Single,
    },
    LARGE_FOREST,
];

impl Scenario {
    fn chain_len(self) -> usize {
        self.mode.chain_len()
    }

    fn base_degree(self) -> usize {
        match (self.mode, self.density) {
            (Mode::None, "dense") => 3,
            (Mode::None, _) => 1,
            _ => 0,
        }
    }

    fn chain_count(self) -> usize {
        if self.mode == Mode::None {
            0
        } else {
            self.scale / (self.chain_len() + 1)
        }
    }

    fn schema_names(self) -> Vec<String> {
        if self.mode == Mode::None {
            vec![BASE_SCHEMA.to_owned()]
        } else {
            let count = self.chain_count().clamp(1, SCHEMA_PARTITION);
            (0..count).map(|index| format!("s{index}")).collect()
        }
    }

    fn expected_base_edges(self) -> usize {
        match self.mode {
            Mode::None => self.scale * self.base_degree(),
            Mode::Single | Mode::Multi => self.chain_count() * self.chain_len(),
        }
    }

    fn expected_products(self) -> usize {
        match self.mode {
            Mode::None => 0,
            Mode::Single | Mode::Multi => {
                let chain_len = self.chain_len();
                self.chain_count() * chain_len * (chain_len - 1) / 2
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Stat {
    median_us: f64,
    avg_us: f64,
}

fn stat(durations: &[Duration]) -> Stat {
    assert!(!durations.is_empty(), "at least one timing sample");
    let mut sorted = durations.to_vec();
    sorted.sort();
    let median_us = sorted[sorted.len() / 2].as_secs_f64() * 1_000_000.0;
    let avg_us = sorted
        .iter()
        .map(|d| d.as_secs_f64() * 1_000_000.0)
        .sum::<f64>()
        / sorted.len() as f64;
    Stat { median_us, avg_us }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn us(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000_000.0
}

fn encode_u32(value: &u32) -> Result<Vec<u8>, CodecError> {
    Ok(value.to_le_bytes().to_vec())
}

fn decode_u32(bytes: &[u8]) -> Result<u32, CodecError> {
    let raw: [u8; 4] = bytes
        .try_into()
        .map_err(|_| CodecError::Payload("u32 payload must be exactly 4 bytes".into()))?;
    Ok(u32::from_le_bytes(raw))
}

fn codec_registry() -> CodecRegistry {
    let mut registry = CodecRegistry::new();
    registry
        .register_payload_codec::<u32, _, _>("n", 1, encode_u32, decode_u32)
        .expect("register u32 payload codec");
    registry
}

#[derive(Debug)]
struct SnapshotStats {
    export: Stat,
    // Only a first-export stream rejection has neither bytes nor recovery samples.
    completed: Option<(usize, Stat)>,
}

fn measure_snapshots(
    scenario: Scenario,
    store: &BoundStore,
    registry: &CodecRegistry,
    schemas: &[String],
    relations: usize,
) -> Result<SnapshotStats, String> {
    let mut exports = Vec::with_capacity(EXPORT_ROUNDS);
    let mut recoveries = Vec::with_capacity(EXPORT_ROUNDS);
    let mut export_bytes = None;
    let revision = store.revision();
    for round in 1..=EXPORT_ROUNDS {
        let started = Instant::now();
        let result = store.export(registry);
        exports.push(started.elapsed());
        let bytes = match result {
            Ok(bytes) => bytes,
            Err(STREAM_LIMIT) if scenario == LARGE_FOREST && round == 1 => break,
            Err(error) => return Err(format!("CSR export round {round}: {error:?}")),
        };
        export_bytes = Some(bytes.len());
        let started = Instant::now();
        let recovered = BoundStore::recover(&bytes, store.store_id(), registry)
            .map_err(|error| format!("CSR recover round {round}: {error:?}"))?;
        recoveries.push(started.elapsed());
        let mut count = 0;
        for schema in schemas {
            count += recovered
                .store()
                .relations_of(schema)
                .map_err(|error| format!("CSR recover round {round}, schema {schema}: {error:?}"))?
                .count();
        }
        if recovered.revision() != revision || count != relations {
            return Err(format!(
                "CSR recover round {round}: expected revision {revision:?}, {relations} relations; got {:?}, {count}",
                recovered.revision()
            ));
        }
        black_box(recovered.revision());
    }
    Ok(SnapshotStats {
        export: stat(&exports),
        completed: export_bytes.map(|bytes| (bytes, stat(&recoveries))),
    })
}

fn measure_rejection(
    bytes: &[u8],
    store_id: &StoreId,
    registry: &CodecRegistry,
    expected: CodecError,
) -> Result<(&'static str, Duration), String> {
    let started = Instant::now();
    let result = BoundStore::recover(bytes, store_id, registry);
    let elapsed = started.elapsed();
    match result {
        Err(error @ CodecError::ResourceLimit { kind, .. }) if error == expected => {
            Ok((kind, elapsed))
        }
        other => Err(format!(
            "CSR recover probe expected {expected:?}, got {other:?}"
        )),
    }
}

fn read_proc_status() -> (u64, u64) {
    let status = fs::read_to_string("/proc/self/status").expect("read /proc/self/status");
    let mut hwm = 0u64;
    let mut rss = 0u64;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            hwm = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse().ok())
                .expect("VmHWM value");
        } else if let Some(rest) = line.strip_prefix("VmRSS:") {
            rss = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse().ok())
                .expect("VmRSS value");
        }
    }
    assert!(hwm > 0 && rss > 0, "VmHWM and VmRSS must be present");
    (hwm, rss)
}

fn malformed_huge_count_stream(store_id: &StoreId) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"MEROSCSR");
    bytes.extend_from_slice(&1u32.to_le_bytes());
    let id = store_id.as_bytes();
    bytes.extend_from_slice(&(id.len() as u32).to_le_bytes());
    bytes.extend_from_slice(id);
    bytes.extend_from_slice(&0u64.to_le_bytes());
    bytes.extend_from_slice(&1u64.to_le_bytes());
    bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    bytes
}

fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn json_string(value: &str) -> String {
    format!("\"{}\"", json_escape(value))
}

fn json_number(value: f64) -> String {
    format!("{value:.4}")
}

impl SnapshotStats {
    fn fields(self) -> [(&'static str, String); 9] {
        let (bytes, recovery) = self.completed.unzip();
        let error = if bytes.is_none() {
            "ResourceLimit:stream"
        } else {
            ""
        };
        let optional = |value: Option<String>| value.unwrap_or_else(|| "null".to_owned());
        [
            ("export_ok", bytes.is_some().to_string()),
            ("export_error", json_string(error)),
            (
                "export_median_ms",
                json_number(self.export.median_us / 1000.0),
            ),
            ("export_avg_ms", json_number(self.export.avg_us / 1000.0)),
            ("export_bytes", optional(bytes.map(|size| size.to_string()))),
            ("recover_ok", recovery.is_some().to_string()),
            ("recover_error", json_string("")),
            (
                "recover_median_ms",
                optional(recovery.map(|sample| json_number(sample.median_us / 1000.0))),
            ),
            (
                "recover_avg_ms",
                optional(recovery.map(|sample| json_number(sample.avg_us / 1000.0))),
            ),
        ]
    }
}

fn json_object(entries: &[(&str, String)]) -> String {
    let body = entries
        .iter()
        .map(|(key, value)| format!("\"{key}\":{value}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{{{body}}}")
}

fn run_scenario(scenario: Scenario) -> Result<String, String> {
    let scenario_started = Instant::now();
    let store_id = StoreId::new(b"perf-matrix").expect("valid store id");
    let schema_names = scenario.schema_names();
    let expected_base_edges = scenario.expected_base_edges();
    let expected_products = scenario.expected_products();

    // Build: fresh store, type/schema/algebra registration, N data objects, E base relations.
    let build_started = Instant::now();
    let mut store = BoundStore::new(store_id.clone());
    store.register_type::<u32>(TYPE_KEY).expect("register type");
    let target = RoleTarget::Data(TypeKey::from(TYPE_KEY));
    if scenario.mode == Mode::None {
        store
            .register_schema(
                BASE_SCHEMA,
                [
                    (ROLE_FROM, target.clone(), Multiplicity::ExactlyOne),
                    (ROLE_TO, target.clone(), Multiplicity::ExactlyOne),
                ],
            )
            .expect("register base schema");
    } else {
        for name in &schema_names {
            store
                .register_schema(
                    name,
                    [
                        (ROLE_FROM, target.clone(), Multiplicity::ExactlyOne),
                        (ROLE_TO, target.clone(), Multiplicity::ExactlyOne),
                    ],
                )
                .expect("register forest schema");
            store
                .declare_algebra(
                    name,
                    AlgebraicAnnotation::Transitive {
                        r_from: ROLE_FROM.into(),
                        r_to: ROLE_TO.into(),
                    },
                )
                .expect("declare transitive algebra");
        }
    }

    let mut node_ids = Vec::with_capacity(scenario.scale);
    for index in 0..scenario.scale {
        let id = store
            .insert(index as u32, Provenance::Declared)
            .expect("insert node");
        node_ids.push(id);
    }

    let sample_stride = (expected_base_edges / SAMPLE_COUNT).max(1);
    let mut sample_rel_ids = Vec::with_capacity(SAMPLE_COUNT);
    let mut edge_index = 0usize;
    let mut push_sample = |relation_id: ObjectId, index: usize| {
        if index.is_multiple_of(sample_stride) && sample_rel_ids.len() < SAMPLE_COUNT {
            sample_rel_ids.push(relation_id);
        }
    };

    match scenario.mode {
        Mode::None => {
            let degree = scenario.base_degree();
            for (from_index, &from) in node_ids.iter().enumerate() {
                for offset in 1..=degree {
                    let to = node_ids[(from_index + offset) % scenario.scale];
                    let provenance = if edge_index.is_multiple_of(5) {
                        Provenance::Observed
                    } else {
                        Provenance::Declared
                    };
                    let relation = store
                        .insert_relation(
                            BASE_SCHEMA,
                            &[(ROLE_FROM, from), (ROLE_TO, to)],
                            provenance,
                        )
                        .expect("insert base edge");
                    push_sample(relation.object_id(), edge_index);
                    edge_index += 1;
                }
            }
        }
        Mode::Single | Mode::Multi => {
            let chain_len = scenario.chain_len();
            let chain_nodes = chain_len + 1;
            let schema_count = schema_names.len();
            for chain in 0..scenario.chain_count() {
                let base = chain * chain_nodes;
                let schema = &schema_names[chain % schema_count];
                for hop in 0..chain_len {
                    let from = node_ids[base + hop];
                    let to = node_ids[base + hop + 1];
                    let provenance = if edge_index.is_multiple_of(5) {
                        Provenance::Observed
                    } else {
                        Provenance::Declared
                    };
                    let relation = store
                        .insert_relation(schema, &[(ROLE_FROM, from), (ROLE_TO, to)], provenance)
                        .expect("insert chain edge");
                    push_sample(relation.object_id(), edge_index);
                    edge_index += 1;
                }
            }
        }
    }
    assert_eq!(edge_index, expected_base_edges);
    assert!(!sample_rel_ids.is_empty());
    let build_ms = ms(build_started.elapsed());

    // Derivation: no algebra in base modes (derive returns 0), bounded chain forest otherwise.
    let derive_started = Instant::now();
    let products = store.derive().expect("derive");
    let derive_ms = ms(derive_started.elapsed());
    assert_eq!(products, expected_products);
    let relations_after = expected_base_edges + products;

    let sample_nodes: Vec<(String, ObjectId)> = if scenario.mode == Mode::None {
        let step = (scenario.scale / SAMPLE_COUNT).max(1);
        (0..SAMPLE_COUNT)
            .map(|sample| {
                let index = (sample * step).min(scenario.scale - 1);
                (BASE_SCHEMA.to_owned(), node_ids[index])
            })
            .collect()
    } else {
        let chain_len = scenario.chain_len();
        let chain_nodes = chain_len + 1;
        let chains = scenario.chain_count();
        let step = (chains / SAMPLE_COUNT).max(1);
        let schema_count = schema_names.len();
        (0..SAMPLE_COUNT)
            .map(|sample| {
                let chain = (sample * step).min(chains - 1);
                let node = node_ids[chain * chain_nodes];
                (schema_names[chain % schema_count].clone(), node)
            })
            .collect()
    };

    let target_id = sample_rel_ids[0];
    let target_schema = store
        .store()
        .relation_schema(target_id)
        .expect("sampled relation schema")
        .to_owned();
    let target_bindings: Vec<(String, ObjectId)> = store
        .store()
        .bindings_of(target_id)
        .expect("sampled relation bindings")
        .map(|(role, object)| (role.to_owned(), object))
        .collect();
    assert_eq!(target_bindings.len(), 2);
    let anchor = target_bindings[0].1;
    drop(node_ids);

    // Query latencies: full scans repeated, sampled point queries per call.
    let mut objects_durations = Vec::with_capacity(QUERY_ROUNDS);
    let mut object_count = 0usize;
    for _ in 0..QUERY_ROUNDS {
        let started = Instant::now();
        object_count = store.store().objects_of_type(TYPE_KEY).count();
        objects_durations.push(started.elapsed());
    }
    assert_eq!(object_count, scenario.scale);
    let q_objects = stat(&objects_durations);

    let mut relations_durations = Vec::with_capacity(QUERY_ROUNDS);
    let mut relation_count = 0usize;
    for _ in 0..QUERY_ROUNDS {
        let started = Instant::now();
        relation_count = schema_names
            .iter()
            .map(|schema| {
                store
                    .store()
                    .relations_of(schema)
                    .expect("relations_of schema")
                    .count()
            })
            .sum();
        relations_durations.push(started.elapsed());
    }
    assert_eq!(relation_count, relations_after);
    let q_relations = stat(&relations_durations);

    let mut involving_durations = Vec::with_capacity(SAMPLE_COUNT);
    let mut involving_hits = 0usize;
    for (schema, node) in &sample_nodes {
        let started = Instant::now();
        let count = store
            .store()
            .involving_role(schema, ROLE_FROM, *node)
            .expect("involving_role")
            .count();
        involving_durations.push(started.elapsed());
        involving_hits += count;
    }
    assert!(involving_hits > 0, "sampled involving_role must have hits");
    let q_involving = stat(&involving_durations);

    let mut bindings_durations = Vec::with_capacity(SAMPLE_COUNT);
    let mut binding_count = 0usize;
    for &relation_id in &sample_rel_ids {
        let started = Instant::now();
        binding_count = store
            .store()
            .bindings_of(relation_id)
            .expect("bindings_of")
            .count();
        bindings_durations.push(started.elapsed());
    }
    assert_eq!(binding_count, 2);
    let q_bindings = stat(&bindings_durations);

    // CSR export and recovery.
    let registry = codec_registry();
    let snapshots = measure_snapshots(scenario, &store, &registry, &schema_names, relations_after)?;

    // Transaction costs: commit, explicit rollback, failed-mid-transaction.
    let binding_refs: Vec<(&str, ObjectId)> = target_bindings
        .iter()
        .map(|(role, object)| (role.as_str(), *object))
        .collect();
    let mut commit_durations = Vec::with_capacity(ROUND_COUNT);
    let mut current_relation = target_id;
    let revision_before_commit = store.revision().as_u64();
    for _ in 0..ROUND_COUNT {
        let started = Instant::now();
        let mut tx = store.begin_transaction();
        tx.remove(current_relation).expect("remove in commit tx");
        let inserted = tx
            .insert_relation(&target_schema, &binding_refs, Provenance::Declared)
            .expect("insert in commit tx");
        tx.commit().expect("commit tx");
        current_relation = inserted.object_id();
        commit_durations.push(started.elapsed());
    }
    assert_eq!(
        store.revision().as_u64(),
        revision_before_commit + ROUND_COUNT as u64
    );
    let txn_commit = stat(&commit_durations);

    let mut rollback_durations = Vec::with_capacity(ROUND_COUNT);
    for _ in 0..ROUND_COUNT {
        let revision_before = store.revision().as_u64();
        let started = Instant::now();
        {
            let mut tx = store.begin_transaction();
            tx.remove(current_relation).expect("remove in rollback tx");
            let ghost = tx
                .insert(17u32, Provenance::Declared)
                .expect("insert ghost node");
            let ghost_relation = tx
                .insert_relation(
                    &target_schema,
                    &[(ROLE_FROM, ghost), (ROLE_TO, anchor)],
                    Provenance::Declared,
                )
                .expect("insert ghost relation");
            tx.rollback();
            black_box(ghost_relation);
            drop(tx);
        }
        rollback_durations.push(started.elapsed());
        assert_eq!(store.revision().as_u64(), revision_before);
        assert!(store.store().exists(current_relation));
    }
    let txn_rollback = stat(&rollback_durations);

    let missing = ObjectId::from_raw(1_000_000_000).expect("nonzero missing id");
    let mut failed_durations = Vec::with_capacity(ROUND_COUNT);
    for _ in 0..ROUND_COUNT {
        let revision_before = store.revision().as_u64();
        let ghost_id;
        let started = Instant::now();
        {
            let mut tx = store.begin_transaction();
            tx.remove(current_relation).expect("remove in failed tx");
            ghost_id = tx
                .insert(23u32, Provenance::Declared)
                .expect("insert ghost node in failed tx");
            tx.insert_relation(
                &target_schema,
                &[(ROLE_FROM, ghost_id), (ROLE_TO, anchor)],
                Provenance::Declared,
            )
            .expect("insert ghost relation in failed tx");
            assert!(
                tx.insert_relation(
                    &target_schema,
                    &[(ROLE_FROM, ghost_id), (ROLE_TO, missing)],
                    Provenance::Declared,
                )
                .is_err(),
                "missing binding must fail mid-transaction"
            );
            assert!(tx.commit().is_err(), "aborted transaction commit must fail");
        }
        failed_durations.push(started.elapsed());
        assert_eq!(store.revision().as_u64(), revision_before);
        assert!(store.store().exists(current_relation));
        assert!(!store.store().exists(ghost_id));
    }
    let txn_failed = stat(&failed_durations);

    // Cancellation boundaries: no in-flight cancellation token exists. Measure
    // (a) dropping a relation iterator after one item and (b) dropping a
    // transaction without commit (implicit Drop rollback of 8 node+relation pairs).
    let query_schema = schema_names[0].clone();
    let mut iterator_durations = Vec::with_capacity(ROUND_COUNT);
    for _ in 0..ROUND_COUNT {
        let started = Instant::now();
        let mut iter = store
            .store()
            .relations_of(&query_schema)
            .expect("relations_of for early-drop iterator");
        let first = iter.next();
        drop(iter);
        iterator_durations.push(started.elapsed());
        assert!(first.is_some(), "query schema must contain a relation");
    }
    let cancel_iter = stat(&iterator_durations);

    let mut cancel_tx_durations = Vec::with_capacity(ROUND_COUNT);
    for round in 0..ROUND_COUNT {
        let revision_before = store.revision().as_u64();
        let started = Instant::now();
        let mut ghost_ids = Vec::with_capacity(8);
        let mut ghost_relation_ids = Vec::with_capacity(8);
        {
            let mut tx = store.begin_transaction();
            for offset in 0..8u32 {
                let ghost = tx
                    .insert(round as u32 * 100 + offset, Provenance::Declared)
                    .expect("insert ghost node for drop rollback");
                ghost_ids.push(ghost);
                let relation = tx
                    .insert_relation(
                        &target_schema,
                        &[(ROLE_FROM, ghost), (ROLE_TO, anchor)],
                        Provenance::Declared,
                    )
                    .expect("insert ghost relation for drop rollback");
                ghost_relation_ids.push(relation.object_id());
            }
            drop(tx);
        }
        cancel_tx_durations.push(started.elapsed());
        assert_eq!(store.revision().as_u64(), revision_before);
        for id in ghost_ids {
            assert!(!store.store().exists(id));
        }
        for id in ghost_relation_ids {
            assert!(!store.store().exists(id));
        }
    }
    let cancel_tx_drop = stat(&cancel_tx_durations);

    // Record memory before the 16 MiB+ resource budget probe so the probe
    // allocation does not dominate the scenario footprint.
    let (vm_hwm_kb, vm_rss_kb) = read_proc_status();

    // CSR resource budget rejection via public BoundStore::recover + CodecError.
    let (budget_stream_kind, budget_stream_duration) = measure_rejection(
        &vec![0; STREAM_BYTES + 1],
        &store_id,
        &registry,
        STREAM_LIMIT,
    )?;
    let (budget_count_kind, budget_count_duration) = measure_rejection(
        &malformed_huge_count_stream(&store_id),
        &store_id,
        &registry,
        TYPE_KEYS_LIMIT,
    )?;

    let total_ms = ms(scenario_started.elapsed());

    let mut entries = vec![
        ("scenario", json_string(scenario.name)),
        ("scale", scenario.scale.to_string()),
        ("density", json_string(scenario.density)),
        ("mode", json_string(scenario.mode.label())),
        ("base_edges", expected_base_edges.to_string()),
        ("relations", relations_after.to_string()),
        ("products", products.to_string()),
        ("build_ms", json_number(build_ms)),
        ("derive_ms", json_number(derive_ms)),
        ("q_objects_median_us", json_number(q_objects.median_us)),
        ("q_objects_avg_us", json_number(q_objects.avg_us)),
        ("q_relations_median_us", json_number(q_relations.median_us)),
        ("q_relations_avg_us", json_number(q_relations.avg_us)),
        ("q_involving_median_us", json_number(q_involving.median_us)),
        ("q_involving_avg_us", json_number(q_involving.avg_us)),
        ("q_bindings_median_us", json_number(q_bindings.median_us)),
        ("q_bindings_avg_us", json_number(q_bindings.avg_us)),
    ];
    entries.extend(snapshots.fields());
    entries.extend([
        ("vm_hwm_kb", vm_hwm_kb.to_string()),
        ("vm_rss_kb", vm_rss_kb.to_string()),
        ("txn_commit_median_us", json_number(txn_commit.median_us)),
        ("txn_commit_avg_us", json_number(txn_commit.avg_us)),
        (
            "txn_rollback_median_us",
            json_number(txn_rollback.median_us),
        ),
        ("txn_rollback_avg_us", json_number(txn_rollback.avg_us)),
        ("txn_failed_median_us", json_number(txn_failed.median_us)),
        ("txn_failed_avg_us", json_number(txn_failed.avg_us)),
        ("cancel_iter_median_us", json_number(cancel_iter.median_us)),
        ("cancel_iter_avg_us", json_number(cancel_iter.avg_us)),
        (
            "cancel_tx_drop_median_us",
            json_number(cancel_tx_drop.median_us),
        ),
        ("cancel_tx_drop_avg_us", json_number(cancel_tx_drop.avg_us)),
        ("budget_stream_kind", json_string(budget_stream_kind)),
        ("budget_stream_us", json_number(us(budget_stream_duration))),
        ("budget_count_kind", json_string(budget_count_kind)),
        ("budget_count_us", json_number(us(budget_count_duration))),
        ("total_ms", json_number(total_ms)),
    ]);
    Ok(json_object(&entries))
}

fn parse_flat_json(line: &str) -> Result<BTreeMap<String, String>, String> {
    let trimmed = line.trim();
    let body = trimmed
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .ok_or_else(|| "JSON object must be wrapped in braces".to_owned())?;
    let chars: Vec<char> = body.chars().collect();
    let mut map = BTreeMap::new();
    let mut index = 0usize;
    while index < chars.len() {
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if index >= chars.len() {
            break;
        }
        let (key, next) = parse_json_string(&chars, index)?;
        index = next;
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if chars.get(index) != Some(&':') {
            return Err(format!("expected ':' after key {key}"));
        }
        index += 1;
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        let (value, next) = if chars.get(index) == Some(&'"') {
            let (text, next) = parse_json_string(&chars, index)?;
            (text, next)
        } else {
            let start = index;
            while index < chars.len() && chars[index] != ',' {
                index += 1;
            }
            (
                chars[start..index]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_owned(),
                index,
            )
        };
        map.insert(key, value);
        index = next;
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if chars.get(index) == Some(&',') {
            index += 1;
        }
    }
    Ok(map)
}

fn parse_json_string(chars: &[char], start: usize) -> Result<(String, usize), String> {
    if chars.get(start) != Some(&'"') {
        return Err("expected JSON string".to_owned());
    }
    let mut index = start + 1;
    let mut out = String::new();
    while index < chars.len() {
        match chars[index] {
            '"' => return Ok((out, index + 1)),
            '\\' => {
                index += 1;
                let escaped = *chars
                    .get(index)
                    .ok_or_else(|| "unterminated JSON escape".to_owned())?;
                match escaped {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => return Err(format!("unsupported JSON escape \\{other}")),
                }
            }
            other => out.push(other),
        }
        index += 1;
    }
    Err("unterminated JSON string".to_owned())
}

fn report_f64(reports: &[BTreeMap<String, String>], index: usize, key: &str) -> f64 {
    reports[index]
        .get(key)
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or_else(|| panic!("missing numeric field {key}"))
}

fn report_u64(reports: &[BTreeMap<String, String>], index: usize, key: &str) -> u64 {
    reports[index]
        .get(key)
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_else(|| panic!("missing integer field {key}"))
}

fn report_text<'a>(reports: &'a [BTreeMap<String, String>], index: usize, key: &str) -> &'a str {
    reports[index]
        .get(key)
        .map(String::as_str)
        .unwrap_or_else(|| panic!("missing text field {key}"))
}

fn print_summary(reports: &[BTreeMap<String, String>], wall_ms: f64) {
    println!(
        "=== meros-core performance matrix: {} scenarios ===",
        reports.len()
    );
    println!();
    println!("-- workload, build and derivation --");
    println!(
        "{:<22} {:>8} {:>10} {:>10} {:>9} {:>11} {:>11} {:>10}",
        "scenario",
        "nodes",
        "base_edges",
        "relations",
        "products",
        "build_ms",
        "derive_ms",
        "total_ms"
    );
    for index in 0..reports.len() {
        println!(
            "{:<22} {:>8} {:>10} {:>10} {:>9} {:>11.3} {:>11.3} {:>10.1}",
            report_text(reports, index, "scenario"),
            report_u64(reports, index, "scale"),
            report_u64(reports, index, "base_edges"),
            report_u64(reports, index, "relations"),
            report_u64(reports, index, "products"),
            report_f64(reports, index, "build_ms"),
            report_f64(reports, index, "derive_ms"),
            report_f64(reports, index, "total_ms")
        );
    }

    println!();
    println!("-- query latency (microseconds, median/avg) --");
    println!(
        "{:<22} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10}",
        "scenario",
        "objects_m",
        "objects_a",
        "rels_m",
        "rels_a",
        "involv_m",
        "involv_a",
        "bind_m",
        "bind_a"
    );
    for index in 0..reports.len() {
        println!(
            "{:<22} {:>10.3} {:>10.3} {:>10.3} {:>10.3} {:>10.3} {:>10.3} {:>10.3} {:>10.3}",
            report_text(reports, index, "scenario"),
            report_f64(reports, index, "q_objects_median_us"),
            report_f64(reports, index, "q_objects_avg_us"),
            report_f64(reports, index, "q_relations_median_us"),
            report_f64(reports, index, "q_relations_avg_us"),
            report_f64(reports, index, "q_involving_median_us"),
            report_f64(reports, index, "q_involving_avg_us"),
            report_f64(reports, index, "q_bindings_median_us"),
            report_f64(reports, index, "q_bindings_avg_us")
        );
    }

    println!();
    println!(
        "-- CSR export/recovery and memory (kB from /proc/self/status, before budget probe) --"
    );
    println!(
        "{:<22} {:>11} {:>11} {:>11} {:>18} {:>11} {:>11} {:>15} {:>10} {:>10}",
        "scenario",
        "export_m",
        "export_a",
        "bytes",
        "export_status",
        "recover_m",
        "recover_a",
        "recover_status",
        "vm_hwm_kb",
        "vm_rss_kb"
    );
    for index in 0..reports.len() {
        let export_ok = report_text(reports, index, "export_ok") == "true";
        let recover_ok = report_text(reports, index, "recover_ok") == "true";
        let export_status = if export_ok {
            "ok".to_owned()
        } else {
            report_text(reports, index, "export_error").to_owned()
        };
        let recover_status = if recover_ok {
            "ok".to_owned()
        } else if report_text(reports, index, "recover_error").is_empty() {
            "not-run".to_owned()
        } else {
            report_text(reports, index, "recover_error").to_owned()
        };
        let bytes = if export_ok {
            report_text(reports, index, "export_bytes")
        } else {
            "-"
        };
        let recovery_ms = |key| {
            if recover_ok {
                format!("{:.3}", report_f64(reports, index, key))
            } else {
                "-".to_owned()
            }
        };
        println!(
            "{:<22} {:>11.3} {:>11.3} {:>11} {:>18} {:>11} {:>11} {:>15} {:>10} {:>10}",
            report_text(reports, index, "scenario"),
            report_f64(reports, index, "export_median_ms"),
            report_f64(reports, index, "export_avg_ms"),
            bytes,
            export_status,
            recovery_ms("recover_median_ms"),
            recovery_ms("recover_avg_ms"),
            recover_status,
            report_u64(reports, index, "vm_hwm_kb"),
            report_u64(reports, index, "vm_rss_kb")
        );
    }

    println!();
    println!(
        "-- transactions, cancellation boundaries and resource budget (microseconds, median) --"
    );
    println!(
        "{:<22} {:>11} {:>11} {:>11} {:>11} {:>11} {:>13} {:>12}",
        "scenario",
        "commit",
        "rollback",
        "failed",
        "iter_drop",
        "tx_drop",
        "budget_stream",
        "budget_count"
    );
    for index in 0..reports.len() {
        println!(
            "{:<22} {:>11.3} {:>11.3} {:>11.3} {:>11.3} {:>11.3} {:>13.3} {:>12.3}",
            report_text(reports, index, "scenario"),
            report_f64(reports, index, "txn_commit_median_us"),
            report_f64(reports, index, "txn_rollback_median_us"),
            report_f64(reports, index, "txn_failed_median_us"),
            report_f64(reports, index, "cancel_iter_median_us"),
            report_f64(reports, index, "cancel_tx_drop_median_us"),
            report_f64(reports, index, "budget_stream_us"),
            report_f64(reports, index, "budget_count_us")
        );
    }

    let total_child_ms: f64 = (0..reports.len())
        .map(|index| report_f64(reports, index, "total_ms"))
        .sum();
    let max_hwm = (0..reports.len())
        .map(|index| report_u64(reports, index, "vm_hwm_kb"))
        .max()
        .unwrap_or(0);
    let max_rss = (0..reports.len())
        .map(|index| report_u64(reports, index, "vm_rss_kb"))
        .max()
        .unwrap_or(0);
    println!();
    println!(
        "total: scenarios={} wall_ms={:.1} child_total_ms_sum={:.1} max_vm_hwm_kb={} max_vm_rss_kb={}",
        reports.len(),
        wall_ms,
        total_child_ms,
        max_hwm,
        max_rss
    );
}

fn child_main(scenario_name: &str) -> ExitCode {
    let Some(scenario) = SCENARIOS
        .iter()
        .copied()
        .find(|scenario| scenario.name == scenario_name)
    else {
        eprintln!("unknown scenario: {scenario_name}");
        return ExitCode::from(2);
    };
    match run_scenario(scenario) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("scenario {scenario_name}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parent_main() -> ExitCode {
    let executable = match env::current_exe() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("failed to locate current executable: {error}");
            return ExitCode::FAILURE;
        }
    };
    let started = Instant::now();
    let mut reports = Vec::with_capacity(SCENARIOS.len());
    for scenario in SCENARIOS {
        let output = match Command::new(&executable)
            .arg("--one")
            .arg(scenario.name)
            .output()
        {
            Ok(output) => output,
            Err(error) => {
                eprintln!("failed to spawn scenario {}: {error}", scenario.name);
                return ExitCode::FAILURE;
            }
        };
        if !output.status.success() {
            eprintln!(
                "scenario {} exited with {}: {}",
                scenario.name,
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            return ExitCode::FAILURE;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let line = match stdout.lines().find(|line| !line.trim().is_empty()) {
            Some(line) => line,
            None => {
                eprintln!("scenario {} produced no JSON line", scenario.name);
                return ExitCode::FAILURE;
            }
        };
        let report = match parse_flat_json(line) {
            Ok(report) => report,
            Err(error) => {
                eprintln!("failed to parse JSON from {}: {error}", scenario.name);
                return ExitCode::FAILURE;
            }
        };
        if report.get("scenario").map(String::as_str) != Some(scenario.name) {
            eprintln!("scenario name mismatch for {}", scenario.name);
            return ExitCode::FAILURE;
        }
        reports.push(report);
    }
    let wall_ms = ms(started.elapsed());
    print_summary(&reports, wall_ms);
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [flag, name] if flag == "--one" => child_main(name),
        [] => parent_main(),
        _ => {
            eprintln!("usage: performance_matrix [--one <scenario>]");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn one_node() -> BoundStore {
        let mut store = BoundStore::new(StoreId::new("test").unwrap());
        store.register_type::<u32>(TYPE_KEY).unwrap();
        store.insert(7u32, Provenance::Declared).unwrap();
        store
    }

    #[test]
    fn small_snapshot_round_trips_and_probes_require_the_right_rejection() {
        let store = one_node();
        let registry = codec_registry();
        let bytes = store.export(&registry).unwrap();
        let stats = measure_snapshots(LARGE_FOREST, &store, &registry, &[], 0).unwrap();
        let report = parse_flat_json(&json_object(&stats.fields())).unwrap();
        assert_eq!(report["export_bytes"], bytes.len().to_string());
        assert_eq!(report["recover_ok"], "true");
        assert!(report["recover_median_ms"].parse::<f64>().is_ok());

        let id = store.store_id();
        let probe = |data: &[u8], expected| measure_rejection(data, id, &registry, expected);
        let count = malformed_huge_count_stream(id);
        let stream = vec![0; STREAM_BYTES + 1];
        assert_eq!(probe(&stream, STREAM_LIMIT).unwrap().0, "stream");
        assert_eq!(probe(&count, TYPE_KEYS_LIMIT).unwrap().0, "type_keys");
        assert!(probe(&count, STREAM_LIMIT).is_err());
        assert!(probe(&bytes, STREAM_LIMIT).is_err());
    }

    #[test]
    fn rejected_export_has_a_timing_but_no_bytes_or_recovery() {
        let mut store = one_node();
        store.insert(8u32, Provenance::Declared).unwrap();
        // Two individually valid payloads plus framing exceed the actual stream cap.
        let mut registry = CodecRegistry::new();
        registry
            .register_payload_codec(TYPE_KEY, 1, |_| Ok(vec![0; STREAM_BYTES / 2]), decode_u32)
            .unwrap();
        let stats = measure_snapshots(LARGE_FOREST, &store, &registry, &[], 0).unwrap();
        let report = parse_flat_json(&json_object(&stats.fields())).unwrap();
        assert_eq!(report["export_error"], "ResourceLimit:stream");
        assert!(report["export_median_ms"].parse::<f64>().is_ok());
        assert_eq!(report["recover_ok"], "false");
        for key in ["export_bytes", "recover_median_ms", "recover_avg_ms"] {
            assert_eq!(report[key], "null");
        }
    }

    #[test]
    fn only_the_first_large_forest_export_can_hit_the_stream_limit() {
        let store = one_node();
        let wrong_limit = CodecError::ResourceLimit {
            kind: "stream",
            limit: 1,
        };
        for (scenario, round, error) in [
            (SCENARIOS[0], 1, STREAM_LIMIT),
            (LARGE_FOREST, 1, TYPE_KEYS_LIMIT),
            (LARGE_FOREST, 1, wrong_limit),
            (LARGE_FOREST, 1, CodecError::Truncated),
            (LARGE_FOREST, 2, STREAM_LIMIT),
        ] {
            let calls = AtomicUsize::new(0);
            let mut registry = CodecRegistry::new();
            let encode = move |value: &u32| {
                if calls.fetch_add(1, Ordering::Relaxed) + 1 == round {
                    Err(error.clone())
                } else {
                    encode_u32(value)
                }
            };
            registry
                .register_payload_codec(TYPE_KEY, 1, encode, decode_u32)
                .unwrap();
            let failure = measure_snapshots(scenario, &store, &registry, &[], 0).unwrap_err();
            assert!(failure.contains(&format!("export round {round}")));
        }

        let calls = AtomicUsize::new(0);
        let mut registry = CodecRegistry::new();
        let decode = move |bytes: &[u8]| {
            if calls.fetch_add(1, Ordering::Relaxed) + 1 == EXPORT_ROUNDS {
                Err(STREAM_LIMIT)
            } else {
                decode_u32(bytes)
            }
        };
        registry
            .register_payload_codec(TYPE_KEY, 1, encode_u32, decode)
            .unwrap();
        let failure = measure_snapshots(LARGE_FOREST, &store, &registry, &[], 0).unwrap_err();
        assert!(failure.contains(&format!("recover round {EXPORT_ROUNDS}")));
    }
}
