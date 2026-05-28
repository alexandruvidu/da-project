#!/usr/bin/env python3
"""Flask API server for Merkle proof generation.

Lazily builds and caches a Merkle tree per election ID so the server
does not need to be restarted when new elections are created.

Usage:
    python api_server.py [--contract erd1...] [--host 127.0.0.1] [--port 5001]
"""

import argparse
import sys
from pathlib import Path

from flask import Flask, jsonify, request

from generate_merkle_proofs import (
    build_levels,
    build_proof,
    compute_leaf,
    find_contract_address,
    find_wallets_dir,
    load_addresses_from_pems,
    normalize_address,
)

app = Flask(__name__)

# Populated once on startup — shared across all elections
_server_state: dict = {
    "contract_address": "",
    "addresses": [],
}

# election_id -> { levels, root, addr_to_index }
_tree_cache: dict[int, dict] = {}


def _load_addresses() -> None:
    """Load wallet addresses once on startup."""
    wallets_dir = find_wallets_dir()
    raw = load_addresses_from_pems(wallets_dir)
    unique = sorted(set(normalize_address(a) for a in raw))
    if not unique:
        print("No valid addresses found in wallets/ directory.", file=sys.stderr)
        sys.exit(1)
    _server_state["addresses"] = unique
    print(f"Loaded {len(unique)} wallet addresses")


def _get_tree(election_id: int) -> dict:
    """Return the cached tree for *election_id*, building it on first access."""
    if election_id in _tree_cache:
        return _tree_cache[election_id]

    addresses = _server_state["addresses"]
    contract = _server_state["contract_address"]

    leaves = [compute_leaf(addr, contract, election_id) for addr in addresses]
    levels = build_levels(leaves)
    root = levels[-1][0].hex()
    addr_to_index = {addr: idx for idx, addr in enumerate(addresses)}

    tree = {
        "levels": levels,
        "root": root,
        "addr_to_index": addr_to_index,
    }
    _tree_cache[election_id] = tree
    print(f"Built tree for election {election_id} – root={root}")
    return tree


# ---------------------------------------------------------------------------
# Routes
# ---------------------------------------------------------------------------


@app.route("/health")
def health():
    return jsonify({"status": "ok"})


@app.route("/root")
def root():
    eid = request.args.get("electionId", type=int)
    if eid is None or eid <= 0:
        return jsonify({"error": "positive integer electionId is required"}), 400

    tree = _get_tree(eid)
    return jsonify(
        {
            "root": tree["root"],
            "electionId": eid,
            "addressCount": len(_server_state["addresses"]),
        }
    )


@app.route("/proof")
def proof():
    address = request.args.get("address", "").strip().lower()
    eid = request.args.get("electionId", type=int)

    if not address:
        return jsonify({"error": "address query parameter is required"}), 400
    if eid is None or eid <= 0:
        return jsonify({"error": "positive integer electionId is required"}), 400

    tree = _get_tree(eid)
    idx = tree["addr_to_index"].get(address)
    if idx is None:
        return jsonify({"error": "No proof found for this address"}), 404

    proof_list = build_proof(tree["levels"], idx)
    return jsonify({"proof": proof_list})


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Merkle proof HTTP API server")
    parser.add_argument(
        "--contract",
        default=None,
        help="Contract bech32 address (auto-discovered from voting-frontend/config.ts if omitted)",
    )
    parser.add_argument("--host", default="127.0.0.1", help="Bind host (default: 127.0.0.1)")
    parser.add_argument("--port", default=5001, type=int, help="Bind port (default: 5001)")
    return parser.parse_args()


def main() -> None:
    args = parse_args()
    contract = args.contract or find_contract_address()

    _server_state["contract_address"] = contract
    _load_addresses()

    print(f"Contract address: {contract}")
    print(f"Serving on http://{args.host}:{args.port}")

    app.run(host=args.host, port=args.port)


if __name__ == "__main__":
    main()
