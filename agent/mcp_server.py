#!/usr/bin/env python3
"""MCP server for Afterhours: lets an AI agent check capacity, quote fees and
draw from a standby line.

The agent can only do what the drawer key allows on-chain: draw within the
line's limit, only to payees the holder approved. It never sees a secret
key; signing happens in the Stellar CLI keystore under an alias.

Run:   python3 agent/mcp_server.py            (stdio)
Config for an MCP client:
  {"command": "python3", "args": ["<repo>/agent/mcp_server.py"],
   "env": {"NETWORK": "testnet", "AFTERHOURS_DRAWER": "ah5-drawer"}}
"""
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from mcp.server.mcpserver import MCPServer  # noqa: E402
from mcp.types import ToolAnnotations  # noqa: E402

from afterhours_agent import Afterhours, AfterhoursError  # noqa: E402

server = MCPServer(
    name="afterhours",
    instructions=(
        "Afterhours gives holders of permissioned money-market fund shares USDC "
        "at any hour without selling. Use afterhours_status and afterhours_line "
        "before drawing. afterhours_draw moves real (testnet) funds: draw only "
        "what the user asked for, only to a payee already on the line. The "
        "contract rejects anything else. Amounts are USDC decimals."
    ),
)
READ = ToolAnnotations(readOnlyHint=True, idempotentHint=True, openWorldHint=True)
WRITE = ToolAnnotations(readOnlyHint=False, destructiveHint=False,
                        idempotentHint=False, openWorldHint=True)


def _ah() -> Afterhours:
    return Afterhours()


def _run(fn):
    try:
        return fn()
    except (AfterhoursError, ValueError) as e:
        return {"error": str(e)}
    except FileNotFoundError:
        return {"error": "the stellar CLI was not found; install Stellar CLI 30.x"}
    except (OSError, subprocess.CalledProcessError) as e:
        return {"error": f"could not run the stellar CLI: {e}"}


@server.tool(annotations=READ)
def afterhours_status() -> dict:
    """Current lending window: cutoff time, USDC capacity, amount reserved for
    standby lines, first-loss reserve, fund NAV and its age, rate and haircut."""
    return _run(lambda: _ah().status())


@server.tool(annotations=READ)
def afterhours_quote(amount: str, hours: float = 48) -> dict:
    """Fee in USDC for borrowing `amount` USDC now and repaying after `hours`
    (a one-hour minimum applies)."""
    return _run(lambda: _ah().quote(amount, hours))


@server.tool(annotations=READ)
def afterhours_line(line_id: int) -> dict:
    """A standby line: limit, drawn, available, allowed payees, pending payee,
    drawer key, expiry and its advance id once drawn."""
    return _run(lambda: _ah().line(line_id))


@server.tool(annotations=READ)
def afterhours_owed(advance_id: int) -> dict:
    """Status of an advance and the USDC that would close it right now."""
    return _run(lambda: _ah().owed(advance_id))


@server.tool(annotations=WRITE)
def afterhours_draw(line_id: int, amount: str, payee: str) -> dict:
    """Draw `amount` USDC from standby line `line_id` to `payee` (must already
    be an allowed payee on the line). Signed by the configured drawer key.
    Returns the advance id and transaction link."""
    return _run(lambda: _ah().draw(line_id, amount, payee))


@server.tool(annotations=WRITE)
def afterhours_repay(advance_id: int, amount: str) -> dict:
    """Repay an advance with up to `amount` USDC from the configured payer key.
    Any excess over what is owed is refunded in the same transaction."""
    return _run(lambda: _ah().repay(advance_id, amount))


if __name__ == "__main__":
    server.run("stdio")
