#!/usr/bin/env python3
"""
Clears unrevealed commitment entries for a ended election.

Usage:
    python3 clear_expired_commitments.py --election-id 3

Requirements: mxpy (pip install multiversx-sdk-cli)
"""

import argparse
import os
import subprocess
import sys

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
ROOT_DIR = os.path.dirname(SCRIPT_DIR)

PROXY = "https://devnet-gateway.multiversx.com"
CHAIN = "D"
GAS_LIMIT = 60_000_000
WALLET = os.path.join(ROOT_DIR, "wallet.pem")

# Read contract address from frontend config
def get_contract_address():
    config_path = os.path.join(ROOT_DIR, "voting-frontend", "config.ts")
    with open(config_path) as f:
        for line in f:
            if "contractAddress" in line and "erd1" in line:
                start = line.index("erd1")
                end = line.index("'", start)
                return line[start:end]
    raise RuntimeError("Could not find contractAddress in config.ts")


def main():
    parser = argparse.ArgumentParser(description="Clear expired vote commitments on-chain")
    parser.add_argument("--election-id", type=int, required=True, help="Election ID to clean up")
    args = parser.parse_args()

    if not os.path.exists(WALLET):
        print(f"ERROR: wallet.pem not found at {WALLET}", file=sys.stderr)
        sys.exit(1)

    contract_address = get_contract_address()
    print(f"Contract: {contract_address}")
    print(f"Clearing commitments for election {args.election_id}...")

    cmd = [
        "mxpy", "contract", "call", contract_address,
        "--function", "clearExpiredCommitments",
        "--arguments", str(args.election_id),
        "--pem", WALLET,
        "--gas-limit", str(GAS_LIMIT),
        "--proxy", PROXY,
        "--chain", CHAIN,
        "--send",
    ]

    result = subprocess.run(cmd, capture_output=True, text=True)
    if result.returncode != 0:
        print(f"ERROR: {result.stderr}", file=sys.stderr)
        sys.exit(1)

    print(result.stdout)
    print(f"Done. Commitments for election {args.election_id} cleared.")


if __name__ == "__main__":
    main()
