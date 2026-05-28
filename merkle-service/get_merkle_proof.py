#!/usr/bin/env python3

import argparse
import json
import os
import sys


def default_proof_file(script_dir: str) -> str:
    return os.path.join(script_dir, "output", "merkle-proofs.json")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Return Merkle proof for a wallet address."
    )
    parser.add_argument("address", nargs="?", help="Bech32 wallet address")
    parser.add_argument(
        "--address",
        dest="address_flag",
        help="Bech32 wallet address",
    )
    parser.add_argument(
        "--file",
        dest="proof_file",
        help="Path to proofs JSON file",
    )
    parser.add_argument(
        "--json-only",
        action="store_true",
        help="Print only the proof JSON array",
    )
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    address = (args.address_flag or args.address or "").strip().lower()

    if not address:
        print(
            "Usage: ./run_get_proof.sh --address <bech32-address> [--file <proofs.json>] [--json-only]",
            file=sys.stderr,
        )
        return 1

    script_dir = os.path.dirname(os.path.abspath(__file__))
    proof_file = args.proof_file or default_proof_file(script_dir)
    proof_file = os.path.abspath(proof_file)

    if not os.path.isfile(proof_file):
        print(f"Proof file not found: {proof_file}", file=sys.stderr)
        return 1

    try:
        with open(proof_file, "r", encoding="utf-8") as f:
            data = json.load(f)
    except json.JSONDecodeError:
        print(f"Invalid JSON in proof file: {proof_file}", file=sys.stderr)
        return 1

    proofs = data.get("proofs", {})
    proof = proofs.get(address)

    if not proof:
        print(f"No proof found for address: {address}", file=sys.stderr)
        available = ", ".join(sorted(proofs.keys()))
        print(f"Available addresses: {available}", file=sys.stderr)
        return 1

    if args.json_only:
        print(json.dumps(proof))
        return 0

    print(f"Election ID: {data.get('electionId')}")
    print(f"Merkle root: {data.get('root')}")
    print(f"Address: {address}")
    print("Proof:")
    print(json.dumps(proof, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())