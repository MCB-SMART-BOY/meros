#!/usr/bin/env python3
"""Audit local workspace crate versions/source against cached crates.io data.

This is a release-preflight helper: it checks each publishable workspace
member's version against the local Cargo sparse-index cache (latest published)
and compares its `src/**/*.rs` files against the matching
`{name}-{version}.crate` archive present in the local Cargo registry cache (or
supplied with --archive-dir). It does not use the network and never publishes
anything.

Usage:
    python3 scripts/audit-published-crates.py [--root PATH] [--archive-dir DIR ...]

Cached archives missing from the registry cache can be downloaded from
static.crates.io into a directory passed with --archive-dir.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
import tarfile
import tempfile
from pathlib import Path

SKIP_DIRS = {"target", ".git"}


def read_toml_string(text: str, key: str) -> str | None:
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith(key) and "=" in stripped:
            value = stripped.split("=", 1)[1].strip()
            if value.startswith('"') and value.endswith('"'):
                return value[1:-1]
    return None


def workspace_members(root: Path) -> list[tuple[str, str, Path]]:
    cargo = (root / "Cargo.toml").read_text(encoding="utf-8")
    members_block = cargo.split("members = [", 1)[1].split("]", 1)[0]
    members: list[tuple[str, str, Path]] = []
    for raw in members_block.splitlines():
        item = raw.strip().strip(",").strip()
        if not item:
            continue
        member = item.strip('"')
        member_dir = root / member
        manifest = (member_dir / "Cargo.toml").read_text(encoding="utf-8")
        package_part = manifest.split("[package]", 1)[1].split("\n[", 1)[0]
        name = read_toml_string(package_part, "name")
        version = read_toml_string(package_part, "version")
        if not name or not version:
            continue
        if any(
            line.strip().startswith("publish") and "false" in line
            for line in package_part.splitlines()
        ):
            continue
        members.append((name, version, member_dir))
    return sorted(members)


def registry_caches() -> list[Path]:
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    cache_root = cargo_home / "registry" / "cache"
    if not cache_root.is_dir():
        return []
    return sorted(path for path in cache_root.iterdir() if path.is_dir())


def compare_crate(name: str, version: str, crate_dir: Path, archive: Path) -> list[str]:
    differences: list[str] = []
    local_src = crate_dir / "src"
    with tempfile.TemporaryDirectory(prefix="meros-crate-audit-") as temp:
        temp_path = Path(temp)
        with tarfile.open(archive, "r:gz") as tar:
            try:
                tar.extractall(temp_path, filter="data")
            except TypeError:
                # Older Python versions do not support extraction filters;
                # archives come from the local Cargo registry cache.
                tar.extractall(temp_path)
        roots = list(temp_path.iterdir())
        if len(roots) != 1:
            return [f"unexpected archive top-level entries: {[p.name for p in roots]}"]
        archived_src = roots[0] / "src"
        if not archived_src.is_dir():
            return ["archive has no src directory"]
        local_files = {
            p.relative_to(local_src): p
            for p in sorted(local_src.rglob("*.rs"))
            if p.is_file()
        }
        archived_files = {
            p.relative_to(archived_src): p
            for p in sorted(archived_src.rglob("*.rs"))
            if p.is_file()
        }
        for rel in sorted(set(local_files) | set(archived_files)):
            local_file = local_files.get(rel)
            archived_file = archived_files.get(rel)
            if local_file is None:
                differences.append(f"src/{rel}: only in archive")
            elif archived_file is None:
                differences.append(f"src/{rel}: only in repository")
            elif local_file.read_bytes() != archived_file.read_bytes():
                differences.append(f"src/{rel}: content differs")
    return differences


def registry_index_caches() -> list[Path]:
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    index_root = cargo_home / "registry" / "index"
    if not index_root.is_dir():
        return []
    caches: list[Path] = []
    for index_dir in sorted(index_root.iterdir()):
        cache_dir = index_dir / ".cache"
        if cache_dir.is_dir():
            caches.append(cache_dir)
    return caches


def published_versions(name: str, caches: list[Path]) -> list[str] | None:
    if not name or len(name) < 4:
        return None
    relative = Path(name[:2]) / name[2:4] / name
    for cache_dir in caches:
        candidate = cache_dir / relative
        if not candidate.is_file():
            continue
        raw = candidate.read_bytes()
        versions = [
            match.group(1).decode("ascii")
            for match in re.finditer(rb'"vers":"([^"]+)"', raw)
        ]
        if versions:
            return versions
        return None
    return None


def version_key(version: str) -> tuple[int, ...]:
    numbers = []
    for part in version.split("."):
        digits = "".join(ch for ch in part if ch.isdigit())
        numbers.append(int(digits) if digits else 0)
    return tuple(numbers)



def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="Meros repository root (default: parent of scripts/)",
    )
    parser.add_argument(
        "--archive-dir",
        type=Path,
        action="append",
        default=[],
        help="additional directory containing downloaded .crate archives",
    )
    args = parser.parse_args()
    root = args.root.resolve()
    caches = list(args.archive_dir) + registry_caches()
    if not caches:
        print("No local Cargo registry cache directory found.", file=sys.stderr)
        return 2
    drifted = 0
    unverified = 0
    checked = 0
    version_mismatches = 0
    index_caches = registry_index_caches()
    for name, version, crate_dir in workspace_members(root):
        versions = published_versions(name, index_caches)
        if versions is None:
            print(f"VERSION?   {name} {version}: local registry index cache missing")
        elif version not in versions:
            version_mismatches += 1
            print(
                f"VERSION!  {name} {version}: not in published versions {sorted(set(versions), key=version_key)}"
            )
        else:
            latest = max(versions, key=version_key)
            if version == latest:
                print(f"VERSION_OK {name} {version} (latest published)")
            else:
                print(
                    f"VERSION?  {name} {version}: published newer version {latest} exists"
                )
        archive = None
        for cache in caches:
            candidate = cache / f"{name}-{version}.crate"
            if candidate.is_file():
                archive = candidate
                break
        if archive is None:
            print(f"UNVERIFIED {name} {version}: no cached .crate archive")
            unverified += 1
            continue
        differences = compare_crate(name, version, crate_dir, archive)
        checked += 1
        if differences:
            drifted += 1
            print(f"DRIFT      {name} {version}:")
            for difference in differences:
                print(f"  - {difference}")
        else:
            print(f"OK         {name} {version}")
    print(
        f"summary: {checked} checked, {drifted} drifted, {unverified} unverified, "
        f"{version_mismatches} version mismatches (local registry cache; no network)"
    )
    return 1 if drifted or version_mismatches else 0


if __name__ == "__main__":
    raise SystemExit(main())
