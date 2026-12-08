#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

if [[ $# != 1 ]]; then
  printf 'Usage: bash scripts/verify-keeper.sh <new-output-directory>\n' >&2
  exit 2
fi

binary="$PWD/target/debug/soroban-keyscope"
consumer="$PWD/target/sorobase-consumer/bin/storage-schema"
if [[ ! -x "$binary" || ! -x "$consumer" ]]; then
  printf 'Run scripts/verify-flagship.sh first to build Keyscope and install the pinned Sorobase CLI.\n' >&2
  exit 2
fi

mkdir -- "$1"
output=$(cd -- "$1" && pwd -P)
upstream="$output/upstream"
revision=06d5749bee192bea4258a53abaf7e192d245a466
id='time-window-condition[time_window_condition]@contracts/conditions/time-window/Cargo.toml::TimeWindowCondition'
registry='keeper-registry[keeper_registry]@contracts/keeper-registry/Cargo.toml::KeeperRegistry'

capture() {
  local label=$1 expected=$2 status=0
  shift 2
  "$@" > "$output/$label.stdout" 2> "$output/$label.stderr" || status=$?
  {
    printf '%q ' "$@"
    printf '\n%s exit %s (expected %s)\n' "$label" "$status" "$expected"
  } >> "$output/commands.log"
  if [[ $status != "$expected" ]]; then
    cat "$output/$label.stderr" >&2
    printf '%s exited %s, expected %s\n' "$label" "$status" "$expected" >&2
    return 1
  fi
}

active_toolchain=$(rustup show active-toolchain)
export RUSTUP_TOOLCHAIN=${active_toolchain%% *}
{
  git rev-parse HEAD
  git --no-optional-locks status --short --untracked-files=all
  rustc -V
  "$consumer" --version
  sha256sum "$binary" scripts/verify-keeper.sh
} > "$output/environment.txt"
test "$("$consumer" --version)" = 'storage-schema 0.1.0'

capture init 0 git init --quiet "$upstream"
capture fetch 0 git -C "$upstream" fetch --quiet --no-tags --depth 1 https://github.com/soroban-tooling/soroban-keeper-network.git "$revision"
capture checkout 0 git -C "$upstream" -c advice.detachedHead=false checkout --quiet --detach FETCH_HEAD
test "$(git -C "$upstream" rev-parse HEAD)" = "$revision"
printf '%s\n' "$revision" > "$output/upstream.commit"

capture analysis 1 "$binary" analyze "$upstream"
jq -e --arg positive "$id" --arg negative "$registry" '
  .partial and
  any(.contracts[]; .id == $positive and (.partial | not) and (.accesses | length) == 7) and
  any(.contracts[]; .id == $negative and .partial and
    any(.diagnostics[]; .blocks_export and .code == "unresolved_env_call"))
' "$output/analysis.stdout" > /dev/null
capture time-window-sidecar 0 "$binary" sidecar "$upstream" --contract "$id" --out "$output/time-window.sidecar.json"
jq -e '([.keys[] | [.name, .durability, .value]] | sort) ==
  [["DataKey::End","persistent","u64"],["DataKey::Initialized","persistent","bool"],["DataKey::Start","persistent","u64"]]' \
  "$output/time-window.sidecar.json" > /dev/null
capture time-window-validate 0 "$binary" validate "$output/time-window.sidecar.json"
capture time-window-lint 0 "$consumer" lint --deny-warnings --schema "$output/time-window.sidecar.json"
jq -e '.notes == []' "$output/time-window-lint.stdout" > /dev/null
capture registry-refusal 1 "$binary" sidecar "$upstream" --contract "$registry" --out "$output/registry.sidecar.json"
test ! -s "$output/registry-refusal.stdout"
test ! -e "$output/registry.sidecar.json"
test -z "$(git -C "$upstream" status --porcelain --untracked-files=all)"

jq '{contracts: [.contracts[] | {id, partial, accesses: (.accesses | length),
  diagnostic_codes: ([.diagnostics[].code] | unique)}]}' "$output/analysis.stdout" > "$output/results.json"
printf 'Keeper Network evidence: %s\n' "$output"
