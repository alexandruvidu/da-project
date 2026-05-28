#!/usr/bin/env python3
"""Benchmark Merkle proof gas scaling for on-chain verification.

Demonstrates that proof depth grows as ceil(log2(n)), so on-chain
verification gas scales logarithmically with the number of voters.

Gas model (MultiversX):
  - Base transaction cost:        50,000 gas
  - Storage write (commitment):   50,000 gas
  - Per proof step (keccak256 +
    comparison + buffer append):   5,000 gas
  Total commitVote gas = 100,000 + depth * 5,000
"""

import csv
import json
import math
import statistics
import time
from pathlib import Path

from Crypto.Hash import keccak

# --------------- Gas constants ---------------
BASE_TX_GAS = 50_000
STORAGE_WRITE_GAS = 50_000
GAS_PER_PROOF_STEP = 5_000

SIZES = [10, 100, 1_000, 5_000, 10_000]
RUNS = 9
OUTPUT_DIR = Path(__file__).resolve().parent / "output"


# --------------- Crypto helpers ---------------
def keccak256(data: bytes) -> bytes:
    h = keccak.new(digest_bits=256)
    h.update(data)
    return h.digest()


def hash_pair_sorted(a: bytes, b: bytes) -> bytes:
    left, right = (a, b) if a <= b else (b, a)
    return keccak256(left + right)


# --------------- Merkle tree ---------------
def build_levels(leaves: list[bytes]) -> list[list[bytes]]:
    levels = [leaves]
    while len(levels[-1]) > 1:
        prev = levels[-1]
        nxt = []
        for i in range(0, len(prev), 2):
            left = prev[i]
            right = prev[i + 1] if i + 1 < len(prev) else prev[i]
            nxt.append(hash_pair_sorted(left, right))
        levels.append(nxt)
    return levels


def synthetic_leaves(size: int) -> list[bytes]:
    return [keccak256(f"voter-{size}-{i}".encode("utf-8")) for i in range(size)]


# --------------- Measurement ---------------
def measure_once(size: int) -> dict:
    leaves = synthetic_leaves(size)
    start = time.perf_counter()
    levels = build_levels(leaves)
    elapsed_ms = (time.perf_counter() - start) * 1000

    tree_depth = len(levels) - 1
    theoretical_depth = math.ceil(math.log2(size)) if size > 1 else 0
    proof_bytes = tree_depth * 32
    estimated_verify_gas = BASE_TX_GAS + STORAGE_WRITE_GAS + tree_depth * GAS_PER_PROOF_STEP

    return {
        "voters": size,
        "tree_depth": tree_depth,
        "theoretical_depth": theoretical_depth,
        "proof_bytes": proof_bytes,
        "estimated_verify_gas": estimated_verify_gas,
        "build_ms": elapsed_ms,
    }


def aggregate(size: int, runs: int) -> dict:
    results = [measure_once(size) for _ in range(runs)]
    build_times = [r["build_ms"] for r in results]
    first = results[0]
    return {
        "voters": first["voters"],
        "tree_depth": first["tree_depth"],
        "proof_bytes": first["proof_bytes"],
        "estimated_verify_gas": first["estimated_verify_gas"],
        "build_ms": round(statistics.mean(build_times), 3),
    }


def main() -> None:
    OUTPUT_DIR.mkdir(parents=True, exist_ok=True)

    rows = [aggregate(size, RUNS) for size in SIZES]

    csv_path = OUTPUT_DIR / "gas-scaling-results.csv"
    with csv_path.open("w", newline="", encoding="utf-8") as fh:
        writer = csv.DictWriter(fh, fieldnames=list(rows[0].keys()))
        writer.writeheader()
        writer.writerows(rows)

    json_path = OUTPUT_DIR / "gas-scaling-results.json"
    json_path.write_text(json.dumps(rows, indent=2), encoding="utf-8")

    print(f"Runs per size: {RUNS}")
    print(f"CSV:  {csv_path}")
    print(f"JSON: {json_path}")
    print()
    print(f"{'Voters':>7}  {'Depth':>5}  {'Proof B':>7}  {'Gas':>10}  {'Build ms':>10}")
    print("-" * 48)
    for row in rows:
        print(
            f"{row['voters']:>7}  "
            f"{row['tree_depth']:>5}  "
            f"{row['proof_bytes']:>7}  "
            f"{row['estimated_verify_gas']:>10,}  "
            f"{row['build_ms']:>10.3f}"
        )

    print()
    print("Key insight: tree depth grows as ceil(log2(n)),")
    print("so on-chain verification gas scales O(log n) with voter count.")


if __name__ == "__main__":
    main()
