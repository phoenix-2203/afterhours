#!/usr/bin/env python3
"""Testnet price keeper: sign the fund price with 2 of the 3 NAV signer keys
and publish it to the nav_attestor, so the pool keeps lending.

Runs in GitHub Actions on a schedule (.github/workflows/nav-keeper.yml).
The signer seeds come from the NAV_SIGNER_SEEDS secret (a JSON list of hex
seeds, the same as deployments/testnet.signers.secret). Network fees are
paid by a throwaway account funded by Friendbot on each run, so no funded
key is stored anywhere.

Testnet only. The price is 1.0000000: the mock fund is a stable-value
money-market fund. A real deployment would take the price from the fund's
transfer agent, signed by independent attestors.
"""
import json
import os
import sys
import time
import urllib.request

from nacl.signing import SigningKey
from stellar_sdk import Keypair, Network, SorobanServer, TransactionBuilder, scval
from stellar_sdk.soroban_rpc import GetTransactionStatus

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RPC = "https://soroban-testnet.stellar.org"
PRICE = int(os.environ.get("NAV_PRICE", "10000000"))


def call(server, kp, contract, fn, args, send):
    acc = server.load_account(kp.public_key)
    tx = (TransactionBuilder(acc, Network.TESTNET_NETWORK_PASSPHRASE, base_fee=100)
          .append_invoke_contract_function_op(contract, fn, args)
          .set_timeout(120).build())
    if not send:
        sim = server.simulate_transaction(tx)
        if sim.error:
            raise SystemExit(f"{fn} simulation failed: {sim.error}")
        return scval.to_native(sim.results[0].xdr)
    tx = server.prepare_transaction(tx)
    tx.sign(kp)
    res = server.send_transaction(tx)
    for _ in range(40):
        time.sleep(2)
        g = server.get_transaction(res.hash)
        if g.status == GetTransactionStatus.SUCCESS:
            return res.hash
        if g.status == GetTransactionStatus.FAILED:
            raise SystemExit(f"{fn} failed on chain: {res.hash}")
    raise SystemExit(f"{fn}: no result for {res.hash}")


def main():
    seeds = json.loads(os.environ["NAV_SIGNER_SEEDS"])
    if isinstance(seeds, dict):
        seeds = seeds["seeds"]
    d = json.load(open(os.path.join(ROOT, "deployments", "testnet.json")))
    nav = d["contracts"]["nav_attestor"]
    server = SorobanServer(RPC)

    kp = Keypair.random()
    req = urllib.request.Request(f"https://friendbot.stellar.org?addr={kp.public_key}",
                                 headers={"User-Agent": "afterhours-nav-keeper/1.0"})
    urllib.request.urlopen(req, timeout=60).read()

    last = call(server, kp, nav, "latest", [], send=False)
    seq = (last["sequence"] + 1) if last else 1
    ts = int(time.time()) - 5
    if last and ts <= last["timestamp"]:
        ts = last["timestamp"] + 1
    msg = call(server, kp, nav, "message",
               [scval.to_int128(PRICE), scval.to_uint64(ts), scval.to_uint64(seq)], send=False)
    sigs = []
    for i in (0, 1):
        sig = SigningKey(bytes.fromhex(seeds[i])).sign(bytes(msg)).signature
        sigs.append(scval.to_map({
            scval.to_symbol("signature"): scval.to_bytes(sig),
            scval.to_symbol("signer"): scval.to_uint32(i),
        }))
    h = call(server, kp, nav, "submit",
             [scval.to_int128(PRICE), scval.to_uint64(ts), scval.to_uint64(seq), scval.to_vec(sigs)],
             send=True)
    print(f"published NAV {PRICE / 1e7:.7f} seq {seq} at {ts}: {h}")


if __name__ == "__main__":
    sys.exit(main())
