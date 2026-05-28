#!/usr/bin/env python3
"""On-chain benchmark: deploy contract, run createElection / commitVote / revealVote
for voter-count scenarios (10, 100, 1000) and record actual gas consumption + latency.

Prerequisites:
  - mxpy installed and on PATH
  - wallet.pem (organizer) and wallets/1.pem (voter) present
  - voting-app/output/main.wasm built
"""

import json
import os
import re
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

# ── Setup paths ──────────────────────────────────────────────────────────────

ROOT = Path(__file__).resolve().parent.parent
WASM = ROOT / "voting-app" / "output" / "main.wasm"
ORGANIZER_PEM = ROOT / "wallet.pem"
VOTER_PEM = ROOT / "wallets" / "1.pem"
PROXY = "https://devnet-gateway.multiversx.com"
API = "https://devnet-api.multiversx.com"
CHAIN = "D"
OUTPUT_DIR = ROOT / "merkle-service" / "output"

# ── Imports from merkle service ──────────────────────────────────────────────

sys.path.insert(0, str(ROOT / "merkle-service"))
from generate_merkle_proofs import (
    build_levels,
    build_proof,
    compute_leaf,
    keccak256,
    normalize_address,
)

# ── PEM helpers ──────────────────────────────────────────────────────────────

_PEM_RE = re.compile(r"-----BEGIN PRIVATE KEY for (erd1[a-z0-9]+)-----")


def address_from_pem(pem_path: Path) -> str:
    text = pem_path.read_text()
    m = _PEM_RE.search(text)
    if not m:
        raise ValueError(f"No address in {pem_path}")
    return m.group(1)


# ── Synthetic address generation ─────────────────────────────────────────────


def generate_synthetic_addresses(count: int) -> list[str]:
    """Generate deterministic fake bech32 addresses for tree padding."""
    from bech32 import bech32_encode, convertbits

    addrs = []
    for i in range(count):
        pubkey = keccak256(f"synthetic-voter-{i}".encode())
        data = convertbits(list(pubkey), 8, 5, True)
        addr = bech32_encode("erd", data)
        addrs.append(addr)
    return addrs


# ── API helpers ──────────────────────────────────────────────────────────────


def poll_tx_until_done(tx_hash: str, timeout: int = 120) -> dict:
    """Poll the Devnet API until the transaction is completed or fails."""
    url = f"{API}/transactions/{tx_hash}"
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            req = urllib.request.Request(url)
            with urllib.request.urlopen(req, timeout=10) as resp:
                data = json.load(resp)
                status = data.get("status", "")
                if status in ("success", "fail", "invalid"):
                    return data
        except Exception:
            pass
        time.sleep(6)
    raise TimeoutError(f"Transaction {tx_hash} not completed within {timeout}s")


# ── mxpy wrappers ────────────────────────────────────────────────────────────


def run_mxpy(args: list[str], timeout: int = 60) -> dict:
    """Run an mxpy command with --send (no --wait-result) and parse output."""
    outfile = "/tmp/mxpy-bench-output.json"
    cmd = ["mxpy"] + args + ["--outfile", outfile]
    print(f"  $ {' '.join(cmd[:6])}...")
    result = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)

    if result.returncode != 0:
        print(f"  STDERR: {result.stderr[:300]}", file=sys.stderr)
        raise RuntimeError(f"mxpy failed (exit {result.returncode})")

    try:
        with open(outfile) as f:
            data = json.load(f)
    except (FileNotFoundError, json.JSONDecodeError):
        data = {}
    return data


def deploy_contract() -> tuple[str, dict]:
    """Deploy a fresh contract. Returns (contract_address, tx_api_data)."""
    print("\n── Deploying contract ──")
    data = run_mxpy([
        "contract", "deploy",
        "--bytecode", str(WASM),
        "--pem", str(ORGANIZER_PEM),
        "--chain", CHAIN,
        "--gas-limit", "60000000",
        "--proxy", PROXY,
        "--send",
    ])

    addr = data.get("contractAddress", "")
    tx_hash = data.get("emittedTransactionHash", "")
    if not addr.startswith("erd1"):
        raise RuntimeError(f"No contract address in output")
    print(f"  Contract: {addr}")
    print(f"  Tx hash:  {tx_hash}")

    # Wait for tx to complete
    print("  Waiting for finality...")
    start = time.time()
    tx_data = poll_tx_until_done(tx_hash)
    elapsed = time.time() - start
    tx_data["_latency_s"] = round(elapsed, 2)
    print(f"  Status: {tx_data.get('status')} (gas: {tx_data.get('gasUsed')}, {elapsed:.1f}s)")

    return addr, tx_data


def call_contract(contract: str, pem: str, function: str, arguments: list[str],
                  gas_limit: int = 50_000_000) -> dict:
    """Call a contract endpoint, wait for result, return API tx data."""
    print(f"\n── Calling {function} ──")
    args = [
        "contract", "call", contract,
        "--function", function,
        "--pem", pem,
        "--chain", CHAIN,
        "--gas-limit", str(gas_limit),
        "--proxy", PROXY,
        "--send",
    ]
    if arguments:
        args += ["--arguments"] + arguments
    data = run_mxpy(args)

    tx_hash = data.get("emittedTransactionHash", "")
    print(f"  Tx hash: {tx_hash}")

    # Wait for tx to complete
    print("  Waiting for finality...")
    start = time.time()
    tx_data = poll_tx_until_done(tx_hash)
    elapsed = time.time() - start
    tx_data["_latency_s"] = round(elapsed, 2)
    status = tx_data.get("status")
    gas = tx_data.get("gasUsed")
    print(f"  Status: {status} (gas: {gas}, {elapsed:.1f}s)")

    if status != "success":
        results = tx_data.get("results", [])
        for r in results:
            if r.get("data"):
                print(f"  Result data: {r['data']}")
        raise RuntimeError(f"{function} failed with status={status}")

    return tx_data


# ── Commitment helpers ───────────────────────────────────────────────────────


def compute_commitment(candidate: str, salt: bytes) -> bytes:
    return keccak256(candidate.encode("utf-8") + salt)


# ── Main benchmark ───────────────────────────────────────────────────────────


def run_benchmark_scenario(voter_count: int) -> dict:
    print(f"\n{'='*60}")
    print(f"  SCENARIO: {voter_count} voters")
    print(f"{'='*60}")

    voter_addr = address_from_pem(VOTER_PEM)

    # Generate voter list: real voter + synthetic padding
    synthetic = generate_synthetic_addresses(voter_count - 1)
    all_addresses = sorted(set([normalize_address(voter_addr)] +
                               [normalize_address(a) for a in synthetic]))

    # Deploy fresh contract
    contract_addr, deploy_tx = deploy_contract()

    # Build Merkle tree (election_id = 1 on fresh contract)
    election_id = 1
    leaves = [compute_leaf(addr, contract_addr, election_id) for addr in all_addresses]
    levels = build_levels(leaves)
    root = levels[-1][0]
    root_hex = root.hex()

    # Find voter's proof
    voter_normalized = normalize_address(voter_addr)
    voter_idx = all_addresses.index(voter_normalized)
    proof = build_proof(levels, voter_idx)
    proof_depth = len(proof)
    print(f"\n  Tree: {len(all_addresses)} leaves, depth={proof_depth}, root={root_hex[:16]}...")

    # Timestamps: start in 10s, commit window 300s, reveal window 300s
    now = int(time.time())
    start_time = now + 10
    commit_end = start_time + 300
    end_time = commit_end + 300

    # ── createElection ──
    create_args = [
        'str:Benchmark Election',
        str(start_time),
        str(commit_end),
        str(end_time),
        f'0x{root_hex}',
        'str:Alice',
        'str:Bob',
    ]
    create_tx = call_contract(contract_addr, str(ORGANIZER_PEM),
                               "createElection", create_args, gas_limit=15_000_000)

    # Wait for commit phase
    wait_time = max(0, start_time - time.time() + 2)
    if wait_time > 0:
        print(f"\n  Waiting {wait_time:.0f}s for commit phase...")
        time.sleep(wait_time)

    # ── commitVote ──
    salt = os.urandom(32)
    candidate = "Alice"
    commitment = compute_commitment(candidate, salt)

    commit_args = [
        str(election_id),
        f'0x{commitment.hex()}',
    ] + [f'0x{p}' for p in proof]

    commit_tx = call_contract(contract_addr, str(VOTER_PEM),
                               "commitVote", commit_args, gas_limit=70_000_000)

    # Wait for reveal phase
    wait_time = max(0, commit_end - time.time() + 2)
    if wait_time > 0:
        print(f"\n  Waiting {wait_time:.0f}s for reveal phase...")
        time.sleep(wait_time)

    # ── revealVote ──
    reveal_args = [
        str(election_id),
        f'str:{candidate}',
        f'0x{salt.hex()}',
    ]
    reveal_tx = call_contract(contract_addr, str(VOTER_PEM),
                               "revealVote", reveal_args, gas_limit=50_000_000)

    result = {
        "voters": voter_count,
        "proof_depth": proof_depth,
        "proof_bytes": proof_depth * 32,
        "contract_address": contract_addr,
        "createElection": {
            "tx_hash": create_tx.get("hash") or create_tx.get("txHash"),
            "gas_used": create_tx.get("gasUsed"),
            "latency_s": create_tx.get("_latency_s"),
        },
        "commitVote": {
            "tx_hash": commit_tx.get("hash") or commit_tx.get("txHash"),
            "gas_used": commit_tx.get("gasUsed"),
            "latency_s": commit_tx.get("_latency_s"),
        },
        "revealVote": {
            "tx_hash": reveal_tx.get("hash") or reveal_tx.get("txHash"),
            "gas_used": reveal_tx.get("gasUsed"),
            "latency_s": reveal_tx.get("_latency_s"),
        },
    }

    print(f"\n  ── Results for {voter_count} voters (depth={proof_depth}) ──")
    for ep in ["createElection", "commitVote", "revealVote"]:
        r = result[ep]
        print(f"    {ep:20s}  gas={r['gas_used']:>12}  latency={r['latency_s']}s")

    return result


def main():
    for f in [WASM, ORGANIZER_PEM, VOTER_PEM]:
        if not f.exists():
            print(f"Missing: {f}", file=sys.stderr)
            sys.exit(1)

    scenarios = [10, 100, 1000, 100_000, 1_000_000]
    results = []

    for count in scenarios:
        try:
            result = run_benchmark_scenario(count)
            results.append(result)
        except Exception as e:
            print(f"\n  ERROR in {count}-voter scenario: {e}", file=sys.stderr)
            import traceback; traceback.print_exc()
            results.append({"voters": count, "error": str(e)})

    # Save results
    OUTPUT_DIR.mkdir(parents=True, exist_ok=True)
    out_path = OUTPUT_DIR / "onchain-benchmark-results.json"
    out_path.write_text(json.dumps(results, indent=2))
    print(f"\n\n{'='*60}")
    print(f"Results saved to {out_path}")
    print(f"{'='*60}")

    # Print summary table
    print(f"\n{'Voters':>7}  {'Depth':>5}  {'create gas':>12}  {'commit gas':>12}  {'reveal gas':>12}  {'commit lat':>10}")
    print("-" * 72)
    for r in results:
        if "error" in r:
            print(f"{r['voters']:>7}  ERROR: {r['error'][:50]}")
            continue
        print(
            f"{r['voters']:>7}  "
            f"{r['proof_depth']:>5}  "
            f"{r['createElection']['gas_used']:>12}  "
            f"{r['commitVote']['gas_used']:>12}  "
            f"{r['revealVote']['gas_used']:>12}  "
            f"{r['commitVote']['latency_s']:>9}s"
        )


if __name__ == "__main__":
    main()
