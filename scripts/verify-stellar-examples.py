#!/usr/bin/env python3
"""Compare generated schemas with pinned Soroban SDK ledger snapshots."""

import argparse
from functools import partial
import json
import pathlib
import shlex
import subprocess
import tomllib

REVISION = "a9a06d13ae5f3c479b045f64f909e54cb01aaa27"
SNAPSHOTS = {
    "increment": "test.1.json",
    "ttl": "test_extend_ttl_behavior.1.json",
}
SDK30_PACKAGES = {
    "soroban-sdk": "30.0.0",
    "soroban-env-host": "30.0.1",
    "stellar-xdr": "30.0.0",
}


def run_command(args, expected, *, log_path):
    result = subprocess.run(args, text=True, capture_output=True, check=False)
    with log_path.open("a", encoding="utf-8") as log:
        print(f"$ {shlex.join(map(str, args))}\nexit {result.returncode}", file=log)
        print(f"stdout:\n{result.stdout}stderr:\n{result.stderr}", file=log)
    if result.returncode != expected:
        raise RuntimeError(f"{args} exited {result.returncode}, expected {expected}\n{result.stderr}")
    return result


def sdk30_versions(lock):
    with lock.open("rb") as file:
        packages = tomllib.load(file)["package"]
    for name, version in SDK30_PACKAGES.items():
        found = [item["version"] for item in packages if item["name"] == name]
        if found != [version]:
            raise ValueError(f"{lock}: expected {name} {version}, found {found}")
    return SDK30_PACKAGES


def replay_snapshot(replay, output, package, snapshot_path):
    raw = (replay / package / "test_snapshots" / "test" / snapshot_path).read_bytes()
    (output / f"{package}.sdk30.snapshot.json").write_bytes(raw)
    snapshot = json.loads(raw)
    if snapshot["ledger"]["protocol_version"] != 30:
        raise ValueError(f"{package}: expected SDK host protocol 30 in regenerated snapshot")
    return snapshot


def verify_nested_allowance(snapshot):
    def fields(value):
        return {entry["key"]["symbol"]: next(iter(entry["val"])) for entry in value["map"]}

    for entry in snapshot["ledger"]["ledger_entries"]:
        data = entry["entry"]["data"].get("contract_data")
        if not data or data["durability"] != "temporary" or not isinstance(data["key"], dict):
            continue
        key = data["key"].get("vec")
        if key and key[0] == {"symbol": "Allowance"}:
            if (len(key) != 2 or fields(key[1]) != {"from": "address", "spender": "address"}
                    or fields(data["val"]) != {"amount": "i128", "live_until_ledger": "u32"}):
                raise ValueError("token: unexpected nested allowance key or value")
            return
    raise ValueError("token: expected a temporary allowance in the regenerated snapshot")


def observed(snapshot):
    rows = set()
    for entry in snapshot["ledger"]["ledger_entries"]:
        data = entry["entry"]["data"].get("contract_data")
        if not data:
            continue
        if data["key"] == "ledger_key_contract_instance":
            values = data["val"]["contract_instance"]["storage"] or []
            domain = "instance"
        else:
            values = [data]
            domain = data["durability"]
        for value in values:
            rows.add((domain, json.dumps(value["key"], sort_keys=True), next(iter(value["val"]))))
    return rows


def predicted(sidecar):
    rows = set()
    for entry in sidecar["keys"]:
        pattern = entry["key"]
        if "tagged" in pattern:
            if pattern["tagged"]["fields"]:
                raise ValueError("this experiment expects concrete unit keys")
            pattern = {"vec": [{"symbol": pattern["tagged"]["tag"]}]}
        rows.add((entry["durability"], json.dumps(pattern, sort_keys=True), entry["value"]))
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=pathlib.Path)
    parser.add_argument("checkout", type=pathlib.Path)
    parser.add_argument("output", type=pathlib.Path)
    parser.add_argument("--sdk30-replay", type=pathlib.Path)
    parser.add_argument("--sdk30-reference-lock", type=pathlib.Path)
    args = parser.parse_args()
    if bool(args.sdk30_replay) != bool(args.sdk30_reference_lock):
        parser.error("--sdk30-replay and --sdk30-reference-lock must be used together")
    binary = args.binary.resolve()
    checkout = args.checkout.resolve()
    args.output.mkdir()
    run = partial(run_command, log_path=args.output / "commands.log")
    git = ["git", "-C", checkout]
    if run([*git, "rev-parse", "HEAD"], 0).stdout.strip() != REVISION:
        raise ValueError(f"expected immutable Stellar examples revision {REVISION}")
    if run([*git, "status", "--porcelain", "--untracked-files=no"], 0).stdout:
        raise ValueError("expected unmodified tracked upstream files")

    summary = {"upstream": REVISION, "results": {}}
    if args.sdk30_replay:
        summary["sdk30"] = {
            "reference": sdk30_versions(args.sdk30_reference_lock),
            "upstream": {
                name: sdk30_versions(checkout / name / "Cargo.lock")
                for name in (*SNAPSHOTS, "token")
            },
        }
    for name, snapshot_name in SNAPSHOTS.items():
        package = checkout / name
        report = json.loads(run([binary, "analyze", package], 0).stdout)
        if report["partial"] or len(report["contracts"]) != 1 or report["contracts"][0]["partial"]:
            raise ValueError(f"{name}: expected exactly one complete contract")
        contract = report["contracts"][0]["id"]
        sidecar = json.loads(run([binary, "sidecar", package, "--contract", contract], 0).stdout)
        report["workspace"] = name
        write(args.output / f"{name}.analysis.json", report)
        schema_path = args.output / f"{name}.sidecar.json"
        write(schema_path, sidecar)
        run([binary, "validate", schema_path], 0)
        raw_snapshot = (package / "test_snapshots" / "test" / snapshot_name).read_bytes()
        (args.output / f"{name}.snapshot.json").write_bytes(raw_snapshot)
        snapshot = json.loads(raw_snapshot)
        expected, actual = observed(snapshot), predicted(sidecar)
        summary["results"][name] = {
            "snapshot": f"{name}/test_snapshots/test/{snapshot_name}",
            "analyze_exit": 0,
            "sidecar_exit": 0,
            "validate_exit": 0,
            "matched": sorted(expected & actual),
            "missing": sorted(expected - actual),
            "unexpected": sorted(actual - expected),
        }
        if not expected or expected != actual or len(sidecar["keys"]) != len(actual):
            raise ValueError(f"{name} schema differs from the upstream SDK snapshot")
        if args.sdk30_replay:
            replay = replay_snapshot(args.sdk30_replay, args.output, name, snapshot_name)
            if observed(replay) != actual:
                raise ValueError(f"{name} schema differs from the regenerated SDK 30 snapshot")
            summary["results"][name]["sdk30_host_comparison"] = "matched"

    report = json.loads(run([binary, "analyze", checkout / "token"], 1).stdout)
    if not report["partial"] or len(report["contracts"]) != 1:
        raise ValueError("token: expected exactly one contract in a partial report")
    contract = report["contracts"][0]
    allowance_sites = [
        access for access in contract["accesses"]
        if access["location"]["file"] == "src/allowance.rs"
    ]
    if (not contract["partial"] or len(contract["accesses"]) != 9
            or len(allowance_sites) != 3 or any(access["key"] is not None for access in allowance_sites)
            or not any(d["code"] == "unresolved_key" and d["blocks_export"]
                       for d in contract["diagnostics"])):
        raise ValueError("token: expected nine accesses and three unresolved allowance sites")
    result = run(
        [binary, "sidecar", checkout / "token", "--contract", contract["id"],
         "--out", args.output / "token.sidecar.json"], 1
    )
    if result.stdout or (args.output / "token.sidecar.json").exists():
        raise ValueError("partial token analysis emitted a sidecar")
    (args.output / "token.export-refusal.txt").write_text(result.stderr, encoding="utf-8")
    report["workspace"] = "token"
    write(args.output / "token.analysis.json", report)
    summary["results"]["token"] = {
        "analyze_exit": 1,
        "sidecar_exit": 1,
        "storage_accesses": len(report["contracts"][0]["accesses"]),
        "unresolved_keys": sum(access["key"] is None for access in report["contracts"][0]["accesses"]),
        "diagnostics": len(report["diagnostics"]) + len(contract["diagnostics"]),
    }
    if args.sdk30_replay:
        replay = replay_snapshot(args.sdk30_replay, args.output, "token", "test.1.json")
        verify_nested_allowance(replay)
        summary["results"]["token"]["sdk30_host_comparison"] = "nested allowance captured; export refused"
    write(args.output / "results.json", summary)
    print(json.dumps(summary, indent=2))


def write(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
