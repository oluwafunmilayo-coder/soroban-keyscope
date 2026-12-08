#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

if [[ $# != 1 ]]; then
  printf 'Usage: bash scripts/verify-flagship.sh <new-output-directory>\n' >&2
  exit 2
fi

mkdir -p -- "$(dirname -- "$1")"
mkdir -- "$1"
output=$(cd -- "$1" && pwd -P)
mkdir -- "$output/evidence"
evidence="$output/evidence"

stellar_revision=a9a06d13ae5f3c479b045f64f909e54cb01aaa27
sorobase_revision=4d553efb8b17e9acf418165cccc7aa944ec997b3
stellar="$output/stellar"
sorobase="$output/sorobase"
binary="$PWD/target/debug/soroban-keyscope"
consumer="$PWD/target/sorobase-consumer/bin/storage-schema"
sdk30_target="$PWD/target/sdk30"

checkout() {
  local url=$1 revision=$2 directory=$3
  git init --quiet "$directory"
  git -C "$directory" fetch --quiet --depth 1 --no-tags "$url" "$revision"
  git -C "$directory" -c advice.detachedHead=false checkout --quiet --detach FETCH_HEAD
  test "$(git -C "$directory" rev-parse HEAD)" = "$revision"
}

expect_partial() {
  local status=0
  "$@" || status=$?
  if [[ $status != 1 ]]; then
    printf 'Expected a partial result (exit 1), received exit %s\n' "$status" >&2
    return 1
  fi
}

capture() {
  local name=$1 status=0
  shift
  {
    printf '%q ' "$@"
    printf '\n'
  } >> "$evidence/sdk30.commands.log"
  "$@" > "$evidence/$name.stdout" 2> "$evidence/$name.stderr" || status=$?
  printf '%s exit %s\n' "$name" "$status" >> "$evidence/sdk30.commands.log"
  cat "$evidence/$name.stdout"
  cat "$evidence/$name.stderr" >&2
  return "$status"
}

# Keep metadata on our tested toolchain even when upstream pins an older Rust.
active_toolchain=$(rustup show active-toolchain)
export RUSTUP_TOOLCHAIN=${active_toolchain%% *}

set -x
{
  git rev-parse HEAD
  git --no-optional-locks status --short --untracked-files=all
  rustc -Vv
  cargo -V
  printf 'Stellar examples %s\nSorobase %s\n' "$stellar_revision" "$sorobase_revision"
  cargo metadata --locked --offline --no-deps --format-version 1 \
    --manifest-path docs/experiments/sdk-reference/Cargo.toml |
    jq -er '.packages[].dependencies[] | select(.name == "soroban-sdk") | .req'
} > "$evidence/environment.txt"
sha256sum Cargo.toml Cargo.lock rust-toolchain.toml src/*.rs scripts/verify*.{sh,py} \
  docs/experiments/sdk-reference/{Cargo.toml,Cargo.lock,src/main.rs,xdr.txt} \
  docs/experiments/sdk30-reference/{Cargo.toml,Cargo.lock,src/bin/snapshot-entries.rs} \
  tests/fixtures/workspace/vault/src/keys/nested.rs > "$evidence/source.sha256"

bash scripts/verify-all.sh
cargo run --locked --manifest-path docs/experiments/sdk-reference/Cargo.toml \
  > "$evidence/sdk-reference.xdr.txt"
diff -u docs/experiments/sdk-reference/xdr.txt "$evidence/sdk-reference.xdr.txt"

checkout https://github.com/stellar/soroban-examples.git "$stellar_revision" "$stellar"
checkout https://github.com/sorobase/storage-schema.git "$sorobase_revision" "$sorobase"

sdk30_reference=docs/experiments/sdk30-reference/Cargo.toml
capture sdk30-reference-tree cargo tree --locked --manifest-path "$sdk30_reference" --prefix none
capture sdk30-reference env CARGO_TARGET_DIR="$sdk30_target" \
  cargo run --locked --manifest-path "$sdk30_reference"
capture sdk30-xdr-diff diff -u docs/experiments/sdk-reference/xdr.txt "$evidence/sdk30-reference.stdout"

replay="$output/sdk30-replay"
mkdir "$replay"
for package in increment ttl token; do
  # Export only build inputs. The host must write each snapshot from scratch.
  git -C "$stellar" archive HEAD "$package/src" "$package/Cargo.toml" "$package/Cargo.lock" |
    tar -x -C "$replay"
  capture "sdk30-$package-test" env CARGO_TARGET_DIR="$sdk30_target" \
    cargo test --locked --manifest-path "$replay/$package/Cargo.toml" --lib
done
python3 scripts/verify-stellar-examples.py "$binary" "$stellar" "$evidence/stellar" \
  --sdk30-replay "$replay" --sdk30-reference-lock "${sdk30_reference%/*}/Cargo.lock"

compiler=$(rustc --version | cut -d ' ' -f 2)
cargo +"$compiler" install --locked --version '=0.1.0' \
  --root "$PWD/target/sorobase-consumer" sik-storage-schema-cli
"$consumer" --version >> "$evidence/environment.txt"
for package in increment ttl; do
  capture "sdk30-$package-sorobase-lint" \
    "$consumer" lint --deny-warnings --schema "$evidence/stellar/$package.sidecar.json" \
    > "$evidence/$package.sorobase-lint.json"
  jq -e '.notes == []' "$evidence/$package.sorobase-lint.json" > /dev/null
  capture "sdk30-$package-snapshot-xdr" env CARGO_TARGET_DIR="$sdk30_target" \
    cargo run --locked --manifest-path "$sdk30_reference" --bin snapshot-entries \
    < "$evidence/stellar/$package.sdk30.snapshot.json" > "$evidence/$package.sdk30.entries.json"
  capture "sdk30-$package-sorobase-decode" \
    "$consumer" decode --strict --schema "$evidence/stellar/$package.sidecar.json" \
    --entries "$evidence/$package.sdk30.entries.json" > "$evidence/$package.sdk30.decode.json"
done
jq -e '.summary.total == 1 and .summary.by_status.matched == 1
  and ([.entries[] | [.name, .durability, .value_type, .value]] == [["COUNTER", "instance", "u32", 3]])' \
  "$evidence/increment.sdk30.decode.json" > /dev/null
jq -e '.summary.total == 3 and .summary.by_status.matched == 3
  and ([.entries[] | [.durability, .value_type, .value]] | sort) ==
    [["instance", "i32", 1], ["persistent", "i32", 0], ["temporary", "i32", 2]]' \
  "$evidence/ttl.sdk30.decode.json" > /dev/null

# Sorobase's own SDK capture supplies a second check of the counter's stored type.
cp -- "$sorobase/fixtures/testhost/increment.entries.json" "$evidence/sorobase-increment.entries.json"
"$consumer" decode --strict --schema "$evidence/stellar/increment.sidecar.json" \
  --entries "$evidence/sorobase-increment.entries.json" > "$evidence/increment.sorobase-decode.json"
jq -e '.summary.total == 1 and .summary.by_status.matched == 1
  and .entries[0].name == "COUNTER" and .entries[0].durability == "instance"
  and .entries[0].value_type == "u32"' "$evidence/increment.sorobase-decode.json" > /dev/null

# The unannotated OpenZeppelin demo calls into dependencies and uses method macros.
expect_partial "$binary" analyze "$sorobase/demos" |
  jq '.workspace = "sorobase/demos"' > "$evidence/sorobase-demos.analysis.json"
id=$(jq -er '[.contracts[] | select(.id | startswith("ssc-demo-oz-pausable["))] |
  if length == 1 then .[0].id else error("expected one OpenZeppelin contract") end' \
  "$evidence/sorobase-demos.analysis.json")
jq -e --arg id "$id" '.contracts[] | select(.id == $id) |
  .partial and any(.diagnostics[]; .blocks_export and .code == "unresolved_env_call")
  and any(.accesses[]; .domain == "instance" and .key.name == "OWNER" and .value_type == "Address")' \
  "$evidence/sorobase-demos.analysis.json" > /dev/null
expect_partial "$binary" sidecar "$sorobase/demos" --contract "$id" \
  --out "$evidence/oz-pausable.sidecar.json" 2> "$evidence/oz-pausable.export-refusal.txt"
test ! -e "$evidence/oz-pausable.sidecar.json"
printf 'Flagship evidence: %s\n' "$evidence"
