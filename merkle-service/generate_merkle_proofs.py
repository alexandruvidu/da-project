#!/usr/bin/env python3

import argparse
import json
import re
import sys
from pathlib import Path
from collections import OrderedDict

from bech32 import bech32_decode, convertbits
from Crypto.Hash import keccak

_PEM_HEADER = re.compile(r"-----BEGIN PRIVATE KEY for (erd1[a-z0-9]+)-----")


def find_wallets_dir() -> Path:
    """Walk up from this script's location to find a wallets/ directory."""
    current = Path(__file__).resolve().parent
    for _ in range(8):
        candidate = current / "wallets"
        if candidate.is_dir() and any(candidate.glob("*.pem")):
            return candidate
        current = current.parent
    raise SystemExit("Could not find a wallets/ directory with .pem files.")


_CONTRACT_RE = re.compile(r"contractAddress\s*=\s*['\"](erd1[a-z0-9]+)['\"]")


def find_contract_address() -> str:
    """Walk up from this script's location to find voting-frontend/config.ts and read contractAddress."""
    current = Path(__file__).resolve().parent
    for _ in range(8):
        candidate = current / "voting-frontend" / "config.ts"
        if candidate.is_file():
            text = candidate.read_text(encoding="utf-8")
            m = _CONTRACT_RE.search(text)
            if m:
                return m.group(1)
        current = current.parent
    raise SystemExit("Could not find voting-frontend/config.ts with contractAddress.")


def load_addresses_from_pems(wallets_dir: Path) -> list[str]:
    addresses = []
    for pem in sorted(wallets_dir.glob("*.pem")):
        text = pem.read_text(encoding="utf-8")
        m = _PEM_HEADER.search(text)
        if m:
            addresses.append(m.group(1))
        else:
            print(f"Warning: no address found in {pem.name}", file=sys.stderr)
    return addresses


def normalize_address(address: str) -> str:
    return address.strip().lower()


def election_id_to_bytes(election_id: int) -> bytes:
    return int(election_id).to_bytes(8, byteorder="big", signed=False)


def decode_bech32_pubkey(bech32_address: str) -> bytes:
    hrp, data = bech32_decode(bech32_address)
    if hrp is None or data is None:
        raise ValueError(f"Invalid bech32 address: {bech32_address}")
    pubkey = convertbits(data, 5, 8, False)
    if pubkey is None:
        raise ValueError(f"Failed to decode bech32 payload: {bech32_address}")
    pubkey_bytes = bytes(pubkey)
    if len(pubkey_bytes) != 32:
        raise ValueError(f"Expected 32-byte public key, got {len(pubkey_bytes)} for {bech32_address}")
    return pubkey_bytes


def keccak256(data: bytes) -> bytes:
    h = keccak.new(digest_bits=256)
    h.update(data)
    return h.digest()


def compute_leaf(address_bech32: str, contract_bech32: str, election_id: int) -> bytes:
    voter_pubkey = decode_bech32_pubkey(address_bech32)
    contract_pubkey = decode_bech32_pubkey(contract_bech32)
    payload = voter_pubkey + contract_pubkey + election_id_to_bytes(election_id)
    return keccak256(payload)


def hash_pair_sorted(a: bytes, b: bytes) -> bytes:
    left, right = (a, b) if a <= b else (b, a)
    return keccak256(left + right)


def build_levels(initial_leaves: list[bytes]) -> list[list[bytes]]:
    levels: list[list[bytes]] = [initial_leaves]
    while len(levels[-1]) > 1:
        prev = levels[-1]
        nxt: list[bytes] = []
        for i in range(0, len(prev), 2):
            left = prev[i]
            right = prev[i + 1] if i + 1 < len(prev) else prev[i]
            nxt.append(hash_pair_sorted(left, right))
        levels.append(nxt)
    return levels


def build_proof(levels: list[list[bytes]], leaf_index: int) -> list[str]:
    proof: list[str] = []
    index = leaf_index
    for depth in range(len(levels) - 1):
        level = levels[depth]
        sibling_index = index + 1 if index % 2 == 0 else index - 1
        sibling = level[sibling_index] if sibling_index < len(level) else level[index]
        proof.append(sibling.hex())
        index //= 2
    return proof


def parse_args() -> argparse.Namespace:
    default_output = Path(__file__).resolve().parent / "output" / "merkle-proofs.json"
    parser = argparse.ArgumentParser(
        description="Generate Merkle root and proofs from all wallets in wallets/"
    )
    parser.add_argument("--election-id", required=True, type=int, help="Election ID")
    parser.add_argument(
        "--contract",
        default=None,
        help="Contract bech32 address (auto-discovered from voting-frontend/config.ts if omitted)",
    )
    parser.add_argument(
        "--output",
        default=str(default_output),
        help=f"Output JSON path (default: {default_output})",
    )
    return parser.parse_args()


def main() -> None:
    args = parse_args()

    wallets_dir = find_wallets_dir()
    raw_addresses = load_addresses_from_pems(wallets_dir)
    contract_address = args.contract or find_contract_address()

    unique_addresses = sorted(set(normalize_address(a) for a in raw_addresses))
    if not unique_addresses:
        raise SystemExit("No valid addresses found in wallets/ directory.")

    print(f"Wallets dir:      {wallets_dir}")
    print(f"Contract address: {contract_address}")
    print(f"Election ID:      {args.election_id}")
    print(f"Addresses loaded: {len(unique_addresses)}")
    for addr in unique_addresses:
        print(f"  {addr}")

    leaves = [compute_leaf(addr, contract_address, args.election_id) for addr in unique_addresses]
    levels = build_levels(leaves)
    root = levels[-1][0].hex()

    proofs = OrderedDict()
    for idx, addr in enumerate(unique_addresses):
        proofs[addr] = build_proof(levels, idx)

    output = {
        "electionId": args.election_id,
        "contractAddress": contract_address,
        "addressCount": len(unique_addresses),
        "root": root,
        "addresses": unique_addresses,
        "proofs": proofs,
    }

    output_path = Path(args.output)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(json.dumps(output, indent=2), encoding="utf-8")

    print(f"\nRoot:   {root}")
    print(f"Output: {output_path}")


if __name__ == "__main__":
    main()
