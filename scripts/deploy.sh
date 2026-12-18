#!/usr/bin/env bash
# Deploy Afterhours to testnet with a mock gated fund token.
#
# Everything here is TESTNET and MOCK:
#   TMMF  - a stand-in for a permissioned money-market fund share
#           (auth required, revocable, clawback enabled, like BENJI)
#   TUSDC - a stand-in for USDC, issued by our own test account
#
# Writes public addresses to deployments/$NETWORK.json and NAV signer seeds
# to deployments/$NETWORK.signers.secret (git-ignored).
set -euo pipefail

cd "$(dirname "$0")/.."
NETWORK="${NETWORK:-testnet}"
STELLAR="${STELLAR:-stellar}"
PREFIX="${PREFIX:-ah}"
OUT="deployments/$NETWORK.json"
SECRETS="deployments/$NETWORK.signers.secret"
mkdir -p deployments

# Demo calendar: a cutoff every 10 minutes. Production would be daily.
PERIOD="${PERIOD:-600}"
GRACE="${GRACE:-120}"
PAYEE_DELAY="${PAYEE_DELAY:-180}"

s() { "$STELLAR" "$@"; }
log() { printf '\n==> %s\n' "$*" >&2; }

key() { # key NAME -> address (creates and funds if missing)
  local name="$PREFIX-$1"
  if ! s keys address "$name" >/dev/null 2>&1; then
    s keys generate "$name" --network "$NETWORK" --fund >/dev/null
  fi
  s keys address "$name"
}

log "Accounts"
ISSUER=$(key issuer)
USDC_ISSUER=$(key usdc-issuer)
OPERATOR=$(key operator)
ADMIN=$(key admin)
LP=$(key lp)
HOLDER=$(key holder)
DRAWER=$(key drawer)
PAYEE=$(key payee)

log "Gated fund token TMMF (auth required, revocable, clawback)"
s tx new set-options --source "$PREFIX-issuer" --network "$NETWORK" \
  --set-required --set-revocable --set-clawback-enabled >/dev/null
FUND_ASSET="TMMF:$ISSUER"
USDC_ASSET="TUSDC:$USDC_ISSUER"

sac() { # sac ASSET SOURCE -> contract id (deploys if missing)
  local id
  id=$(s contract id asset --asset "$1" --network "$NETWORK")
  s contract asset deploy --asset "$1" --source "$2" --network "$NETWORK" >/dev/null 2>&1 || true
  echo "$id"
}
FUND=$(sac "$FUND_ASSET" "$PREFIX-issuer")
USDC=$(sac "$USDC_ASSET" "$PREFIX-usdc-issuer")

log "Trustlines"
for who in lp holder payee; do
  for asset in "$FUND_ASSET" "$USDC_ASSET"; do
    s tx new change-trust --source "$PREFIX-$who" --network "$NETWORK" \
      --line "$asset" >/dev/null 2>&1 || true
  done
done

# RELEASE=v0.1.2 deploys the attested files from that GitHub release
# (hash-checked against its SHA256SUMS); otherwise a local build.
REPO="${REPO:-phoenix-2203/afterhours}"
if [ -n "${RELEASE:-}" ]; then
  log "Fetch attested release $RELEASE"
  WASM="deployments/wasm-$RELEASE"
  mkdir -p "$WASM"
  for f in SHA256SUMS afterhours nav_attestor mock_transfer_agent; do
    name="$f"; [ "$f" != SHA256SUMS ] && name="${f}_${RELEASE}.wasm"
    curl -sSfL -o "$WASM/$name" "https://github.com/$REPO/releases/download/$RELEASE/$name"
  done
  (cd "$WASM" && sha256sum -c SHA256SUMS >&2)
  SUFFIX="_${RELEASE}"
else
  log "Build"
  s contract build >/dev/null
  WASM=target/wasm32v1-none/release
  SUFFIX=""
fi

log "NAV signers (2 of 3)"
if [ ! -f "$SECRETS" ]; then
  python3 - "$SECRETS" <<'PY'
import json, os, sys
seeds = [os.urandom(32).hex() for _ in range(3)]
with open(sys.argv[1], "w") as f:
    json.dump({"seeds": seeds}, f)
os.chmod(sys.argv[1], 0o600)
PY
fi
SIGNERS=$(python3 - "$SECRETS" <<'PY'
import json, sys
from nacl.signing import SigningKey
seeds = json.load(open(sys.argv[1]))["seeds"]
print(json.dumps([SigningKey(bytes.fromhex(x)).verify_key.encode().hex() for x in seeds]))
PY
)

log "Deploy nav_attestor"
NAV=$(s contract deploy --quiet --wasm "$WASM/nav_attestor$SUFFIX.wasm" --source "$PREFIX-admin" \
  --network "$NETWORK" -- --asset "$FUND" --signers "$SIGNERS" --threshold 2)

log "Deploy mock_transfer_agent"
AGENT=$(s contract deploy --quiet --wasm "$WASM/mock_transfer_agent$SUFFIX.wasm" --source "$PREFIX-admin" \
  --network "$NETWORK" -- --operator "$OPERATOR" --fund "$FUND" --usdc "$USDC" --nav "$NAV" \
  --nav_max_age 266400 \
  --calendar "{\"period\":$PERIOD,\"offset\":0,\"skip_weekends\":false}")

log "Hand TMMF admin to the transfer agent"
s contract invoke --quiet --id "$FUND" --source "$PREFIX-issuer" --network "$NETWORK" \
  -- set_admin --new_admin "$AGENT" >/dev/null

log "Deploy afterhours"
CFG=$(cat <<JSON
{"admin":"$ADMIN","fund":"$FUND","usdc":"$USDC","nav":"$NAV","agent":"$AGENT",
 "haircut_bps":"50","rate_bps":"400","min_fee_secs":3600,"grace_secs":$GRACE,
 "nav_floor":"9950000","nav_ceiling":"10500000","nav_age_weekday":93600,"nav_age_weekend":266400,
 "borrower_cap_bps":"2500","min_deposit":"10000000","lp_mode":"Open",
 "commitment_bps":"25","reserve_bps":"2000","payee_delay_secs":$PAYEE_DELAY}
JSON
)
POOL=$(s contract deploy --quiet --wasm "$WASM/afterhours$SUFFIX.wasm" --source "$PREFIX-admin" \
  --network "$NETWORK" -- --cfg "$CFG")

log "Approve wallets for TMMF (the issuer's KYC step)"
for addr in "$POOL" "$HOLDER" "$LP"; do
  s contract invoke --quiet --id "$AGENT" --source "$PREFIX-operator" --network "$NETWORK" \
    -- set_authorized --addr "$addr" --authorize true >/dev/null
done

log "Faucet float: 5,000,000 TUSDC in the transfer agent (testnet faucet)"
s contract invoke --quiet --id "$USDC" --source "$PREFIX-usdc-issuer" --network "$NETWORK" \
  -- mint --to "$AGENT" --amount 50000000000000 >/dev/null

python3 - "$OUT" <<PY
import json, sys
d = {
  "network": "$NETWORK",
  "release": "${RELEASE:-local build}",
  "calendar": {"period": $PERIOD, "grace": $GRACE, "payee_delay": $PAYEE_DELAY},
  "assets": {"fund": "$FUND_ASSET", "usdc": "$USDC_ASSET"},
  "contracts": {"fund_sac": "$FUND", "usdc_sac": "$USDC", "nav_attestor": "$NAV",
                "mock_transfer_agent": "$AGENT", "afterhours": "$POOL"},
  "accounts": {k: {"alias": "$PREFIX-" + k, "address": v} for k, v in {
    "issuer": "$ISSUER", "usdc-issuer": "$USDC_ISSUER", "operator": "$OPERATOR",
    "admin": "$ADMIN", "lp": "$LP", "holder": "$HOLDER", "drawer": "$DRAWER",
    "payee": "$PAYEE"}.items()},
}
json.dump(d, open(sys.argv[1], "w"), indent=2)
PY

log "Publish first NAV (1.0000000)"
STELLAR="$STELLAR" NETWORK="$NETWORK" python3 scripts/nav.py 10000000 >/dev/null

log "Done: $OUT"
cat "$OUT"
