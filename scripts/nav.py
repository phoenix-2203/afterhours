#!/usr/bin/env python3
"""Sign and publish a NAV to the nav_attestor on testnet.

The attestor itself says which bytes to sign (`message`), so this script
never re-implements the message layout. Two of the three signer seeds
(kept in deployments/<network>.signers.secret, never committed) sign it.

Usage: scripts/nav.py [price]   (price in 7 decimals, default 10000000 = 1.0)
"""
import json
import os
import subprocess
import sys
import time

from nacl.signing import SigningKey

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NETWORK = os.environ.get("NETWORK", "testnet")
STELLAR = os.environ.get("STELLAR", "stellar")


def load(name):
    with open(os.path.join(ROOT, "deployments", name)) as f:
        return json.load(f)


def invoke(contract, source, args, send=True):
    cmd = [STELLAR, "contract", "invoke", "--quiet", "--network", NETWORK,
           "--source", source, "--id", contract]
    if not send:
        cmd += ["--send", "no"]
    cmd += ["--"] + args
    out = subprocess.run(cmd, check=True, capture_output=True, text=True)
    return out.stdout.strip()


def main():
    price = int(sys.argv[1]) if len(sys.argv) > 1 else 10_000_000
    d = load(f"{NETWORK}.json")
    seeds = load(f"{NETWORK}.signers.secret")["seeds"]
    nav = d["contracts"]["nav_attestor"]
    source = d["accounts"]["operator"]["alias"]

    latest = invoke(nav, source, ["latest"], send=False)
    last = json.loads(latest) if latest and latest != "null" else None
    seq = (last["sequence"] + 1) if last else 1
    ts = int(time.time()) - 5
    if last and ts <= last["timestamp"]:
        ts = last["timestamp"] + 1

    msg_hex = json.loads(invoke(nav, source, [
        "message", "--price", str(price), "--timestamp", str(ts),
        "--sequence", str(seq)], send=False))
    msg = bytes.fromhex(msg_hex)
    sigs = []
    for i in (0, 1):
        sig = SigningKey(bytes.fromhex(seeds[i])).sign(msg).signature
        sigs.append({"signer": i, "signature": sig.hex()})
    out = invoke(nav, source, [
        "submit", "--price", str(price), "--timestamp", str(ts),
        "--sequence", str(seq), "--sigs", json.dumps(sigs)])
    print(out)


if __name__ == "__main__":
    main()
