"""Shared core for the Afterhours CLI plugin and MCP server.

Talks to the deployed contracts through the Stellar CLI, so keys stay in the
CLI's own keystore: callers name a key alias, never a secret. Amounts are
human decimals in and out ("250.5" = 250.5 USDC); the contracts use 7
decimals.
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import time
from dataclasses import dataclass
from decimal import Decimal
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCALE = Decimal(10_000_000)


AMOUNT = re.compile(r"^\d{1,20}(\.\d{1,7})?$")
ADDRESS = re.compile(r"^[GC][A-Z2-7]{55}$")
I128_MAX = 2**127 - 1


def to_units(amount: str | float | int | Decimal) -> int:
    """Plain decimal USDC ("250", "0.5") to 7-decimal units. Rejects
    anything else: signs, exponents, separators, NaN, too many decimals."""
    text = str(amount).strip()
    if not AMOUNT.match(text):
        if re.match(r"^\d+\.\d{8,}$", text):
            raise ValueError("at most 7 decimal places")
        raise ValueError(f"not a plain positive amount: {text!r}")
    units = int(Decimal(text) * SCALE)
    if units <= 0:
        raise ValueError("amount must be positive")
    if units > I128_MAX:
        raise ValueError("amount too large")
    return units


def check_address(addr: str) -> str:
    """A Stellar account (G...) or contract (C...) address."""
    addr = str(addr).strip()
    if not ADDRESS.match(addr):
        raise ValueError(f"not a Stellar address: {addr!r}")
    return addr


def to_human(units: int | str) -> str:
    return f"{Decimal(int(units)) / SCALE:.7f}".rstrip("0").rstrip(".")


class AfterhoursError(RuntimeError):
    pass


# Contract error codes from contracts/afterhours/src/lib.rs, for readable messages.
ERRORS = {
    1: "BadConfig", 2: "NotAuthorizedHolder", 3: "PoolNotApproved", 4: "OverCapacity",
    5: "OverBorrowerCap", 6: "HaircutBreached", 7: "NavStale", 8: "NavBelowFloor",
    9: "Paused", 10: "WindowLocked", 11: "NotMatured", 12: "AlreadyClosed",
    13: "MathOverflow", 14: "NonPositiveAmount", 15: "NoSuchAdvance", 16: "NoSuchWindow",
    17: "NotACutoff", 18: "WindowClosedForDeposits", 19: "BelowMinimumDeposit",
    20: "LpNotAllowed", 21: "InsufficientUnits", 22: "RedemptionPending",
    23: "NothingToClaim", 24: "NoSuchLine", 25: "LineClosed", 26: "PayeeNotAllowed",
    27: "OverLimit", 28: "TooManyPayees", 29: "LineExpired", 30: "NotYourLine",
    31: "FeeAboveMax", 32: "GuardianRequired", 33: "GuardianAlreadySet", 34: "NoGuardian",
    35: "NavAboveCeiling",
}


@dataclass
class Afterhours:
    network: str = os.environ.get("NETWORK", "testnet")
    stellar: str = os.environ.get("STELLAR", "stellar")

    def __post_init__(self):
        path = ROOT / "deployments" / f"{self.network}.json"
        if not path.exists():
            raise AfterhoursError(f"no deployment at {path}; run scripts/deploy.sh")
        self.d = json.loads(path.read_text())
        c = self.d["contracts"]
        self.pool, self.agent = c["afterhours"], c["mock_transfer_agent"]
        self.nav, self.usdc = c["nav_attestor"], c["usdc_sac"]
        self.prefix = self.d["accounts"]["admin"]["alias"].rsplit("-", 1)[0]

    # ---- plumbing ----

    def alias(self, role: str) -> str:
        return f"{self.prefix}-{role}"

    def _invoke(self, contract: str, source: str, fn: str, args: dict, send: bool):
        cmd = [self.stellar, "contract", "invoke", "--network", self.network,
               "--source", source, "--id", contract]
        if not send:
            cmd += ["--send", "no"]
        cmd += ["--", fn]
        for k, v in args.items():
            # --name=value, so a value can never be read as another flag.
            cmd.append(f"--{k}={v if isinstance(v, str) else json.dumps(v)}")
        p = subprocess.run(cmd, capture_output=True, text=True)
        if p.returncode != 0:
            m = re.search(r"Error\(Contract, #(\d+)\)", p.stderr)
            if m:
                code = int(m.group(1))
                raise AfterhoursError(f"rejected by contract: {ERRORS.get(code, code)} (#{code})")
            if "Error(Crypto, InvalidInput)" in p.stderr:
                raise AfterhoursError("rejected by the host: signature check failed (Crypto, InvalidInput)")
            raise AfterhoursError(p.stderr.strip().splitlines()[-1] if p.stderr.strip() else "invoke failed")
        out = p.stdout.strip()
        value = json.loads(out) if out else None
        tx = None
        m = re.search(r"Signing transaction: ([0-9a-f]{64})", p.stderr)
        if m:
            tx = m.group(1)
        return value, tx

    def view(self, fn: str, contract: str | None = None, **args):
        return self._invoke(contract or self.pool, self.alias("operator"), fn, args, False)[0]

    def send(self, fn: str, source: str, contract: str | None = None, **args):
        value, tx = self._invoke(contract or self.pool, source, fn, args, True)
        return value, tx

    def explorer(self, tx: str | None) -> str | None:
        return f"https://stellar.expert/explorer/{self.network}/tx/{tx}" if tx else None

    # ---- reads ----

    def current_window(self) -> int:
        grace = self.d["calendar"]["grace"]
        return int(self.view("next_settlement", self.agent, now=str(int(time.time()) + grace)))

    def status(self, window: int | None = None) -> dict:
        w = window or self.current_window()
        win = self.view("window", window=str(w))
        nav = self.view("latest", self.nav)
        cfg = self.view("config")
        return {
            "network": self.network,
            "pool": self.pool,
            "window_cutoff_utc": time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime(w)),
            "window": w,
            "seconds_to_cutoff": max(0, w - int(time.time())),
            "capacity_usdc": to_human(self.view("capacity", window=str(w))),
            "reserved_for_lines_usdc": to_human(win["reserved"]),
            "open_advances": win["open"],
            "first_loss_reserve_usdc": to_human(self.view("reserve")),
            "paused": self.view("is_paused"),
            "nav": to_human(nav["price"]) if nav else None,
            "nav_age_seconds": (int(time.time()) - int(nav["timestamp"])) if nav else None,
            "rate_apr_percent": int(cfg["rate_bps"]) / 100,
            "haircut_percent": int(cfg["haircut_bps"]) / 100,
        }

    def quote(self, amount: str, hours: float) -> dict:
        hours = float(hours)
        if not 0 < hours <= 24 * 366:
            raise ValueError("hours must be between 0 and 8784")
        until = int(time.time() + hours * 3600)
        fee = self.view("quote", amount=str(to_units(amount)), until=str(until))
        return {"amount_usdc": amount, "hours": hours, "fee_usdc": to_human(fee)}

    def line(self, line_id: int) -> dict:
        l = self.view("line", id=str(line_id))
        return {
            "line": line_id,
            "open": l["open"],
            "limit_usdc": to_human(l["limit"]),
            "drawn_usdc": to_human(l["drawn"]),
            "available_usdc": to_human(int(l["limit"]) - int(l["drawn"])) if int(l["limit"]) > int(l["drawn"]) else "0",
            "allowed_payees": l["payees"],
            "pending_payee": l["pending"][0] if l["pending"] else None,
            "drawer": l["drawer"],
            "expires_utc": time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime(int(l["maturity"]))),
            "advance": int(l["advance"]) or None,
        }

    def owed(self, advance_id: int) -> dict:
        a = self.view("advance", id=str(advance_id))
        return {
            "advance": advance_id,
            "status": a["status"],
            "owed_now_usdc": to_human(self.view("owed", id=str(advance_id))),
            "matures_utc": time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime(int(a["maturity"]))),
        }

    # ---- writes ----

    def draw(self, line_id: int, amount: str, payee: str, drawer: str | None = None) -> dict:
        source = drawer or os.environ.get("AFTERHOURS_DRAWER") or self.alias("drawer")
        advance, tx = self.send("draw", source, line_id=str(int(line_id)),
                                amount=str(to_units(amount)), payee=check_address(payee))
        return {"drew_usdc": amount, "to": payee, "advance": int(advance),
                "tx": tx, "explorer": self.explorer(tx)}

    def repay(self, advance_id: int, amount: str, payer: str | None = None) -> dict:
        source = payer or os.environ.get("AFTERHOURS_PAYER") or self.alias("holder")
        address = subprocess.run([self.stellar, "keys", "address", source],
                                 capture_output=True, text=True, check=True).stdout.strip()
        paid, tx = self.send("repay", source, payer=address, id=str(int(advance_id)),
                             amount=str(to_units(amount)))
        return {"paid_usdc": to_human(paid), "advance": advance_id, "tx": tx,
                "explorer": self.explorer(tx)}
