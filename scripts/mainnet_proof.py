#!/usr/bin/env python3
"""Read-only facts about BENJI on Stellar mainnet, straight from Horizon.

Prints and saves (deployments/mainnet-proof.json):
  - authorized holders and supply of the real BENJI asset
  - how much BENJI sits in smart contracts (Soroban)
  - the issuer flags (auth required, revocable, clawback)
  - BENJI the issuer paid out during the most recent full weekend (UTC),
    when redemptions to cash are closed

The weekend payments are issuer-to-holder BENJI payments. Reading them as
dividends paid in shares is an inference: subscriptions and redemptions do
not settle on weekends, while BENJI pays its daily dividend as new shares.
"""
import datetime as dt
import json
import os
import sys
import urllib.parse
import urllib.request

HORIZON = os.environ.get("HORIZON", "https://horizon.stellar.org")
CODE = "BENJI"
ISSUER = "GBHNGLLIE3KWGKCHIKMHJ5HVZHYIK7WTBE4QF5PLAKL4CJGSEU7HZIW5"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": "afterhours-mainnet-proof"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r)


def last_full_weekend(now):
    """Saturday 00:00 to Monday 00:00 UTC of the latest weekend already over."""
    days_since_monday = now.weekday()
    this_monday = (now - dt.timedelta(days=days_since_monday)).replace(
        hour=0, minute=0, second=0, microsecond=0)
    return this_monday - dt.timedelta(days=2), this_monday


def weekend_payments(start, end):
    url = (f"{HORIZON}/accounts/{ISSUER}/payments?"
           + urllib.parse.urlencode({"order": "desc", "limit": 200}))
    count, total, holders = 0, 0.0, set()
    while url:
        page = get(url)
        records = page["_embedded"]["records"]
        if not records:
            break
        for p in records:
            t = dt.datetime.fromisoformat(p["created_at"].replace("Z", "+00:00"))
            if t >= end:
                continue
            if t < start:
                return count, total, len(holders)
            if (p.get("type") == "payment" and p.get("asset_code") == CODE
                    and p.get("asset_issuer") == ISSUER and p.get("from") == ISSUER):
                count += 1
                total += float(p["amount"])
                holders.add(p["to"])
        url = page["_links"]["next"]["href"]
    return count, total, len(holders)


def main():
    now = dt.datetime.now(dt.timezone.utc)
    asset = get(f"{HORIZON}/assets?" + urllib.parse.urlencode(
        {"asset_code": CODE, "asset_issuer": ISSUER}))["_embedded"]["records"][0]
    start, end = last_full_weekend(now)
    count, total, holders = weekend_payments(start, end)
    out = {
        "as_of": now.isoformat(timespec="seconds"),
        "source": HORIZON,
        "asset": f"{CODE}:{ISSUER}",
        "authorized_holders": asset["accounts"]["authorized"],
        "authorized_supply": asset["balances"]["authorized"],
        "held_in_contracts": asset["contracts_amount"],
        "contracts_holding": asset["num_contracts"],
        "flags": asset["flags"],
        "weekend": {"from": start.isoformat(), "to": end.isoformat(),
                    "issuer_payments": count, "benji_paid": round(total, 7),
                    "holders_paid": holders},
    }
    os.makedirs(os.path.join(ROOT, "deployments"), exist_ok=True)
    with open(os.path.join(ROOT, "deployments", "mainnet-proof.json"), "w") as f:
        json.dump(out, f, indent=2)
    json.dump(out, sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
