#!/usr/bin/env python3
"""Look for problems across the whole repository, not just the contracts.

Runs the code checks (format, lint, tests, both fuzzers) and then the
consistency checks that tests can't see: numbers in the docs against the
real test count, the agent's error table against the contract, the wasm
on testnet against the release hashes, links, secrets, and the agent's
input validation. Prints every finding and exits non-zero if there is one.

    ./scripts/audit.py                 # everything (several minutes)
    ./scripts/audit.py --quick         # skip the long fuzz runs and the network
    FUZZ_SEEDS=300 ./scripts/audit.py  # a deeper fuzz run
"""
import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)
findings: list[str] = []
passed: list[str] = []


def check(name: str, ok: bool, detail: str = "") -> None:
    (passed if ok else findings).append(name if ok else f"{name}: {detail}")
    print(f"  [{'ok' if ok else 'FINDING'}] {name}{'' if ok else ': ' + detail}", flush=True)


def run(cmd: str, env: dict | None = None, timeout: int = 3600) -> tuple[int, str]:
    p = subprocess.run(cmd, shell=True, capture_output=True, text=True, timeout=timeout,
                       env={**os.environ, **(env or {})})
    return p.returncode, p.stdout + p.stderr


def tracked(*globs: str) -> list[Path]:
    out = run("git ls-files " + " ".join(globs))[1].split()
    return [ROOT / f for f in out]


def code_checks(quick: bool) -> dict:
    print("Code", flush=True)
    rc, _ = run("cargo fmt --all -- --check")
    check("cargo fmt", rc == 0, "formatting differs")
    rc, out = run("cargo clippy --workspace --all-targets -q -- -D warnings")
    check("clippy, warnings as errors", rc == 0, out.strip().splitlines()[-1] if out.strip() else "")
    rc, out = run("cargo test --workspace -q")
    counts = [int(n) for n in re.findall(r"test result: ok\. (\d+) passed", out)]
    check("cargo test", rc == 0, "failures:\n" + "\n".join(l for l in out.splitlines() if "FAILED" in l or "panicked" in l))
    if not quick:
        seeds = os.environ.get("FUZZ_SEEDS", "60")
        rc, out = run("cargo test -p afterhours --release -q fuzz -- --nocapture", {"FUZZ_SEEDS": seeds})
        summary = "; ".join(l.strip(" .") for l in out.splitlines() if "seeds:" in l)
        check(f"fuzzers, {seeds} seeds each ({summary})", rc == 0,
              "\n".join(l for l in out.splitlines() if "panicked" in l or "seed " in l)[:800])
    return {"tests": sum(counts)}


def doc_checks(facts: dict) -> None:
    print("Docs against the code", flush=True)
    n = facts["tests"]
    for f in ["README.md", "docs/submission/description.md"]:
        text = (ROOT / f).read_text()
        stated = set(re.findall(r"(\d{2,4})(?:%20| )(?:tests|passing)", text))
        check(f"{f} states the real test count ({n})", stated <= {str(n)},
              f"says {sorted(stated)}")
    stats = json.loads((ROOT / "web/data/stats.json").read_text())
    check("web/data/stats.json test count", stats.get("tests") == n, f"says {stats.get('tests')}")

    lib = (ROOT / "contracts/afterhours/src/lib.rs").read_text()
    enum = dict((int(c), name) for name, c in re.findall(r"^\s+(\w+) = (\d+),", lib.split("pub enum Error")[1].split("}")[0], re.M))
    agent = (ROOT / "agent/afterhours_agent/__init__.py").read_text()
    table = dict((int(c), name) for c, name in re.findall(r'(\d+): "(\w+)"', agent))
    check("agent error table matches the contract's errors", table == enum,
          f"differs at {sorted(set(enum.items()) ^ set(table.items()))}")

    dep = json.loads((ROOT / "deployments/testnet.json").read_text())
    rel = dep.get("release", "")
    for f in ["README.md", "docs/submission/description.md", "web/index.html", "web/app/index.html",
              "scripts/deploy.sh", ".github/workflows/release.yml"]:
        text = (ROOT / f).read_text()
        other = sorted(set(re.findall(r"\bv\d+\.\d+\.\d+\b", text)) - {rel})
        check(f"{f} names only the deployed release ({rel})", not other, f"also names {other}")
    readme = (ROOT / "README.md").read_text()
    prefix = dep["accounts"]["admin"]["alias"].rsplit("-", 1)[0]
    for f in ["web/app/index.html", "agent/mcp_server.py", "README.md", "AGENTS.md"]:
        aliases = set(re.findall(r"\b(ah\d*)-(?:operator|drawer|holder|admin|issuer|lp|payee)\b", (ROOT / f).read_text()))
        check(f"{f} uses the deployed key-alias prefix ({prefix})", aliases <= {prefix, "ah"},
              f"uses {sorted(aliases)}")
    for key, cid in dep["contracts"].items():
        check(f"README links the deployed {key}", cid in readme, f"{cid} missing")
    runs = ""
    for name in ["testnet.demo.json", "testnet.agent.json", "testnet.pq.json", "testnet.try.json", "testnet.overdue.json"]:
        p = ROOT / "deployments" / name
        check(f"deployments/{name} exists", p.exists(), "missing")
        runs += p.read_text() if p.exists() else ""
    for f in ["README.md", "docs/submission/description.md"]:
        hashes = set(re.findall(r"\b[0-9a-f]{64}\b", (ROOT / f).read_text()))
        stale = sorted(h[:8] for h in hashes if h not in runs)
        check(f"every transaction hash in {f} is in a recorded run", not stale, f"not in any run: {stale}")

    bad = []
    for f in tracked("*.md"):
        for m in re.finditer(r"\]\(([^)#\s]+)(#[^)]*)?\)", f.read_text()):
            u = m.group(1)
            if not u.startswith(("http", "mailto")) and not (f.parent / u).resolve().exists():
                bad.append(f"{f.relative_to(ROOT)} -> {u}")
    check("relative links in Markdown resolve", not bad, "; ".join(bad[:8]))
    check("no placeholder text left", "[link to add]" not in readme
          and "[link to add]" not in (ROOT / "docs/submission/description.md").read_text(),
          "README or description still says [link to add] (demo video link)")


def hygiene_checks() -> None:
    print("Repository hygiene", flush=True)
    secret = re.compile(r"\bS[A-Z2-7]{55}\b")
    leaks = [str(f.relative_to(ROOT)) for f in tracked() if f.is_file() and f.stat().st_size < 2_000_000
             and f.suffix not in {".png", ".webp", ".woff2", ".wasm", ".ico"}
             and secret.search(f.read_text(errors="ignore"))]
    check("no Stellar secret keys in tracked files", not leaks, ", ".join(leaks))
    junk = [f for f in run("git ls-files")[1].split() if re.search(r"(__pycache__|\.pyc$|\.secret$|^\.env|test_snapshots/|node_modules/)", f)]
    check("no build junk or secrets tracked", not junk, ", ".join(junk[:8]))
    rc, out = run("python3 -m pyflakes agent/afterhours_agent agent/mcp_server.py agent/stellar-afterhours scripts/*.py")
    check("Python lint (pyflakes)", rc == 0 or "No module named pyflakes" in out, out.strip()[:400])


def agent_checks() -> None:
    print("Agent input validation", flush=True)
    sys.path.insert(0, str(ROOT / "agent"))
    from afterhours_agent import check_address, to_units  # noqa: E402
    good = {"1": 10_000_000, "0.5": 5_000_000, "0.0000001": 1, " 2 ": 20_000_000}
    for text, want in good.items():
        try:
            ok = to_units(text) == want
        except ValueError:
            ok = False
        check(f"amount {text!r} accepted", ok, "rejected or wrong")
    for text in ["0", "-5", "1e3", "1,000", "NaN", "inf", "0.00000001", "abc", "9" * 40]:
        try:
            to_units(text)
            ok = False
        except ValueError:
            ok = True
        check(f"amount {text!r} rejected", ok, "accepted")
    for text in ["--help", "GABC", "G" + "A" * 55 + "!"]:
        try:
            check_address(text)
            ok = False
        except ValueError:
            ok = True
        check(f"payee {text!r} rejected", ok, "accepted")


def network_checks() -> None:
    print("Testnet", flush=True)
    dep = json.loads((ROOT / "deployments/testnet.json").read_text())
    rel = dep.get("release")
    sums = ROOT / f"deployments/wasm-{rel}/SHA256SUMS"
    if not sums.exists():
        check("release hashes recorded", False, f"{sums} missing")
        return
    want = {l.split()[1].split("_v")[0]: l.split()[0] for l in sums.read_text().splitlines() if l.strip()}
    for name in ["afterhours", "nav_attestor", "mock_transfer_agent"]:
        rc, out = run(f"stellar contract fetch --id {dep['contracts'][name]} --network testnet -o /tmp/audit_{name}.wasm"
                      f" && sha256sum /tmp/audit_{name}.wasm", timeout=120)
        got = out.split()[0] if rc == 0 and out.split() else out.strip()[:200]
        check(f"on-chain {name} wasm is the {rel} release build", got == want.get(name), f"got {got}")
    rc, out = run("stellar contract invoke --id {} --network testnet --source-account {} --send no -- solvency"
                  .format(dep["contracts"]["afterhours"], dep["accounts"]["operator"]["address"]), timeout=120)
    try:
        s = json.loads(out.strip().splitlines()[-1])
        check("pool holds at least what it owes", int(s["usdc_surplus"]) >= 0, f"surplus {s['usdc_surplus']}")
        check("pool share books match its balance", s["shares_held"] == s["shares_booked"],
              f"held {s['shares_held']} vs booked {s['shares_booked']}")
    except Exception as e:  # noqa: BLE001
        check("solvency() readable on testnet", False, f"{e}: {out[-300:]}")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--quick", action="store_true", help="skip the long fuzz runs and the network")
    a = ap.parse_args()
    facts = code_checks(a.quick)
    doc_checks(facts)
    hygiene_checks()
    agent_checks()
    if not a.quick:
        network_checks()
    print(f"\n{len(passed)} checks passed, {len(findings)} findings.")
    for f in findings:
        print(" -", f)
    sys.exit(1 if findings else 0)


if __name__ == "__main__":
    main()
