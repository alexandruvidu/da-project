#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Ensure Cargo/Rust tools are on PATH
export PATH="${HOME}/.cargo/bin:${PATH}"

WALLET="${SCRIPT_DIR}/wallet.pem"
PROXY="https://devnet-gateway.multiversx.com"
CHAIN="D"
GAS_LIMIT=60000000

CONTRACT_DIR="${SCRIPT_DIR}/voting-app"
WASM="${CONTRACT_DIR}/output/main.wasm"

FRONTEND_CONFIG="${SCRIPT_DIR}/voting-frontend/config.ts"
E2E_HELPERS="${SCRIPT_DIR}/voting-frontend/e2e/helpers.ts"

# ── 1. Build ──────────────────────────────────────────────────────────────────
echo "==> Building smart contract..."
cd "${CONTRACT_DIR}"
sc-meta all build
cd "${SCRIPT_DIR}"

# ── 2. Deploy ─────────────────────────────────────────────────────────────────
echo "==> Deploying to devnet..."
mxpy contract deploy \
  --bytecode "${WASM}" \
  --pem "${WALLET}" \
  --chain "${CHAIN}" \
  --gas-limit "${GAS_LIMIT}" \
  --proxy "${PROXY}" \
  --send \
  --outfile /tmp/deploy-output.json 2>&1

# ── 3. Extract new address ────────────────────────────────────────────────────
NEW_ADDRESS=$(python3 - <<'EOF'
import json, sys
try:
    with open("/tmp/deploy-output.json") as f:
        data = json.load(f)
    addr = data.get("contractAddress")
    if not addr or not addr.startswith("erd1"):
        raise ValueError("contractAddress not found in deploy output")
    print(addr)
except Exception as e:
    print(f"ERROR: {e}", file=sys.stderr)
    sys.exit(1)
EOF
)

if [[ -z "${NEW_ADDRESS}" ]]; then
  echo "ERROR: Could not extract contract address from deployment output." >&2
  exit 1
fi

echo ""
echo "==> New contract address: ${NEW_ADDRESS}"

# ── 4. Patch config.ts ────────────────────────────────────────────────────────
echo "==> Updating voting-frontend/config.ts..."
sed -i '' \
  "s|export const contractAddress = 'erd1[a-z0-9]*';|export const contractAddress = '${NEW_ADDRESS}';|" \
  "${FRONTEND_CONFIG}"

# ── 5. Patch e2e/helpers.ts ───────────────────────────────────────────────────
if [[ -f "${E2E_HELPERS}" ]]; then
  echo "==> Updating voting-frontend/e2e/helpers.ts..."
  sed -i '' \
    "s|export const CONTRACT_ADDRESS = 'erd1[a-z0-9]*';|export const CONTRACT_ADDRESS = '${NEW_ADDRESS}';|" \
    "${E2E_HELPERS}"
fi

# ── 6. Copy ABI to frontend ───────────────────────────────────────────────────
ABI_SRC="${CONTRACT_DIR}/output/main.abi.json"
ABI_DST="${SCRIPT_DIR}/voting-frontend/contracts/voting-app.abi.json"
if [[ -f "${ABI_SRC}" ]]; then
  echo "==> Copying ABI to frontend..."
  cp "${ABI_SRC}" "${ABI_DST}"
fi

echo ""
echo "✓ Done. Contract deployed at: ${NEW_ADDRESS}"
echo "  config.ts and e2e/helpers.ts updated."
