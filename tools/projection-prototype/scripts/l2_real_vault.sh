#!/usr/bin/env bash
# End-to-end L2 validation over a real mcbtodo Vault.
#
# Requirements:
#   - MCBTODO_BIN: path to a built mcbtodo CLI with `projection export`
#   - VAULT_SRC: a real mcbtodo Markdown Vault directory to copy/mutate
#
# The consumer binary depends only on crates.io `meros-core = "0.3.0"`.
set -euo pipefail

TOOL_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MCBTODO_BIN="${MCBTODO_BIN:-$(command -v mcbtodo || true)}"
VAULT_SRC="${VAULT_SRC:-$TOOL_DIR/tests/fixtures/projection-vault}"
if [[ -z "$MCBTODO_BIN" || ! -x "$MCBTODO_BIN" ]]; then
  echo "error: set MCBTODO_BIN to an executable mcbtodo build with projection export" >&2
  exit 2
fi
if [[ ! -d "$VAULT_SRC" ]]; then
  echo "error: VAULT_SRC is not a directory: $VAULT_SRC" >&2
  exit 2
fi

WORK="${L2_WORKDIR:-$(mktemp -d)}"
echo "work_dir=$WORK"

cd "$TOOL_DIR"
cargo build --release --locked
cargo build --release --locked --example l2_probe
BIN="$TOOL_DIR/target/release/projection-prototype"
PROBE="$TOOL_DIR/target/release/examples/l2_probe"

VAULT="$WORK/vault"
mkdir -p "$WORK"
cp -a "$VAULT_SRC" "$VAULT"

echo "== export snapshot 1 from real Vault =="
"$MCBTODO_BIN" projection export \
  --vault "$VAULT" \
  --output "$WORK/snap1" \
  --observed-at 2026-11-20T00:00:00Z

echo "== snapshot check =="
"$BIN" check "$WORK/snap1"

echo "== import snapshot 1 =="
"$BIN" apply --state "$WORK/state" --format csr "$WORK/snap1"

echo "== recover in a new process and query relations =="
"$BIN" recover --state "$WORK/state" --vault "$VAULT"

echo "== mutate real Vault (changed work unit + added work unit) =="
python3 - "$VAULT" <<'PY'
from pathlib import Path
import sys
vault = Path(sys.argv[1])
implement = vault / "projects/demo/units/implement.md"
text = implement.read_text()
text = text.replace("status: in_progress", "status: completed")
text = text.replace("priority: urgent", "priority: high")
text = text.replace(
    "depends_on: [30000000-0000-4000-8000-000000000001]",
    "depends_on: []",
)
implement.write_text(text)
(vault / "projects/demo/units/verify.md").write_text(
    """---
schema: mcbtodo.work-unit/v1
id: 30000000-0000-4000-8000-000000000003
project_id: 10000000-0000-4000-8000-000000000001
parent_task_id: 02051d37-d7d9-4331-88f5-ce38a1a36f05
status: todo
priority: normal
estimated_minutes: 45
depends_on: [30000000-0000-4000-8000-000000000002]
tags: [verify]
---

# Verify Projection

New work unit added after the first export.
"""
)
PY

echo "== export snapshot 2 from mutated real Vault =="
"$MCBTODO_BIN" projection export \
  --vault "$VAULT" \
  --output "$WORK/snap2" \
  --observed-at 2026-11-21T00:00:00Z

echo "== incremental transactional update with snapshot 2 =="
"$BIN" apply --state "$WORK/state" --format csr "$WORK/snap2"

echo "== export JSON state and CSR state =="
"$BIN" export --from "$WORK/state" --format json --to "$WORK/state-json"
"$BIN" export --from "$WORK/state" --format csr --to "$WORK/state-csr"

echo "== recover both exports in new processes =="
"$BIN" recover --state "$WORK/state-json" --vault "$VAULT" > "$WORK/recover-json.json"
"$BIN" recover --state "$WORK/state-csr" --vault "$VAULT" > "$WORK/recover-csr.json"
python3 - "$WORK/recover-json.json" "$WORK/recover-csr.json" <<'PY'
import json, sys
j = json.load(open(sys.argv[1]))
c = json.load(open(sys.argv[2]))
assert j["outcome"] == "recovered" and c["outcome"] == "recovered"
assert j["snapshot_id"] == c["snapshot_id"]
assert j["generation"] == c["generation"] == 2
assert j["dependency_order"] == c["dependency_order"]
assert j["drift"]["outcome"] == "clean" and c["drift"]["outcome"] == "clean"
assert j["dependency_order"][-1] == "30000000-0000-4000-8000-000000000003"
print("json/csr recovery parity: ok")
PY

echo "== drift detection after Vault mutation without re-export =="
cp "$VAULT/projects/demo/project.md" "$WORK/project.md.orig"
printf '\n<!-- drift -->\n' >> "$VAULT/projects/demo/project.md"
set +e
"$BIN" drift --state "$WORK/state-csr" --vault "$VAULT" > "$WORK/drift.json"
drift_rc=$?
"$BIN" recover --state "$WORK/state" --vault "$VAULT" > "$WORK/recover-drifted.json"
recover_rc=$?
set -e
if [[ "$drift_rc" -ne 1 || "$recover_rc" -ne 1 ]]; then
  echo "expected drift exits 1/1, got $drift_rc/$recover_rc" >&2
  exit 1
fi
cat "$WORK/drift.json"
python3 - "$WORK/drift.json" "$WORK/recover-drifted.json" <<'PY'
import json, sys
report = json.load(open(sys.argv[1]))
recover = json.load(open(sys.argv[2]))
assert report["outcome"] == "drifted"
assert report["changed"] == ["projects/demo/project.md"]
assert recover["drift"]["changed"] == ["projects/demo/project.md"]
print("drift detection: ok")
PY
cp "$WORK/project.md.orig" "$VAULT/projects/demo/project.md"
"$BIN" drift --state "$WORK/state-csr" --vault "$VAULT" > "$WORK/drift-clean.json"
python3 - "$WORK/drift-clean.json" <<'PY'
import json, sys
report = json.load(open(sys.argv[1]))
assert report["outcome"] == "clean"
print("drift cleared after restore: ok")
PY

echo "== probe metrics (release) =="
"$PROBE" "$WORK/snap1" "$WORK/snap2" "$VAULT" > "$WORK/probe.json"
cat "$WORK/probe.json"

echo "== adapter LOC =="
wc -l "$TOOL_DIR"/src/*.rs "$TOOL_DIR"/tests/*.rs "$TOOL_DIR"/examples/*.rs

echo "l2_real_vault: ok"
