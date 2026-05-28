#!/usr/bin/env python3

import argparse
import csv
import json
import statistics
import time
from pathlib import Path

from Crypto.Hash import keccak


def keccak256(data: bytes) -> bytes:
    h = keccak.new(digest_bits=256)
    h.update(data)
    return h.digest()


def hash_pair_sorted(a: bytes, b: bytes) -> bytes:
    left, right = (a, b) if a <= b else (b, a)
    return keccak256(left + right)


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


def build_proof(levels: list[list[bytes]], leaf_index: int) -> list[bytes]:
    proof = []
    index = leaf_index
    for depth in range(len(levels) - 1):
        level = levels[depth]
        sibling_index = index + 1 if index % 2 == 0 else index - 1
        sibling = level[sibling_index] if sibling_index < len(level) else level[index]
        proof.append(sibling)
        index //= 2
    return proof


def synthetic_leaves(size: int) -> list[bytes]:
    return [keccak256(f"voter-{size}-{i}".encode("utf-8")) for i in range(size)]


def run_once(size: int) -> dict[str, float | int]:
    leaves = synthetic_leaves(size)
    start = time.perf_counter()
    levels = build_levels(leaves)
    proofs = [build_proof(levels, i) for i in range(size)]
    elapsed_ms = (time.perf_counter() - start) * 1000

    proof_depths = [len(proof) for proof in proofs]
    internal_nodes = sum(len(level) for level in levels[1:])
    total_proof_nodes = sum(proof_depths)

    return {
        "voters": size,
        "tree_depth": max(proof_depths) if proof_depths else 0,
        "internal_hashes": internal_nodes,
        "total_proof_nodes": total_proof_nodes,
        "avg_proof_nodes": statistics.mean(proof_depths) if proof_depths else 0,
        "proof_bytes_per_voter": (max(proof_depths) if proof_depths else 0) * 32,
        "build_ms": elapsed_ms,
    }


def aggregate(size: int, runs: int) -> dict[str, float | int]:
    results = [run_once(size) for _ in range(runs)]
    build_times = [float(r["build_ms"]) for r in results]
    first = results[0]
    return {
        "voters": size,
        "tree_depth": first["tree_depth"],
        "internal_hashes": first["internal_hashes"],
        "total_proof_nodes": first["total_proof_nodes"],
        "avg_proof_nodes": first["avg_proof_nodes"],
        "proof_bytes_per_voter": first["proof_bytes_per_voter"],
        "build_ms_avg": statistics.mean(build_times),
        "build_ms_min": min(build_times),
        "build_ms_max": max(build_times),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="Benchmark Merkle proof generation scaling")
    parser.add_argument("--sizes", nargs="+", type=int, default=[10, 100, 1000])
    parser.add_argument("--runs", type=int, default=9)
    parser.add_argument(
        "--output",
        type=Path,
        default=Path(__file__).resolve().parent / "output" / "benchmark-results.csv",
    )
    args = parser.parse_args()

    rows = [aggregate(size, args.runs) for size in args.sizes]
    args.output.parent.mkdir(parents=True, exist_ok=True)

    with args.output.open("w", newline="", encoding="utf-8") as fh:
        writer = csv.DictWriter(fh, fieldnames=list(rows[0].keys()))
        writer.writeheader()
        writer.writerows(rows)

    json_path = args.output.with_suffix(".json")
    json_path.write_text(json.dumps(rows, indent=2), encoding="utf-8")

    print(f"Runs per size: {args.runs}")
    print(f"CSV: {args.output}")
    print(f"JSON: {json_path}")
    for row in rows:
        print(
            f"{row['voters']:>5} voters | depth {row['tree_depth']:>2} | "
            f"proof {row['proof_bytes_per_voter']:>4} bytes | "
            f"build avg {row['build_ms_avg']:.3f} ms"
        )


if __name__ == "__main__":
    main()
