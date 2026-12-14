#!/usr/bin/env bash
# End-to-end Afterhours story on testnet (10-minute demo windows).
#
#   Path A: bridge -> weekend dividend -> repay  (holder keeps every share)
#   Path B: standby line -> agent draw -> missed deadline -> redemption of
#           only what is owed -> lenders paid in full
#   Safety: a draw to an unapproved address is rejected on-chain.
#
# Needs deployments/$NETWORK.json from scripts/deploy.sh. Records every tx
# hash in deployments/$NETWORK.demo.json (used by CLAIMS.md / verify.sh).
set -euo pipefail
shopt -s inherit_errexit
cd "$(dirname "$0")/.."
NETWORK="${NETWORK:-testnet}"
STELLAR="${STELLAR:-stellar}"
D="deployments/$NETWORK.json"
OUT="deployments/$NETWORK.demo.json"
U=10000000 # one unit with 7 decimals

j() { python3 -c "import json,sys;d=json.load(open('$D'));print($1)"; }
POOL=$(j 'd["contracts"]["afterhours"]')
AGENT=$(j 'd["contracts"]["mock_transfer_agent"]')
USDC=$(j 'd["contracts"]["usdc_sac"]')
FUND=$(j 'd["contracts"]["fund_sac"]')
GRACE=$(j 'd["calendar"]["grace"]')
addr() { j "d['accounts']['$1']['address']"; }
P=$(j 'd["accounts"]["admin"]["alias"].rsplit("-", 1)[0]')
HOLDER=$(addr holder); LP=$(addr lp); PAYEE=$(addr payee); DRAWER=$(addr drawer)

echo '{"steps":[]}' > "$OUT"
say() { printf '\n\033[1m%s\033[0m\n' "$*"; }

# view SOURCE ID ARGS... -> value (simulation only)
view() { local src=$1 id=$2; shift 2
  "$STELLAR" contract invoke --quiet --send no --network "$NETWORK" --source "$P-$src" --id "$id" -- "$@"; }

# tx STEP SOURCE ID ARGS... -> value; records hash
tx() { local step=$1 src=$2 id=$3; shift 3
  local err out hash
  err=$(mktemp)
  if ! out=$("$STELLAR" contract invoke --network "$NETWORK" --source "$P-$src" --id "$id" -- "$@" 2>"$err"); then
    echo "FAILED: $step" >&2; grep -E 'Error|error' "$err" | head -5 >&2; rm -f "$err"; exit 1
  fi
  hash=$(grep -o 'Signing transaction: [0-9a-f]*' "$err" | awk '{print $3}' | tail -1)
  rm -f "$err"
  python3 - "$OUT" "$step" "$hash" "$out" <<'PY'
import json, sys
p, step, h, out = sys.argv[1:]
d = json.load(open(p))
d["steps"].append({"step": step, "tx": h, "result": out,
                   "explorer": f"https://stellar.expert/explorer/testnet/tx/{h}"})
json.dump(d, open(p, "w"), indent=2)
PY
  printf '   %s  tx %s\n' "$out" "${hash:0:12}" >&2
  echo "$out"
}

# expect_fail STEP SOURCE ID ARGS... -> records the error code
expect_fail() { local step=$1 src=$2 id=$3; shift 3
  local err code
  err=$(mktemp)
  if "$STELLAR" contract invoke --network "$NETWORK" --source "$P-$src" --id "$id" -- "$@" >/dev/null 2>"$err"; then
    echo "expected failure but succeeded: $step" >&2; exit 1
  fi
  code=$(grep -o 'Error(Contract, #[0-9]*)' "$err" | head -1)
  rm -f "$err"
  python3 - "$OUT" "$step" "$code" <<'PY'
import json, sys
p, step, code = sys.argv[1:]
d = json.load(open(p))
d["steps"].append({"step": step, "rejected": code})
json.dump(d, open(p, "w"), indent=2)
PY
  printf '   rejected as expected: %s\n' "$code" >&2
}

strip() { tr -d '"'; }
wait_until() { local t=$1 now; now=$(date +%s)
  if [ "$now" -lt "$t" ]; then printf '   waiting %ss...\n' "$((t - now))" >&2; sleep $((t - now)); fi; }

say "0. Fresh signed NAV and test balances"
STELLAR="$STELLAR" NETWORK="$NETWORK" python3 scripts/nav.py >/dev/null
for who in "$HOLDER" "$LP"; do
  tx "mint TUSDC" usdc-issuer "$USDC" mint --to "$who" --amount $((20000 * U)) >/dev/null
done
tx "mint TUSDC float to transfer agent" usdc-issuer "$USDC" mint --to "$AGENT" --amount $((20000 * U)) >/dev/null
tx "holder buys 3,000 TMMF at NAV" holder "$AGENT" subscribe --holder "$HOLDER" --usdc_amount $((3000 * U)) >/dev/null

# Need at least ~5 minutes left in the window for the story.
now=$(date +%s)
W=$(view operator "$AGENT" next_settlement --now $((now + GRACE)))
if [ $((W - now)) -lt 330 ]; then wait_until $((W + 15)); STELLAR="$STELLAR" NETWORK="$NETWORK" python3 scripts/nav.py >/dev/null; now=$(date +%s); W=$(view operator "$AGENT" next_settlement --now $((now + GRACE))); fi
MAT=$((W - GRACE))
say "1. Lender commits 10,000 TUSDC to the window ending $(date -u -d @"$W" +%H:%M:%S) UTC"
tx "lp_deposit" lp "$POOL" lp_deposit --lp "$LP" --window "$W" --amount $((10000 * U)) >/dev/null
echo "   capacity: $(view operator "$POOL" capacity --window "$W" | strip)" >&2

say "2. Path A: bridge - pledge 1,000 TMMF, get 500 TUSDC now"
A=$(tx "bridge" holder "$POOL" bridge --holder "$HOLDER" --shares $((1000 * U)) --amount $((500 * U)) --payee "$PAYEE")

say "3. Path B: standby line - 1,500 TMMF pledged, 600 TUSDC reserved, agent key draws"
FEE=$(view operator "$POOL" line_fee --limit $((600 * U)) | strip)
echo "   commitment fee quoted: $FEE stroops" >&2
L=$(tx "open_line" holder "$POOL" open_line --holder "$HOLDER" --shares $((1500 * U)) --limit $((600 * U)) \
  --drawer "$DRAWER" --payees "[\"$PAYEE\"]" --max_fee "$FEE")
echo "   guaranteed to the line: $(view operator "$POOL" reserved --window "$W" | strip)" >&2
B=$(tx "draw (agent key)" drawer "$POOL" draw --line_id "$L" --amount $((400 * U)) --payee "$PAYEE")

say "4. Safety: the drawer key tries to pay an address the holder never approved"
expect_fail "draw to unapproved payee" drawer "$POOL" draw --line_id "$L" --amount $((10 * U)) --payee "$LP"

say "5. Weekend dividend lands on the pool as new shares"
tx "pay_dividend 0.1%" operator "$AGENT" pay_dividend --holders "[\"$POOL\"]" --rate_ppb 1000000 >/dev/null
tx "sync" operator "$POOL" sync >/dev/null
echo "   advance A now backs: $(view operator "$POOL" pledged_shares --id "$A" | strip) stroops of TMMF" >&2

say "6. Path A repays: every share comes back, dividend included"
OWED=$(view operator "$POOL" owed --id "$A" | strip)
# Sign a little more than quoted; the pool refunds the excess.
tx "repay A" holder "$POOL" repay --payer "$HOLDER" --id "$A" --amount $((OWED + U)) >/dev/null
echo "   holder TMMF back: $(view operator "$FUND" balance --id "$HOLDER" | strip)" >&2

say "7. Path B misses the deadline"
wait_until $((MAT + 15)) # ledger time trails the wall clock
tx "close_line (release unused reservation)" operator "$POOL" close_line --line_id "$L" >/dev/null
tx "mature B: redeem only what is owed" operator "$POOL" mature --id "$B" >/dev/null
python3 - <<PY >&2
import json, subprocess
a = json.loads(subprocess.check_output(["$STELLAR","contract","invoke","--quiet","--send","no","--network","$NETWORK","--source","$P-operator","--id","$POOL","--","advance","--id","$B"]))
print(f"   owed {int(a['owed_at_settlement'])/1e7:.4f} TUSDC -> redeemed {int(a['redeemed_shares'])/1e7:.4f} of ~1,501 TMMF; the rest went back to the holder")
PY

say "8. Cutoff: transfer agent settles, pool collects, lenders are whole"
wait_until $((W + 15))
STELLAR="$STELLAR" NETWORK="$NETWORK" python3 scripts/nav.py >/dev/null
T=$(view operator "$POOL" advance --id "$B" | python3 -c "import json,sys;print(json.load(sys.stdin)['ticket'])")
tx "transfer agent settles redemption" operator "$AGENT" settle --id "$T" >/dev/null
tx "settle B" operator "$POOL" settle --id "$B" >/dev/null
UNITS=$(view operator "$POOL" lp_units --window "$W" --lp "$LP" | strip)
OUTAMT=$(tx "lp_withdraw" lp "$POOL" lp_withdraw --lp "$LP" --window "$W" --units "$UNITS" | strip)
python3 - <<PY >&2
print(f"   lender put in 10,000.0000 TUSDC, took out {int('$OUTAMT')/1e7:,.4f}")
PY

python3 - "$OUT" "$W" <<'PY'
import json, sys
d = json.load(open(sys.argv[1])); d["window"] = int(sys.argv[2])
json.dump(d, open(sys.argv[1], "w"), indent=2)
PY
say "Done. Every transaction: $OUT"
