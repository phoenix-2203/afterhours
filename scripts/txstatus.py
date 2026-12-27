"""Did a testnet transaction succeed? Shared by verify.sh and build_web.sh.

Asks the RPC node first. RPC nodes forget transactions after about a week, so
anything it no longer has is looked up on Horizon, which keeps the history.
"""
import json
import os
import time
import urllib.error
import urllib.request

RPC = os.environ.get("RPC", "https://soroban-testnet.stellar.org")
HORIZON = os.environ.get("HORIZON_TESTNET", "https://horizon-testnet.stellar.org")
UA = {"User-Agent": "afterhours-verify"}


def _get(req, tries=4):
    for i in range(tries):
        try:
            return json.load(urllib.request.urlopen(req, timeout=30))
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return None
            if i == tries - 1:
                raise
        except (urllib.error.URLError, TimeoutError):
            if i == tries - 1:
                raise
        time.sleep(1 + 2 * i)  # rate limit or a network blip


def status(tx: str) -> tuple[str, str]:
    """(SUCCESS | FAILED | NOT_FOUND, which server answered)"""
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "getTransaction", "params": {"hash": tx}}).encode()
    r = _get(urllib.request.Request(RPC, body, {"Content-Type": "application/json", **UA}))
    s = ((r or {}).get("result") or {}).get("status", "NOT_FOUND")
    if s != "NOT_FOUND":
        return s, "rpc"
    r = _get(urllib.request.Request(f"{HORIZON}/transactions/{tx}", headers=UA))
    if r is None:
        return "NOT_FOUND", "horizon"
    return ("SUCCESS" if r.get("successful") else "FAILED"), "horizon"
