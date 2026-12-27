#!/usr/bin/env python3
"""Testnet keeper: close every overdue loan, so none stays open on the live pool.

For each loan past its deadline:
  1. mature()          anyone may call: files a redemption for just what is owed
                       and returns the other shares to the borrower
  2. transfer agent    settles that redemption after the next cutoff. This is the
     settle()          mock fund's back office, so it needs the operator key.
  3. pool settle()     anyone may call: credits the lenders, closes the loan
It also calls close_line() on expired standby lines that still reserve money.

    OPERATOR_SECRET=S... python3 scripts/overdue_keeper.py [--dry-run] [--watch MINUTES] [--record FILE]

Steps 1 and 3 are signed by a throwaway account funded by Friendbot. Without
OPERATOR_SECRET they still run, and the job fails with a message if a redemption
is waiting for step 2. Testnet only: the script refuses any other network.
Runs in GitHub Actions (.github/workflows/overdue-keeper.yml) or from cron.
"""
import argparse
import json
import os
import re
import sys
import time
import urllib.request

from stellar_sdk import Keypair, Network, SorobanServer, TransactionBuilder, scval
from stellar_sdk.soroban_rpc import GetTransactionStatus, SendTransactionStatus

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RPC = os.environ.get("RPC", "https://soroban-testnet.stellar.org")
MAX_WAIT = 13 * 60  # demo cutoffs are 10 minutes apart


class Refused(Exception):
    """The contract said no. `code` is its error number, if it gave one."""

    def __init__(self, fn, text):
        m = re.search(r"Error\(Contract, #(\d+)\)", text)
        self.code = int(m.group(1)) if m else None
        super().__init__(f"{fn}: {'contract error #' + m.group(1) if m else text[:300]}")


class Chain:
    def __init__(self, dep):
        self.server = SorobanServer(RPC)
        if self.server.get_network().passphrase != Network.TESTNET_NETWORK_PASSPHRASE:
            raise SystemExit("refusing to run: this is not testnet")
        self.reader = dep["accounts"]["operator"]["address"]
        self._payer = None

    @property
    def payer(self):
        """A throwaway account for the calls anyone may make."""
        if self._payer is None:
            kp = Keypair.random()
            req = urllib.request.Request(f"https://friendbot.stellar.org?addr={kp.public_key}",
                                         headers={"User-Agent": "afterhours-overdue-keeper/1.0"})
            urllib.request.urlopen(req, timeout=60).read()
            self._payer = kp
        return self._payer

    def _tx(self, source, contract, fn, args):
        return (TransactionBuilder(self.server.load_account(source), Network.TESTNET_NETWORK_PASSPHRASE, base_fee=1000)
                .append_invoke_contract_function_op(contract, fn, args).set_timeout(120).build())

    def read(self, contract, fn, *args):
        sim = self.server.simulate_transaction(self._tx(self.reader, contract, fn, list(args)))
        if sim.error:
            raise Refused(fn, sim.error)
        return scval.to_native(sim.results[0].xdr)

    def send(self, kp, contract, fn, *args):
        tx = self._tx(kp.public_key, contract, fn, list(args))
        sim = self.server.simulate_transaction(tx)
        if sim.error:
            raise Refused(fn, sim.error)
        tx = self.server.prepare_transaction(tx, sim)
        tx.sign(kp)
        res = self.server.send_transaction(tx)
        if res.status not in (SendTransactionStatus.PENDING, SendTransactionStatus.DUPLICATE):
            raise RuntimeError(f"{fn}: the network did not take it ({res.status})")
        for _ in range(45):
            time.sleep(2)
            g = self.server.get_transaction(res.hash)
            if g.status == GetTransactionStatus.SUCCESS:
                return res.hash
            if g.status == GetTransactionStatus.FAILED:
                raise RuntimeError(f"{fn} failed on chain: {res.hash}")
        raise RuntimeError(f"{fn}: no result yet for {res.hash}")


def status_of(advance):
    s = advance["status"]
    return s[0] if isinstance(s, (list, tuple)) else s


def every(chain, pool, view):
    """All records of a view that counts up from 1 and errors past the last one."""
    n = 1
    while True:
        try:
            yield n, chain.read(pool, view, scval.to_uint64(n))
        except Refused as e:
            if e.code is None:
                raise  # not "no such record": the read itself failed
            return
        n += 1


def overdue(advance, now):
    return status_of(advance) == "Active" and now >= advance["maturity"]


def expired_line(line, now):
    """Open past its deadline, and still holding a reservation or shares."""
    return line["open"] and now >= line["maturity"] and (line["limit"] > line["drawn"] or line["units"] > 0)


def one_pass(dep, opt):
    """Close whatever is overdue now. Returns the list of things not done."""
    pool, agent = dep["contracts"]["afterhours"], dep["contracts"]["mock_transfer_agent"]
    chain = Chain(dep)
    # Ledger time trails the clock by a few seconds, so give every deadline a margin.
    now = lambda: int(time.time()) - 15  # noqa: E731
    steps = []

    def did(step, tx):
        steps.append({"step": step, "tx": tx, "explorer": f"https://stellar.expert/explorer/testnet/tx/{tx}"})
        print(f"  {step}: {tx}", flush=True)

    # One cheap read first: most runs find nothing and stop here.
    windows = chain.read(pool, "solvency")["windows"]
    if not any(w["open"] or w["pending_redemptions"] or w["reserved"] for w in windows):
        print("nothing overdue: no open loans, redemptions or reservations", flush=True)
        return []

    advances = dict(every(chain, pool, "advance"))
    lines = dict(every(chain, pool, "line"))
    late = [i for i, a in advances.items() if overdue(a, now())]
    waiting = [i for i, a in advances.items() if status_of(a) == "Redeeming"]
    dead = [i for i, x in lines.items() if expired_line(x, now())]
    print(f"overdue loans {late or 'none'} · redemptions waiting {waiting or 'none'} · expired lines {dead or 'none'}", flush=True)
    if opt.dry_run:
        return []

    failed = []
    for i in dead:
        try:
            did(f"close_line #{i} (expired)", chain.send(chain.payer, pool, "close_line", scval.to_uint64(i)))
        except (Refused, RuntimeError) as e:
            failed.append(f"line #{i}: {e}")
    for i in late:
        try:
            did(f"mature loan #{i}", chain.send(chain.payer, pool, "mature", scval.to_uint64(i)))
            waiting.append(i)
        except (Refused, RuntimeError) as e:
            failed.append(f"loan #{i}: {e}")

    secret = os.environ.get("OPERATOR_SECRET", "").strip()
    operator = Keypair.from_secret(secret) if secret else None
    if operator and operator.public_key != dep["accounts"]["operator"]["address"]:
        raise SystemExit("OPERATOR_SECRET is not the key of the deployed transfer agent's operator")
    for i in waiting:
        try:
            a = chain.read(pool, "advance", scval.to_uint64(i))
            if status_of(a) != "Redeeming":
                continue  # closed without a redemption, or by someone else
            ticket = chain.read(agent, "ticket", scval.to_uint64(a["ticket"]))
            state = ticket["status"][0] if isinstance(ticket["status"], (list, tuple)) else ticket["status"]
            if state != "Settled":
                if operator is None:
                    raise RuntimeError("its redemption waits for the transfer agent: set OPERATOR_SECRET")
                wait = ticket["settle_after"] - now() + 5
                if wait > MAX_WAIT:
                    raise RuntimeError(f"its cutoff is {wait} s away: a later run will settle it")
                if wait > 0:
                    print(f"  loan #{i}: waiting {wait} s for the fund's cutoff", flush=True)
                    time.sleep(wait)
                did(f"transfer agent settles the redemption of loan #{i}",
                    chain.send(operator, agent, "settle", scval.to_uint64(a["ticket"])))
            did(f"settle loan #{i}: lenders paid, loan closed", chain.send(chain.payer, pool, "settle", scval.to_uint64(i)))
        except (Refused, RuntimeError) as e:
            failed.append(f"loan #{i}: {e}")

    if opt.record and steps:
        old = json.load(open(opt.record))["steps"] if os.path.exists(opt.record) else []
        with open(opt.record, "w") as f:
            json.dump({"steps": old + steps}, f, indent=2)
    return failed


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--dry-run", action="store_true", help="say what is overdue, send nothing")
    ap.add_argument("--watch", metavar="MINUTES", type=int, default=0, help="keep checking for this long (every 2 minutes)")
    ap.add_argument("--record", metavar="FILE", help="add each transaction to this JSON file")
    opt = ap.parse_args()

    dep = json.load(open(os.path.join(ROOT, "deployments", "testnet.json")))
    stop = time.time() + opt.watch * 60
    while True:
        try:
            failed = one_pass(dep, opt)
        except Exception as e:  # a network blip must not end a long watch
            failed = [f"could not check the pool: {type(e).__name__}: {str(e)[:200]}"]
        for f in failed:
            print(f"NOT DONE  {f}", file=sys.stderr, flush=True)
        if time.time() + 120 > stop:
            return 1 if failed else 0  # the last pass decides
        time.sleep(120)


if __name__ == "__main__":
    sys.exit(main())
