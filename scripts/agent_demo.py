#!/usr/bin/env python3
"""Agent scene on testnet: an MCP client draws from a standby line.

1. Setup (holder): fresh NAV, lender deposit, holder opens a standby line
   with one approved payee and a separate drawer key for the agent.
2. Agent (over MCP, stdio): reads status and the line, draws to the
   approved payee, then tries an address the holder never approved,
   which the contract rejects, and repays.

Saves every result and tx hash to deployments/<network>.agent.json.
"""
import asyncio
import json
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "agent"))
from afterhours_agent import Afterhours, to_human, to_units  # noqa: E402
from mcp import ClientSession, StdioServerParameters  # noqa: E402
from mcp.client.stdio import stdio_client  # noqa: E402

ah = Afterhours()
NET = ah.network
log = {"setup": [], "agent": []}


def addr(role):
    return ah.d["accounts"][role]["address"]


def setup_tx(step, source, fn, contract=None, **args):
    value, tx = ah.send(fn, ah.alias(source), contract, **args)
    log["setup"].append({"step": step, "tx": tx, "explorer": ah.explorer(tx)})
    print(f"  {step}: {value}", file=sys.stderr)
    return value


def setup():
    subprocess.run([sys.executable, str(ROOT / "scripts" / "nav.py")], check=True,
                   capture_output=True)
    if ah.status()["seconds_to_cutoff"] < 300:
        wait = ah.status()["seconds_to_cutoff"] + 15
        print(f"  waiting {wait}s for a fresh window", file=sys.stderr)
        time.sleep(wait)
        subprocess.run([sys.executable, str(ROOT / "scripts" / "nav.py")], check=True,
                       capture_output=True)
    w = ah.current_window()
    holder, lp = addr("holder"), addr("lp")
    setup_tx("mint TUSDC to holder", "usdc-issuer", "mint", ah.usdc,
             to=holder, amount=str(to_units(3000)))
    setup_tx("mint TUSDC to lender", "usdc-issuer", "mint", ah.usdc,
             to=lp, amount=str(to_units(5000)))
    setup_tx("holder buys 2,000 TMMF", "holder", "subscribe", ah.agent,
             holder=holder, usdc_amount=str(to_units(2000)))
    setup_tx("lender commits 5,000 to the window", "lp", "lp_deposit",
             lp=lp, window=str(w), amount=str(to_units(5000)))
    fee = ah.view("line_fee", limit=str(to_units(1000)))
    line = setup_tx("holder opens a 1,000 standby line for the agent", "holder", "open_line",
                    holder=holder, shares=str(to_units(2000)), limit=str(to_units(1000)),
                    drawer=addr("drawer"), payees=[addr("payee")], max_fee=str(fee))
    return int(line)


async def agent(line_id):
    env = {**os.environ, "AFTERHOURS_DRAWER": ah.alias("drawer"),
           "AFTERHOURS_PAYER": ah.alias("holder")}
    params = StdioServerParameters(command=sys.executable,
                                   args=[str(ROOT / "agent" / "mcp_server.py")], env=env)
    async with stdio_client(params) as (r, w):
        async with ClientSession(r, w) as s:
            await s.initialize()

            async def call(name, **args):
                res = await s.call_tool(name, args)
                out = json.loads(res.content[0].text)
                log["agent"].append({"tool": name, "args": args, "result": out})
                print(f"  agent -> {name}({args}): {json.dumps(out)[:160]}", file=sys.stderr)
                return out

            tools = await s.list_tools()
            log["tools"] = [t.name for t in tools.tools]
            await call("afterhours_status")
            await call("afterhours_line", line_id=line_id)
            d = await call("afterhours_draw", line_id=line_id, amount="250", payee=addr("payee"))
            await call("afterhours_draw", line_id=line_id, amount="10", payee=addr("lp"))
            owed = await call("afterhours_owed", advance_id=d["advance"])
            buffer = to_human(to_units(owed["owed_now_usdc"]) + to_units(1))
            await call("afterhours_repay", advance_id=d["advance"], amount=buffer)


def main():
    print("Setup", file=sys.stderr)
    line_id = setup()
    print("Agent over MCP", file=sys.stderr)
    asyncio.run(agent(line_id))
    # Give the shares back: close the now-repaid line.
    setup_tx("holder closes the line", "holder", "close_line", line_id=str(line_id))
    out = ROOT / "deployments" / f"{NET}.agent.json"
    out.write_text(json.dumps(log, indent=2))
    print(f"Saved {out}", file=sys.stderr)


if __name__ == "__main__":
    main()
