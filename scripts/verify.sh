#!/usr/bin/env bash
# Re-check every claim: run the test suite, then confirm each recorded demo
# transaction succeeded on-chain by asking a public RPC node, or Horizon for
# the ones older than the week or so that RPC nodes keep.
set -euo pipefail
cd "$(dirname "$0")/.."
NETWORK="${NETWORK:-testnet}"
RPC="${RPC:-https://soroban-testnet.stellar.org}"
DEMO="deployments/$NETWORK.demo.json"
AGENT="deployments/$NETWORK.agent.json"
PQ="deployments/$NETWORK.pq.json"
TRY="deployments/$NETWORK.try.json"
KEEPER="deployments/$NETWORK.overdue.json"
export RPC

echo "== Unit tests"
cargo test --workspace --quiet 2>&1 | grep -E "^test result" | awk '{p+=$4; f+=$6} END {printf "   %d passed, %d failed\n", p, f; if (f>0) exit 1}'

echo "== On-chain transactions ($NETWORK, via $RPC, then Horizon)"
python3 - "$DEMO" "$AGENT" "$PQ" "$TRY" "$KEEPER" <<'PY'
import json, os, sys

sys.path.insert(0, "scripts")
from txstatus import status as tx_status

demo, agent, pq, tri, keeper = sys.argv[1:6]
steps = json.load(open(demo))["steps"]
if os.path.exists(agent):
    a = json.load(open(agent))
    steps += [{"step": "agent setup: " + x["step"], "tx": x["tx"]} for x in a["setup"] if x.get("tx")]
    for x in a["agent"]:
        r = x["result"]
        if r.get("tx"):
            steps.append({"step": "agent (MCP): " + x["tool"], "tx": r["tx"]})
        elif "error" in r and x["tool"] == "afterhours_draw":
            steps.append({"step": "agent (MCP): draw to unapproved payee", "rejected": r["error"]})
if os.path.exists(pq):
    steps += [dict(x, step="post-quantum: " + x["step"]) for x in json.load(open(pq))["steps"]]
if os.path.exists(tri):
    steps += [dict(x, step="try it (browser wallet): " + x["step"]) for x in json.load(open(tri))["steps"]]
bad = 0
for s in steps:
    if "rejected" in s:
        print(f"   [rejected as designed] {s['step']}: {s['rejected']}")
        continue
    status, _ = tx_status(s["tx"])
    ok = status == "SUCCESS"
    bad += not ok
    print(f"   [{'ok' if ok else status}] {s['step']}  {s['tx'][:16]}…")
print(f"   {len(steps) - bad} of {len(steps)} checks passed")
if os.path.exists(keeper):
    print("== Overdue loans closed by scripts/overdue_keeper.py")
    late = json.load(open(keeper))["steps"]
    for s in late:
        status, _ = tx_status(s["tx"])
        bad += status != "SUCCESS"
        print(f"   [{'ok' if status == 'SUCCESS' else status}] {s['step']}  {s['tx'][:16]}…")
sys.exit(1 if bad else 0)
PY
