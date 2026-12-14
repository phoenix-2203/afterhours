#!/usr/bin/env python3
"""Post-quantum guardian scene on testnet.

1. Holder opens a standby line and attaches an ML-DSA-65 guardian key.
2. The holder's own (classical) key tries to add a payee: rejected
   (GuardianRequired). No classical key can add a destination any more.
3. The guardian signs the exact bytes the contract hands out; any account
   (here the lender) submits it; the payee is usable at once.
4. A tampered signature is rejected; the agent draws to the new payee.

Saves results to deployments/<network>.pq.json. Needs node (scripts/pq).
"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "agent"))
from afterhours_agent import Afterhours, AfterhoursError, to_units  # noqa: E402

ah = Afterhours()
PQ = ROOT / "scripts" / "pq"
SEED = ROOT / "deployments" / f"{ah.network}.guardian.secret"
log = {"steps": []}


def addr(role):
    return ah.d["accounts"][role]["address"]


def node(*args):
    return subprocess.run(["node", str(PQ / "guardian.mjs"), *args], check=True,
                          capture_output=True, text=True).stdout.strip()


def tx(step, source, fn, contract=None, **args):
    value, h = ah.send(fn, ah.alias(source), contract, **args)
    log["steps"].append({"step": step, "tx": h, "explorer": ah.explorer(h), "result": value})
    print(f"  {step}: ok {h[:12] if h else ''}", file=sys.stderr)
    return value


def rejected(step, source, fn, **args):
    try:
        ah.send(fn, ah.alias(source), None, **args)
    except AfterhoursError as e:
        log["steps"].append({"step": step, "rejected": str(e)})
        print(f"  {step}: {e}", file=sys.stderr)
        return
    raise SystemExit(f"expected rejection: {step}")


def new_supplier():
    """A fresh account with a TUSDC trustline: a new business to pay."""
    name = ah.alias("supplier")
    st = ah.stellar
    if subprocess.run([st, "keys", "address", name], capture_output=True).returncode != 0:
        subprocess.run([st, "keys", "generate", name, "--network", ah.network, "--fund"],
                       check=True, capture_output=True)
    subprocess.run([st, "tx", "new", "change-trust", "--source", name, "--network", ah.network,
                    "--line", ah.d["assets"]["usdc"]], capture_output=True)
    return subprocess.run([st, "keys", "address", name], check=True, capture_output=True,
                          text=True).stdout.strip()


def main():
    if not (PQ / "node_modules").exists():
        subprocess.run(["npm", "install", "--silent"], cwd=PQ, check=True)
    holder, lp = addr("holder"), addr("lp")
    if ah.status()["seconds_to_cutoff"] < 300:
        import time
        time.sleep(ah.status()["seconds_to_cutoff"] + 15)
    w = ah.current_window()
    tx("mint TUSDC to holder", "usdc-issuer", "mint", ah.usdc, to=holder, amount=str(to_units(3000)))
    tx("mint TUSDC to lender", "usdc-issuer", "mint", ah.usdc, to=lp, amount=str(to_units(5000)))
    tx("holder buys 2,000 TMMF", "holder", "subscribe", ah.agent,
       holder=holder, usdc_amount=str(to_units(2000)))
    tx("lender commits 5,000", "lp", "lp_deposit", lp=lp, window=str(w), amount=str(to_units(5000)))
    fee = ah.view("line_fee", limit=str(to_units(1000)))
    line = tx("open standby line", "holder", "open_line", holder=holder,
              shares=str(to_units(2000)), limit=str(to_units(1000)), drawer=addr("drawer"),
              payees=[addr("payee")], max_fee=str(fee))

    pk = node("keygen", str(SEED))
    log["guardian_public_key_bytes"] = len(pk) // 2
    tx("holder attaches ML-DSA-65 guardian", "holder", "set_guardian",
       line_id=str(line), public_key=pk)

    supplier = new_supplier()
    rejected("holder's classical key tries to add a payee", "holder", "propose_payee",
             line_id=str(line), payee=supplier)

    msg = ah.view("payee_message", line_id=str(line), payee=supplier)
    sig = node("sign", str(SEED), msg)
    log["signature_bytes"] = len(sig) // 2
    bad = sig[:200] + ("0" if sig[200] != "0" else "1") + sig[201:]
    rejected("tampered guardian signature", "lp", "add_payee_pq",
             line_id=str(line), payee=supplier, signature=bad)
    tx("guardian-signed payee added (submitted by another account)", "lp", "add_payee_pq",
       line_id=str(line), payee=supplier, signature=sig)

    adv = tx("agent draws to the new payee at once", "drawer", "draw",
             line_id=str(line), amount=str(to_units(100)), payee=supplier)
    owed = int(ah.view("owed", id=str(adv)))
    tx("holder repays", "holder", "repay", payer=holder, id=str(adv),
       amount=str(owed + to_units(1)))
    tx("holder closes the line", "holder", "close_line", line_id=str(line))

    out = ROOT / "deployments" / f"{ah.network}.pq.json"
    out.write_text(json.dumps(log, indent=2))
    print(f"Saved {out}", file=sys.stderr)


if __name__ == "__main__":
    main()
