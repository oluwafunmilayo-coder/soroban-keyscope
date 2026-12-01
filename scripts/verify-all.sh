#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/home/mxr/.cache/soroban29-target}"

echo "1/4 Running full soroban-keyscope Rust & E2E test suite..."
cargo test -j 2
rm -rf test_snapshots

TMP_DIR="$(mktemp -d -t keyscope-verify-XXXXXX)"
trap 'rm -rf "$TMP_DIR"' EXIT

cat > "$TMP_DIR/clean_vault.rs" <<'EOF'
#[contracttype]
pub enum VaultKey { Config, Admin, Balance(Address) }
EOF

echo "2/4 Scanning clean Soroban contract source (expect exit 0)..."
cargo run -q -- scan "$TMP_DIR/clean_vault.rs" --domain persistent --format markdown >/dev/null

echo "3/4 Running storage footprint & rent estimation..."
cargo run -q -- footprint "$TMP_DIR/clean_vault.rs" --domain persistent --rent-ledgers 100000 --format markdown >/dev/null

cat > "$TMP_DIR/colliding.rs" <<'EOF'
#[contracttype]
pub enum AdminKey { Config }
#[contracttype]
pub enum PoolKey { Config }
EOF

echo "4/4 Verifying intra-contract XDR collision detection (expect exit 1 + SARIF)..."
set +e
cargo run -q -- scan "$TMP_DIR/colliding.rs" --format sarif --out "$TMP_DIR/report.sarif.json" >/dev/null
RC=$?
set -e
if [ "$RC" -ne 1 ]; then
  echo "Expected exit code 1 for intra-contract XDR collision, got $RC" >&2
  exit 1
fi

echo "All soroban-keyscope verification checks passed."
