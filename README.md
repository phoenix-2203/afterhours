<p><img src="docs/brand/wordmark-light.svg" alt="Afterhours" width="320"></p>

![Stellar testnet](https://img.shields.io/badge/Stellar-testnet%20live-E8710A)
![Tests](https://img.shields.io/badge/tests-118%20passing-success)
![On-chain checks](https://img.shields.io/badge/on--chain%20checks-38%2F38-success)
![Release](https://img.shields.io/badge/attested%20build-v0.1.0-15161C)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

**Cash at any hour against tokenized money-market fund shares on Stellar, without selling them and without liquidation.**

Tokenized funds such as BENJI trade on Stellar around the clock, but turning shares into cash waits for the fund's next business-day cutoff. Afterhours lets an approved holder pledge fund shares and get USDC in seconds, on a Sunday at 3am if need be, while the shares keep earning. Repay by the deadline and every share comes back with its dividends. Miss it, and the pool asks the fund's own transfer agent to redeem only what is owed, timed to settle at the same cutoff the lenders' money is due; every other share goes back to the holder. Lenders commit USDC to one window at a time and are paid at its cutoff.

- **See it live (no wallet, about 2 minutes):** [https://phoenix-2203.github.io/afterhours/](https://phoenix-2203.github.io/afterhours/): a live mainnet BENJI meter, a weekend calculator, a replay of the real testnet run, and the [live pool](https://phoenix-2203.github.io/afterhours/app/) read straight from the contract
- **Check every claim in one command** (read-only, no keys; about a minute once the contracts have compiled): `./scripts/verify.sh` reruns 118 tests, then confirms all 38 recorded testnet transactions on public RPC
- **Run the whole story yourself on testnet** (15 to 20 minutes, it waits for real 10-minute windows): `./scripts/deploy.sh && ./scripts/demo.sh`
- **Every claim, its test and its transaction:** [CLAIMS.md](CLAIMS.md)
- **Demo video:** [link to add]

Built for **Stellar Hacks: Full Orbit** (Stellar Development Foundation, DoraHacks, December 2026).

![The Afterhours landing page: "The fund closed for the weekend. Cash didn't." beside a live mainnet meter showing 2,030 BENJI issuer payouts last weekend, 1,411 approved holders and 0 BENJI in any smart contract](docs/screens/landing-light.png)

*The landing page. The meter reads BENJI's holders, supply and contract holdings live from Stellar Horizon; the weekend count comes from [`scripts/mainnet_proof.py`](scripts/mainnet_proof.py).*

---

## Contents

[The problem](#the-problem) · [How it works](#how-it-works) · [A real weekend, step by step](#a-real-weekend-step-by-step) · [What makes it different](#what-makes-afterhours-different) · [How it compares](#how-it-compares) · [Use cases](#use-cases) · [When money moves](#when-money-moves) · [How it uses Stellar](#how-it-uses-stellar) · [Live on testnet](#live-on-testnet) · [Hackathon requirements](#hackathon-requirements) · [Screens](#screens) · [What has been verified](#what-has-been-verified) · [Trust model and limits](#trust-model-and-limits) · [Architecture](#architecture) · [How to run](#how-to-run) · [Roadmap](#roadmap) · [Team](#team)

---

## The problem

- **The shares are on-chain; the cash isn't.** BENJI, the largest tokenized fund on Stellar, is held by 1,411 wallets the issuer has approved. Redeeming shares for cash waits for the transfer agent's next business-day cutoff.
- **Weekends are dead time.** Over the weekend of 2026-12-12 the BENJI issuer made **2,030 payments (256,136 BENJI) to 1,015 holders**, and none of it could become cash before Monday. ([`mainnet-proof.json`](deployments/mainnet-proof.json); reading those payments as dividends paid in new shares is our inference.)
- **Nothing on-chain lends against them.** 0 BENJI sits in any smart contract. Fund shares are permissioned: the issuer can freeze and claw back, so a normal lending pool, which liquidates by selling to anyone, can't hold them.
- **So holders sell or wait.** A desk that needs dollars on Sunday sells yield-bearing shares and buys them back later, or misses the trade.

Tokenized funds and treasuries on Stellar passed $5 billion during 2026 ([Full Orbit brief](https://dorahacks.io/hackathon/stellar-hacks-full-orbit/detail)). Afterhours is the missing piece between "on-chain" and "available".

## How it works

```
Lender ── USDC ──► window (ends at the fund's next cutoff) ◄── capacity reserved ── Standby line
                         │                                                       (holder + drawer key)
Holder ── fund shares ──►│── USDC in seconds ──► holder or approved payee
                         │
   repay before deadline ├──► every share back, dividends included
   miss the deadline     └──► transfer agent redeems (debt + fee) worth of shares at that same cutoff
                              ─► lenders paid, excess refunded, every other share returned
```

| Piece | What it does |
|---|---|
| **Pool** ([`contracts/afterhours`](contracts/afterhours/src/lib.rs)) | Windows, bridges, standby lines, repay, mature, settle, `sync()` and `solvency()`. Per-second fees with a 1-hour minimum. Pledged shares sit in one index so dividends reach the right borrowers. No admin power over funds: the admin can only pause new lending. |
| **NAV attestor** ([`contracts/nav_attestor`](contracts/nav_attestor/src/lib.rs)) | Stores the fund's price only when 2 of 3 ed25519 signers agree. Signatures bind the attestor, the asset, the price, the time and a sequence, so stale, replayed, reordered and cross-contract prices are rejected. |
| **Mock transfer agent** ([`contracts/mock_transfer_agent`](contracts/mock_transfer_agent/src/lib.rs)) | **Testnet stand-in** for the fund's back office: admin of the mock fund token, approves and freezes wallets, claws back, pays dividends as new shares, and settles redemptions only at its cutoff. |
| **Agent tools** ([`agent/`](agent/)) | A Stellar CLI plugin (`stellar afterhours …`) and an MCP server, so an AI agent can check capacity, quote, draw and repay. Keys stay in the Stellar CLI keystore. |
| **Post-quantum guardian** | A holder can lock a line so that only an ML-DSA-65 signature can add a payee; after that, no classical key (not even the holder's) can redirect funds. |
| **Website** ([`web/`](web/)) | Landing page and live pool app. Every number is read from Horizon or simulated against the contract in the browser. |

## A real weekend, step by step

Played on testnet against the attested release build, with 10-minute demo windows ([`deployments/testnet.demo.json`](deployments/testnet.demo.json)). Every step is a real transaction.

1. **A lender commits 10,000 TUSDC** to the window: [`d989b0f2…`](https://stellar.expert/explorer/testnet/tx/d989b0f215827858933da7984e4453909bf2a1d7b6c2d495f5a61d28d68ad5ec)
2. **Bridge:** a holder pledges 1,000 TMMF and gets 500 TUSDC at once: [`b4a0e953…`](https://stellar.expert/explorer/testnet/tx/b4a0e9539c29e4c51ae19e5387e3da9f0e2aa81348b92f2b19264c5e8c740710)
3. **Standby line:** 1,500 TMMF pledged, 600 TUSDC reserved, a separate drawer key named: [`7088d5f7…`](https://stellar.expert/explorer/testnet/tx/7088d5f7d6df09bf863c6ac1c1fdd21af8cedd6fc627b8f1834fec4d7424c8f7)
4. **The drawer (an agent key) draws 400 TUSDC** to the approved payee: [`b3595cae…`](https://stellar.expert/explorer/testnet/tx/b3595cae48a873f49bc97a48e80714f9fd4c8a8cd1eb473e6de54e3e90d8ad34)
5. **It tries to pay an address the holder never approved,** and the contract refuses: `Error(Contract, #26)`
6. **A weekend dividend** lands on the pool as new shares: [`6a9c46ba…`](https://stellar.expert/explorer/testnet/tx/6a9c46bad67d1e99c74b367e031fd3bf2dd526bdc823ae38522ed42e10432688), and the pool books it: [`0d7203ea…`](https://stellar.expert/explorer/testnet/tx/0d7203ead8ea82a13b0841aa82fe5966dcbcdcdf888a251e5afcd642116b3192)
7. **The bridge is repaid;** every share comes back, dividend included: [`00a54581…`](https://stellar.expert/explorer/testnet/tx/00a54581130629894da9096c11cdcb358fc49d02f51c253fda26b7e9ee6fd780)
8. **The line misses its deadline.** The pool files a redemption for only what is owed and returns the rest: [`c64fee08…`](https://stellar.expert/explorer/testnet/tx/c64fee08664f91f1493778dfa77e4c0db737aa500d16560166acc288068a048f) (owed 400.0018 TUSDC, redeemed 402.01 of about 1,501 TMMF)
9. **At the cutoff the transfer agent pays,** [`a04d9bc9…`](https://stellar.expert/explorer/testnet/tx/a04d9bc973de624645bd701888cef6e39780888ec91d5d3a6672a5d0fc82a83a), **the pool collects and refunds the holder's buffer,** [`9c6cf70c…`](https://stellar.expert/explorer/testnet/tx/9c6cf70cef98f25e9e3550186a625ee6cfa91558d459aa2f22bc3a1e9ca37aad)
10. **The lender withdraws principal plus fees:** [`d9dceffa…`](https://stellar.expert/explorer/testnet/tx/d9dceffaf80fc7b47aff33de6bf8fa87601aa2dae19e5d1a64de85abf5fd3a99)

**An AI agent, over MCP** ([`deployments/testnet.agent.json`](deployments/testnet.agent.json)): it draws 250 TUSDC from a standby line ([`26f5cd7c…`](https://stellar.expert/explorer/testnet/tx/26f5cd7c1a3f72815fa9ddd29b34ca62a7672666dd29bb207a447b8ae271e292)), is refused when it tries an unapproved payee (`rejected by contract: PayeeNotAllowed (#26)`), and repays with a buffer that the pool refunds ([`322ef8d4…`](https://stellar.expert/explorer/testnet/tx/322ef8d4ec0539da245d59d342e09f7f8def3dbcb9a1c255552b7d8d6985cb23)).

**A post-quantum guardian** ([`deployments/testnet.pq.json`](deployments/testnet.pq.json)): the holder attaches an ML-DSA-65 key ([`efbaea3b…`](https://stellar.expert/explorer/testnet/tx/efbaea3b57c72ec162e14354f2199b0f105144267accfa153bb334f813088b03)); their own classical key is then refused (`rejected by contract: GuardianRequired (#32)`); a tampered signature is refused by the host; a guardian-signed payee is added by another account ([`47a9a117…`](https://stellar.expert/explorer/testnet/tx/47a9a11727094e504ee2d9188d9134977f173719123dead219129cab8ea334a3)) and paid at once ([`8f1e0a18…`](https://stellar.expert/explorer/testnet/tx/8f1e0a18c768de9d8f0925a6399c25e14f666abdb35fdad8e14c9a020d988aba)).

## What makes Afterhours different

- **No liquidation, ever.** An unpaid advance is closed by redeeming only (debt + fee) worth of shares through the fund's own transfer agent, at the price the fund pays. Nothing is sold to a market.
- **Duration matched by design.** Lenders commit to a window that ends at a fund cutoff, and every advance in it matures just before that cutoff, so a missed repayment settles on the same day the lenders' money is due.
- **The issuer stays in control.** Holders and the pool itself must be approved by the issuer; freezes and clawbacks are respected, detected by `sync()`, and pause new lending.
- **Safe to hand to an agent.** A drawer key can only draw within a limit, only to payees the holder approved; new payees wait 24 hours, or need a post-quantum guardian signature.
- **Proof you can re-run.** 118 tests including a randomised invariant fuzzer, 38 testnet checks in one command, and contracts built and attested by GitHub Actions, byte-for-byte the code running on testnet.

## How it compares

| | Afterhours | Selling the shares | A liquidating lending pool | Issuer instant redemption |
|---|---|---|---|---|
| Works at 3am on a Sunday | Yes | Only if there's a buyer | Yes | Only if offered, while cash lasts |
| You keep your shares and their yield | Yes | No | Yes | No |
| No forced sale | Yes: redeems only what is owed | Not applicable | No | Yes |
| Capacity guaranteed before the weekend | Yes, with a standby line | No | No | No |
| Issuer keeps freeze and clawback | Yes, and the pool detects them | Depends on the venue | Usually breaks it | Yes |
| Safe to give an AI agent | Payee allowlist, delay, PQ guardian | No | No | No |
| Cost | 4% APR per second, 0.5% haircut | Spread both ways | Interest plus liquidation risk | Usually free |
| Status | **Testnet prototype, unaudited** | Live | Live | Live for some funds |

## Use cases

| Use | Who | Status |
|---|---|---|
| **Weekend cash without selling:** pledge fund shares, get USDC, repay Monday | Trading desks, crypto treasuries | **Live** on testnet |
| **Guaranteed capacity:** a standby line reserved before the weekend, drawn in seconds | Desks with margin exposure | **Live** on testnet |
| **An agent with a budget:** a drawer key limited to a line and approved payees | Owners of AI agents | **Live** on testnet (MCP server and CLI plugin) |
| **Short, dated USDC yield:** lend into one window, paid at its cutoff | USDC holders | **Live** on testnet |
| **Monitoring:** `solvency()` and a generated Monday Report | Risk desks, issuers | **Live** on the [website](https://phoenix-2203.github.io/afterhours/app/) |
| **Real BENJI, SWEEP or Spiko shares** | Fund holders | Plan: needs the issuer to approve the pool and its transfer agent to accept redemptions |

## When money moves

| Moment | What moves | Who signs |
|---|---|---|
| A lender deposits | USDC: lender → pool, for window units | Lender |
| Bridge | Fund shares: holder → pool; USDC: pool → payee | Holder |
| Standby line opens | Fund shares: holder → pool; commitment fee: holder → pool (20% to the first-loss reserve) | Holder |
| Draw | USDC: pool → an approved payee | Drawer key |
| Repay | USDC: payer → pool (excess refunded); fund shares: pool → holder, with dividends | Anyone may repay |
| Missed deadline (`mature`) | Fund shares: pool → transfer agent for (debt + fee) ÷ (NAV × 0.995); the rest → holder | Anyone may call; the pool authorizes its own transfer |
| Cutoff (`settle`) | USDC: transfer agent → pool; any excess → holder; a shortfall hits the reserve, then the window | Transfer agent, then anyone |
| A lender withdraws | USDC: pool → lender, after the cutoff, once every advance in the window is closed | Lender |

## How it uses Stellar

| Stellar feature | How Afterhours uses it | Where |
|---|---|---|
| **Regulated assets** (auth required, revocable, clawback) | The fund token on testnet has the same issuer flags as BENJI; holders and the pool must be approved; freezes and clawbacks are detected | [`scripts/deploy.sh`](scripts/deploy.sh), `fund_authorized`, `sync` in [`lib.rs`](contracts/afterhours/src/lib.rs) |
| **Stellar Asset Contract** | Every share and USDC movement goes through the SAC; the transfer agent is the fund SAC's admin (mint, clawback, set_authorized) | [`mock_transfer_agent`](contracts/mock_transfer_agent/src/lib.rs) |
| **Soroban auth** | The pool authorizes its own share transfer to the transfer agent (`authorize_as_current_contract`); every user-signed amount is fixed and the excess refunded, so it never drifts with the clock | `mature`, `repay`, `open_line` in [`lib.rs`](contracts/afterhours/src/lib.rs) |
| **ed25519 verification** | 2-of-3 signed NAV | [`nav_attestor`](contracts/nav_attestor/src/lib.rs) |
| **ML-DSA-65 verification** (Protocol 30, Bell) | Post-quantum line guardian; about 2.8M CPU instructions per check | `add_payee_pq` in [`lib.rs`](contracts/afterhours/src/lib.rs), [`scripts/pq/`](scripts/pq/) |
| **Stellar CLI plugins** | `stellar afterhours …`, also used by the MCP server | [`agent/stellar-afterhours`](agent/stellar-afterhours) |
| **Horizon** | Mainnet BENJI facts for the problem, live on the website | [`scripts/mainnet_proof.py`](scripts/mainnet_proof.py), [`web/assets/landing.js`](web/assets/landing.js) |
| **Soroban RPC** | Read-only simulation of `solvency()` and `config()` in the browser; transaction checks in `verify.sh` | [`web/assets/common.js`](web/assets/common.js), [`scripts/verify.sh`](scripts/verify.sh) |
| **Contract metadata** | `source_repo` embedded in each wasm by the release workflow | [`.github/workflows/release.yml`](.github/workflows/release.yml) |

## Live on testnet

Built from release [v0.1.0](https://github.com/phoenix-2203/afterhours/releases/tag/v0.1.0) by GitHub Actions with signed build provenance; the wasm running on testnet hashes to the release files.

| Contract | Address | wasm SHA-256 |
|---|---|---|
| Pool (`afterhours`) | [`CCXR2N…FJWD`](https://stellar.expert/explorer/testnet/contract/CCXR2NZRPLXGM6YLEZ4MMNZJQAEE3ZMI2LEHTBSFE3DPLYOGPC72FJWD) | `78c6ebbeb92573e3…` |
| NAV attestor | [`CBJIVD…ACJB`](https://stellar.expert/explorer/testnet/contract/CBJIVDI5BBOG3QWT6A4JBOLGLMIC4JR5KATO3XWZOWYIHZFK3QSZACJB) | `cab06c0bb5f16f8e…` |
| Mock transfer agent | [`CACUNU…PF6V`](https://stellar.expert/explorer/testnet/contract/CACUNURJPTJORBFBWY36KO4RCTIGSQIKCFJE2JZFPSZSQ5M7CSA6PF6V) | `f7e8a755a700dc6a…` |
| TMMF, mock gated fund token (SAC) | [`CACFXP…WUDH`](https://stellar.expert/explorer/testnet/contract/CACFXPYTHU4G6QVRRNHKTNW24HZ33EKDPAQSWTZRI7GMR2ZBF6BIWUDH) | Stellar Asset Contract |
| TUSDC, mock USDC (SAC) | [`CDUDVW…GGZD`](https://stellar.expert/explorer/testnet/contract/CDUDVWKGBSWGXCOC34WBJHJMIVBNCSCVG6UY4EDVAVSXD7ORKT5VGGZD) | Stellar Asset Contract |

All addresses: [`deployments/testnet.json`](deployments/testnet.json). Check a file: `gh attestation verify afterhours_v0.1.0.wasm -R phoenix-2203/afterhours`.

## Hackathon requirements

- Open-source repository with full source and this README: what it does, who it's for, how to run it ✓
- Unfinished or mocked parts stated: [Trust model and limits](#trust-model-and-limits) and [What is mocked](CLAIMS.md#what-is-mocked) ✓
- Runs on Stellar: contracts on testnet with addresses and transaction hashes above ✓
- Clear run instructions: [How to run](#how-to-run) and [AGENTS.md](AGENTS.md) (environment variables, no secrets) ✓
- Live link: [https://phoenix-2203.github.io/afterhours/](https://phoenix-2203.github.io/afterhours/) ✓
- Only work done during the hackathon: the repository's first commit is from 14 December 2026, after submissions opened ✓
- Demo video (optional): [link to add]

## Screens

Every number on the site is read live: BENJI from Horizon, the pool by simulating its own views against testnet RPC. Nothing is typed by hand.

| Landing (light) | Landing (dark) |
|---|---|
| ![Landing page in light mode with the live BENJI meter](docs/screens/landing-light.png) | ![The same landing page in dark mode](docs/screens/landing-dark.png) |
| **Weekend calculator:** both endings, the contract's formulas | **Replay of the real testnet run**, every step linked |
| ![Calculator: 250,000 USDC for 62 hours, 300,000 shares pledged; repay $250,070.78 or the fund redeems 251,328 shares and 48,672 come back](docs/screens/calculator.png) | ![Receipt listing 13 real testnet steps with transaction links and a LENDERS PAID stamp](docs/screens/replay.png) |
| **Live pool,** read from `solvency()` | **Monday Report,** generated from the contract |
| ![Live pool page: USDC held, owed, shares held and booked, signed NAV, live windows and collateral coverage](docs/screens/pool.png) | ![Monday Report: all clear, holdings against what is owed, share books match, NAV age](docs/screens/monday-report.png) |
| **Issuer view** | **On a phone** |
| ![Issuer view: pool approved, books vs balance, clawback detection, holders, and issuer control commands](docs/screens/issuer.png) | <img src="docs/screens/landing-phone-dark.png" alt="Landing page on a phone in dark mode" width="300"> |

Brand kit (marks, outlined wordmarks, icons, covers): [`docs/brand/`](docs/brand/).

## What has been verified

| Check | Where | Result |
|---|---|---|
| Pool: windows, bridge, lines, fees, repay, mature, settle, dividends, freeze, clawback, pause, solvency, post-quantum guardian, signed-amount drift | [`contracts/afterhours/src/test.rs`](contracts/afterhours/src/test.rs) | 77 pass |
| Randomised invariant fuzzer: after every random step, share books never exceed the real balance, the pool never holds less USDC than it owes, every window with debt is at least 100% collateralised; at the end every lender is repaid | [`test/fuzz.rs`](contracts/afterhours/src/test/fuzz.rs) | 12 seeds in CI; a 150-seed run covered 1,420 advances, 748 lines and 1,167 defaults with no violation |
| NAV attestor: thresholds, replay, ordering, staleness, cross-contract and cross-asset signatures | [`contracts/nav_attestor/src/test.rs`](contracts/nav_attestor/src/test.rs) | 21 pass |
| Mock transfer agent: approvals, freeze, clawback, dividends, calendar with weekend skip, late and underfunded settlement | [`contracts/mock_transfer_agent/src/test.rs`](contracts/mock_transfer_agent/src/test.rs) | 20 pass |
| Every recorded testnet transaction succeeded, and every designed rejection was refused | `./scripts/verify.sh` | 38 of 38 |
| The wasm on testnet is the attested release build | `stellar contract fetch` + `sha256sum` against [SHA256SUMS](deployments/wasm-v0.1.0/SHA256SUMS) | match |
| Format, lint (clippy, warnings as errors), tests and wasm build on every push | [CI](.github/workflows/ci.yml) | green |

Three bugs were found by this testing and fixed, each with a regression test: a signed amount that drifted with the clock (found on testnet), a minimum fee a borrower could dodge, and dividends not booked before shares moved (found by the fuzzer).

## Trust model and limits

- **No admin access to money.** The pool admin can only pause new deposits, advances and lines. Repay, mature, settle, withdraw and claims always work. All parameters are fixed at deployment and there is no upgrade function.
- **Prices need 2 of 3 signers,** bound to this attestor, this asset, a time and a sequence number. No DEX prices are used anywhere.
- **The issuer keeps its legal controls.** It can freeze the pool or claw back shares; `sync()` detects either and pauses new lending.
- **Agents are fenced.** A drawer key can't add payees, exceed its limit or draw after the line expires.

**Honest limits:**
- **Not audited; testnet only.** Test assets only. See [RISK.md](RISK.md) for the mapping to the SDF's DeFi security standards.
- **Mocked on testnet:** the fund token (TMMF), USDC (TUSDC), the transfer agent and the NAV signers. The organizers confirmed clearly labelled mocks are acceptable. Real funds need the issuer to approve the pool and its transfer agent to accept the pool's redemptions.
- **Demo windows are 10 minutes,** so demo fees are tiny. Production would use daily cutoffs and weekend windows of about 72 hours.
- **Someone has to call `mature`** before a cutoff; if nobody does, the redemption settles one cutoff later and lenders wait longer (fees keep running).
- **A NAV drop beyond the 0.5% haircut** between maturity and settlement is a real loss: the reserve takes it first, then that window's lenders.

## Architecture

```
web/ (static site) ──► Horizon (mainnet BENJI)        agent/ (CLI plugin, MCP server)
        │                                                   │
        └──► Soroban RPC: simulate solvency(), config() ◄───┘  (signing via Stellar CLI keystore)
                                │
        afterhours (pool) ──price──► nav_attestor (2-of-3 ed25519)
              │  └── shares, USDC ──► Stellar Asset Contracts (TMMF: auth required, revocable, clawback; TUSDC)
              └── redemptions ──► mock_transfer_agent (fund SAC admin; settles at its cutoff)
```

| Folder | What it is |
|---|---|
| `contracts/` | The three Soroban contracts (soroban-sdk 30) |
| `crates/interfaces/` | Shared types and cross-contract clients |
| `agent/` | Stellar CLI plugin, MCP server and their shared Python core |
| `scripts/` | Deploy, NAV signing, the testnet stories, verify, mainnet proof, claims, site build |
| `deployments/` | Testnet addresses, recorded runs, mainnet snapshot, release hashes |
| `web/` | The website (published by [`pages.yml`](.github/workflows/pages.yml)) |
| `docs/` | Brand kit and screenshots |

## How to run

Prerequisites: Rust stable with the `wasm32v1-none` target, Stellar CLI 30.x (soroban-sdk 30 builds only through it), Python 3 with `pip install -r agent/requirements.txt`, and Node 20+ for the guardian signer.

```bash
# Test and build
cargo test --workspace
stellar contract build

# Re-check every claim (read-only, no keys)
./scripts/verify.sh

# Your own testnet deployment (friendbot-funded accounts, mock assets), then the stories
./scripts/deploy.sh                 # or RELEASE=v0.1.0 ./scripts/deploy.sh for the attested build
./scripts/demo.sh                   # bridge, line, dividend, repay, missed deadline, settlement (15-20 min)
./scripts/agent_demo.py             # an MCP client draws from a standby line
./scripts/pq_demo.py                # post-quantum guardian (runs npm install in scripts/pq)

# Agent tools
export PATH="$PWD/agent:$PATH"; stellar afterhours status
python3 agent/mcp_server.py         # MCP over stdio; set AFTERHOURS_DRAWER to a CLI key alias

# The website locally
./scripts/build_web.sh && python3 -m http.server -d web 8000
```

Environment variables and more: [AGENTS.md](AGENTS.md).

## Roadmap

All of this is plan, not built:

- **A real fund:** ask an issuer (BENJI, SWEEP or Spiko on Stellar) to approve a pool wallet and accept its redemptions, starting with a small allowlisted lender group.
- **Several NAV sources:** add an oracle feed beside the signed NAV and take the median.
- **A keeper:** call `mature` and `settle` automatically so no window waits for a person.
- **A lender view on the website:** deposit into a window with a wallet, and see what each window earned.

## Team

| Member | Role |
|---|---|
| ph0enix ([@phoenix-2203](https://github.com/phoenix-2203)) | Solo builder: contracts, agent tools, website, testnet runs, submission |

Built with Claude as a coding assistant.

## Licence

[MIT](LICENSE), © 2026 ph0enix.
