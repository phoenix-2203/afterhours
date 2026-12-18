#!/usr/bin/env bash
# Prepare web/ for publishing: copy the public deployment records into
# web/data/ and compute the numbers the page shows (never typed by hand).
set -euo pipefail
cd "$(dirname "$0")/.."
NETWORK="${NETWORK:-testnet}"
mkdir -p web/data
for f in "$NETWORK.json" "$NETWORK.demo.json" "$NETWORK.agent.json" "$NETWORK.pq.json" "$NETWORK.try.json" mainnet-proof.json; do
  [ -f "deployments/$f" ] && cp "deployments/$f" web/data/
done
python3 - "$NETWORK" <<'PY'
import glob, json, os, re, sys, urllib.request
net = sys.argv[1]
RPC = os.environ.get("RPC", "https://soroban-testnet.stellar.org")

def rpc_status(h):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "getTransaction",
                       "params": {"hash": h}}).encode()
    req = urllib.request.Request(RPC, body, {"Content-Type": "application/json",
                                             "User-Agent": "afterhours-build"})
    return json.load(urllib.request.urlopen(req, timeout=30))["result"].get("status")
tests = sum(len(re.findall(r"#\[test\]", open(f).read()))
            for f in glob.glob("contracts/**/*.rs", recursive=True))
ok = total = 0
for name in ("demo", "agent", "pq", "try"):
    p = f"deployments/{net}.{name}.json"
    if not os.path.exists(p):
        continue
    d = json.load(open(p))
    steps = d.get("steps", []) + d.get("setup", [])
    for x in d.get("agent", []):
        r = x["result"]
        steps.append({"tx": r.get("tx")} if r.get("tx") else {"rejected": r.get("error")} if "error" in r else {})
    for s in steps:
        if s.get("rejected"):
            total += 1
            ok += 1  # a designed rejection: nothing was submitted
        elif s.get("tx"):
            total += 1
            ok += rpc_status(s["tx"]) == "SUCCESS"
json.dump({"tests": tests, "onchain_ok": ok, "onchain_total": total}, open("web/data/stats.json", "w"))
print(f"tests={tests} onchain={ok}/{total}")
PY
