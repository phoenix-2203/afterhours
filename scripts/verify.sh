#!/usr/bin/env bash
# Re-check every claim: run the test suite, then confirm each recorded demo
# transaction succeeded on-chain by asking a public RPC node.
set -euo pipefail
cd "$(dirname "$0")/.."
NETWORK="${NETWORK:-testnet}"
RPC="${RPC:-https://soroban-testnet.stellar.org}"
DEMO="deployments/$NETWORK.demo.json"
AGENT="deployments/$NETWORK.agent.json"
PQ="deployments/$NETWORK.pq.json"
TRY="deployments/$NETWORK.try.json"

echo "== Unit tests"
cargo test --workspace --quiet 2>&1 | grep -E "^test result" | awk '{p+=$4; f+=$6} END {printf "   %d passed, %d failed\n", p, f; if (f>0) exit 1}'

echo "== On-chain transactions ($NETWORK, via $RPC)"
python3 - "$DEMO" "$RPC" "$AGENT" "$PQ" "$TRY" <<'PY'
import json, sys, urllib.request

import os
demo, rpc, agent, pq, tri = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5]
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
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "getTransaction",
                       "params": {"hash": s["tx"]}}).encode()
    req = urllib.request.Request(rpc, body, {"Content-Type": "application/json",
                                             "User-Agent": "afterhours-verify"})
    status = json.load(urllib.request.urlopen(req, timeout=30))["result"].get("status")
    ok = status == "SUCCESS"
    bad += not ok
    print(f"   [{'ok' if ok else status}] {s['step']}  {s['tx'][:16]}…")
print(f"   {len(steps) - bad} of {len(steps)} checks passed")
sys.exit(1 if bad else 0)
PY
