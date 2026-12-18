<p><img src="docs/brand/wordmark-light.svg" alt="Afterhours" width="320"></p>

![Stellar testnet](https://img.shields.io/badge/Stellar-testnet%20live-E8710A)
![Tests](https://img.shields.io/badge/tests-129%20passing-success)
![On-chain checks](https://img.shields.io/badge/on--chain%20checks-45%2F45-success)
![Release](https://img.shields.io/badge/attested%20build-v0.1.2-15161C)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

**Cash at any hour against tokenized money-market fund shares on Stellar, without selling them and without liquidation.**

Tokenized funds such as BENJI trade on Stellar around the clock, but turning shares into cash waits for the fund's next business-day cutoff. Afterhours lets an approved holder pledge fund shares and get USDC in seconds, on a Sunday at 3am if need be, while the shares keep earning. Repay by the deadline and every share comes back with its dividends. Miss it, and the pool asks the fund's own transfer agent to redeem only what is owed, timed to settle at the same cutoff the lenders' money is due; every other share goes back to the holder. Lenders commit USDC to one window at a time and are paid at its cutoff.

- **Try it from your own wallet (testnet, about 5 minutes plus a 10-minute window):** [Try it](https://phoenix-2203.github.io/afterhours/app/#try) with the Varial wallet (formerly Freighter). A test faucet approves your wallet as a fund holder and sends test shares and test USDC; then you lend into the coming window, open a standby line against your shares, draw, repay, get every share back, and withdraw as the lender after the cutoff. Every step shows what you'll sign and the fee first
- **See it live (no wallet, about 2 minutes):** [https://phoenix-2203.github.io/afterhours/](https://phoenix-2203.github.io/afterhours/): a live mainnet BENJI meter, a weekend calculator, a replay of the real testnet run, and the [live pool](https://phoenix-2203.github.io/afterhours/app/) read straight from the contract
- **Check every claim in one command** (read-only, no keys; about a minute once the contracts have compiled): `./scripts/verify.sh` reruns 129 tests, then confirms all 45 recorded testnet transactions on public RPC
- **Run the whole story yourself on testnet** (15 to 20 minutes, it waits for real 10-minute windows): `./scripts/deploy.sh && ./scripts/demo.sh`
- **Every claim, its test and its transaction:** [CLAIMS.md](CLAIMS.md)
- **Demo video:** [link to add]

Built for **Stellar Hacks: Full Orbit** (Stellar Development Foundation, DoraHacks, December 2026).

![The Afterhours landing page: "Cash after hours. Without selling a share." above a live quote card for borrowing USDC against fund shares until Monday](docs/screens/landing-light.png)

*The landing page. The quote card uses the contract's own formulas; below it, BENJI's holders, supply and contract holdings are read live from Stellar Horizon, and the weekend count comes from [`scripts/mainnet_proof.py`](scripts/mainnet_proof.py).*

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

1. **A lender commits 10,000 TUSDC** to the window: [`e89ffc4e…`](https://stellar.expert/explorer/testnet/tx/e89ffc4e2bc821a8b2d04b4a7182874cadbd575690129cee488b8b3c620e3c22)
2. **Bridge:** a holder pledges 1,000 TMMF and gets 500 TUSDC at once: [`b0bd34b2…`](https://stellar.expert/explorer/testnet/tx/b0bd34b26e02fb18c817651f7b5dbaaf471e0d27e2ad3be5ef5692845b2dd571)
3. **Standby line:** 1,500 TMMF pledged, 600 TUSDC reserved, a separate drawer key named: [`a01af666…`](https://stellar.expert/explorer/testnet/tx/a01af666a66d0f2714c34f175d68194b192675dc97b3f254d666e6025ae07c4d)
4. **The drawer (an agent key) draws 400 TUSDC** to the approved payee: [`3659e461…`](https://stellar.expert/explorer/testnet/tx/3659e46191021299913db1cd1a5ed3c80cdf09fd0faaf6d8bacf16772c89d95c)
5. **It tries to pay an address the holder never approved,** and the contract refuses: `Error(Contract, #26)`
6. **A weekend dividend** lands on the pool as new shares: [`0cce7cbe…`](https://stellar.expert/explorer/testnet/tx/0cce7cbe5f447bbb132ec167d0dbb7f85bd55d41732025293566d82b03b8b6cd), and the pool books it: [`ca32c5ef…`](https://stellar.expert/explorer/testnet/tx/ca32c5ef1d0d84c6cd2412ca36369be73f2721234024fd7aafef529d1ab46d28)
7. **The bridge is repaid;** every share comes back, dividend included: [`dda8b5b3…`](https://stellar.expert/explorer/testnet/tx/dda8b5b3142ad331e03e44be4c63d5da85dd0aba4f1635cab7adddbae8834578)
8. **The line misses its deadline.** The pool files a redemption for only what is owed and returns the rest: [`c8d2e5e6…`](https://stellar.expert/explorer/testnet/tx/c8d2e5e6ff27ce2e12d4eca52edc00b871b7cd21fadb6982b1572829e0e07e9e) (owed 400.0018 TUSDC, redeemed 402.01 of about 1,501 TMMF)
9. **At the cutoff the transfer agent pays,** [`c6ffd1ac…`](https://stellar.expert/explorer/testnet/tx/c6ffd1ac1a957915f95ca0f70aee282f45aad448beedbda5d0030c33e25b04f5), **the pool collects and refunds the holder's buffer,** [`766fa962…`](https://stellar.expert/explorer/testnet/tx/766fa9629da79c8138001a856bed4ea23bfc71ea7d2e1420ef8c5082bcbe3339)
10. **The lender withdraws principal plus fees:** [`734b6798…`](https://stellar.expert/explorer/testnet/tx/734b67987c02fbf87b5190465e1b6c25e02ff82b732d371cdc9ad5724a30b487)

**An AI agent, over MCP** ([`deployments/testnet.agent.json`](deployments/testnet.agent.json)): it draws 250 TUSDC from a standby line ([`10d145f6…`](https://stellar.expert/explorer/testnet/tx/10d145f6ebc6aec5b0dfd5c2c0eb358f22d3169b4699a2e50b521d43a296df70)), is refused when it tries an unapproved payee (`rejected by contract: PayeeNotAllowed (#26)`), and repays with a buffer that the pool refunds ([`f90db645…`](https://stellar.expert/explorer/testnet/tx/f90db6458a4188297d7230dec28cc532aabd190bae1cccd3722ea7e35d103499)).

**A post-quantum guardian** ([`deployments/testnet.pq.json`](deployments/testnet.pq.json)): the holder attaches an ML-DSA-65 key ([`dfe5432f…`](https://stellar.expert/explorer/testnet/tx/dfe5432f6400dc60a4faaf4a13bf3c0bee1d12ec51c0892e4c8881838ea28604)); their own classical key is then refused (`rejected by contract: GuardianRequired (#32)`); a tampered signature is refused by the host; a guardian-signed payee is added by another account ([`6d3c2bee…`](https://stellar.expert/explorer/testnet/tx/6d3c2beea6f48232645cfc631f8beb36643993b6d01c8822aa88aa7f7b790fda)) and paid at once ([`26374aad…`](https://stellar.expert/explorer/testnet/tx/26374aad8506b2227f4f84f47738af768d7dd3210f75ed0abdd92d56f806df8b)).

## What makes Afterhours different

- **No liquidation, ever.** An unpaid advance is closed by redeeming only (debt + fee) worth of shares through the fund's own transfer agent, at the price the fund pays. Nothing is sold to a market.
- **Duration matched by design.** Lenders commit to a window that ends at a fund cutoff, and every advance in it matures just before that cutoff, so a missed repayment settles on the same day the lenders' money is due.
- **The issuer stays in control.** Holders and the pool itself must be approved by the issuer; freezes and clawbacks are respected, detected by `sync()`, and pause new lending.
- **Safe to hand to an agent.** A drawer key can only draw within a limit, only to payees the holder approved; new payees wait 24 hours, or need a post-quantum guardian signature.
- **Proof you can re-run.** 129 tests including two randomised fuzzers (one with a hostile issuer and oracle), 45 testnet checks in one command, and contracts built and attested by GitHub Actions, byte-for-byte the code running on testnet.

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

Built from release [v0.1.2](https://github.com/phoenix-2203/afterhours/releases/tag/v0.1.2) by GitHub Actions with signed build provenance; the wasm running on testnet hashes to the release files.

| Contract | Address | wasm SHA-256 |
|---|---|---|
| Pool (`afterhours`) | [`CC2PJQ…SUV4`](https://stellar.expert/explorer/testnet/contract/CC2PJQEVT4QDNKD5A2U7TLKPGJFMMNKKGKY7BQJWG4SY5LUFIZ45SUV4) | `15b3b38da3d2c552…` |
| NAV attestor | [`CBDWBL…3HRV`](https://stellar.expert/explorer/testnet/contract/CBDWBLDKYEWIPYF2FXWJ3HNP7GGX6R2BHDF7UCLL4WOXZV3ZQPSE3HRV) | `cab06c0bb5f16f8e…` |
| Mock transfer agent | [`CBOQZ2…P7CQ`](https://stellar.expert/explorer/testnet/contract/CBOQZ2MMSUWVKMULYX5GHI4EU7PGUPLAX3KDU3CD56TB5RPYYNG5P7CQ) | `0b432a5e61c4d1a8…` |
| TMMF, mock gated fund token (SAC) | [`CAFWH5…AF56`](https://stellar.expert/explorer/testnet/contract/CAFWH54NXP4Z2KB3LGDHIARNJANESPQH7HB2L635BTSXAAJ5P44AAF56) | Stellar Asset Contract |
| TUSDC, mock USDC (SAC) | [`CDIKQX…2GRG`](https://stellar.expert/explorer/testnet/contract/CDIKQX6FQJIRHP2WFGCNORQYBSEUH4XPXJT6WNIO4L3RNV2SX35C2GRG) | Stellar Asset Contract |

All addresses: [`deployments/testnet.json`](deployments/testnet.json). Check a file: `gh attestation verify afterhours_v0.1.2.wasm -R phoenix-2203/afterhours`.

## Hackathon requirements

- Open-source repository with full source and this README: what it does, who it's for, how to run it ✓
- Unfinished or mocked parts stated: [Trust model and limits](#trust-model-and-limits) and [What is mocked](CLAIMS.md#what-is-mocked) ✓
- Runs on Stellar: contracts on testnet with addresses and transaction hashes above ✓
- Clear run instructions: [How to run](#how-to-run) and [AGENTS.md](AGENTS.md) (environment variables, no secrets) ✓
- Live link: [https://phoenix-2203.github.io/afterhours/](https://phoenix-2203.github.io/afterhours/), with a [Try it](https://phoenix-2203.github.io/afterhours/app/#try) page where judges sign real testnet transactions from their own wallet ✓
- Only work done during the hackathon: the repository's first commit is from 14 December 2026, after submissions opened ✓
- Demo video (optional): [link to add]

## Screens

Every number on the site is read live: BENJI from Horizon, the pool by simulating its own views against testnet RPC. Nothing is typed by hand.

**Try it from your own wallet.** Before the wallet opens, each step shows what will be signed and the network fee:

![Try it page in dark mode: setup and lending done, step 5 open with the review of what signing does (pledge 1,000 TMMF, reserve 250 TUSDC, commitment fee) and the network fee before the wallet opens; on the right, test balances, a live countdown to the window cutoff, and a plain-language explainer](docs/screens/try-it.png)

| Landing (light) | Landing (dark) |
|---|---|
| ![Landing page in light mode](docs/screens/landing-light.png) | ![The same landing page in dark mode](docs/screens/landing-dark.png) |
| **Weekend calculator:** both endings, the contract's formulas | **Replay of the real testnet run**, every step linked |
| ![Calculator: 250,000 USDC for 62 hours, 300,000 shares pledged; repay $250,070.78 or the fund redeems 251,328 shares and 48,672 come back](docs/screens/calculator.png) | ![Receipt listing 13 real testnet steps with transaction links and a LENDERS PAID stamp](docs/screens/replay.png) |
| **Live pool,** read from `solvency()` | **Monday Report,** generated from the contract |
| ![Live pool page: USDC held, owed, shares held and booked, signed NAV, live windows and collateral coverage](docs/screens/pool.png) | ![Monday Report: all clear, holdings against what is owed, share books match, NAV age](docs/screens/monday-report.png) |
| **Issuer view** | **On a phone** |
| ![Issuer view: pool approved, books vs balance, clawback detection, holders, and issuer control commands](docs/screens/issuer.png) | <img src="docs/screens/landing-phone-dark.png" alt="Landing page on a phone in dark mode" width="300"> |

Brand kit (outlined wordmarks, icons, covers): [`docs/brand/`](docs/brand/).

## What has been verified

| Check | Where | Result |
|---|---|---|
| Pool: a fresh wallet lending, borrowing, repaying and withdrawing alone (the Try it path); windows, bridge, lines, fees, repay, mature, settle, dividends, freeze, clawback, pause, solvency, post-quantum guardian, signed-amount drift, price band, maturity without a price, total clawback | [`contracts/afterhours/src/test.rs`](contracts/afterhours/src/test.rs) | 84 pass |
| Randomised invariant fuzzer: after every random step, share books never exceed the real balance, the pool never holds less USDC than it owes, every window with debt is at least 100% collateralised; at the end every lender is repaid | [`test/fuzz.rs`](contracts/afterhours/src/test/fuzz.rs) | 12 seeds in CI; a 300-seed run covered 2,885 advances, 1,504 lines and 2,386 defaults with no violation |
| Hostile fuzzer: the same, plus issuer clawbacks and freezes, price swings of ±2%, silent signers and admin pauses; at the end every advance is closed and no lender is locked in | [`test/fuzz.rs`](contracts/afterhours/src/test/fuzz.rs) | 12 seeds in CI; a 300-seed run covered 732 advances and 536 defaults with no violation |
| Whole-repository audit: code checks, then docs against code (test counts, release, addresses, transaction hashes), the agent's error table against the contract, input validation, secrets, links, and the wasm on testnet against the release | [`scripts/audit.py`](scripts/audit.py) | run before every release |
| NAV attestor: thresholds, replay, ordering, staleness, cross-contract and cross-asset signatures | [`contracts/nav_attestor/src/test.rs`](contracts/nav_attestor/src/test.rs) | 21 pass |
| Mock transfer agent: approvals, freeze, clawback, dividends, calendar with weekend skip, late and underfunded settlement, and the testnet faucet (once per wallet per day, signed by the wallet itself, never unfreezes a frozen wallet) | [`contracts/mock_transfer_agent/src/test.rs`](contracts/mock_transfer_agent/src/test.rs) | 24 pass |
| Every recorded testnet transaction succeeded, and every designed rejection was refused | `./scripts/verify.sh` | 45 of 45 |
| The wasm on testnet is the attested release build | `stellar contract fetch` + `sha256sum` against [SHA256SUMS](deployments/wasm-v0.1.2/SHA256SUMS) | match |
| The Try it page, end to end on testnet: connect, Friendbot, trustlines, faucet, lend, open a line, draw, repay (all shares back), withdraw after the cutoff | the real page driven by Playwright, with a throwaway testnet key standing in for the wallet extension | 8 of 8 steps, 7 signed transactions, no script errors (the only console message is the expected 404 while it checks whether the new account exists yet); recorded in [`deployments/testnet.try.json`](deployments/testnet.try.json) |
| Format, lint (clippy, warnings as errors), tests and wasm build on every push | [CI](.github/workflows/ci.yml) | green |

Eight problems were found by this testing and fixed, each with a regression test that failed first:

- During the build: a signed amount that drifted with the clock (found on testnet), a minimum fee a borrower could dodge, and dividends not booked before shares moved (found by the fuzzer).
- In a later audit (fixed in the second release): a clawback of every pledged share could lock a window's lenders in forever; maturity depended on a fresh price, so silent signers could do the same; a payee proposed before a guardian was attached could still become active; there was no price ceiling, so a compromised signer majority could inflate collateral; and shares kept for a frozen holder dodged clawbacks and missed dividends. The audit also hardened the agent's inputs (amounts, addresses, and arguments that could be read as flags).

## Trust model and limits

- **No admin access to money.** The pool admin can only pause new deposits, advances and lines. Repay, mature, settle, withdraw and claims always work. All parameters are fixed at deployment and there is no upgrade function.
- **Prices need 2 of 3 signers,** bound to this attestor, this asset, a time and a sequence number. No DEX prices are used anywhere.
- **The issuer keeps its legal controls.** It can freeze the pool or claw back shares; `sync()` detects either and pauses new lending.
- **Agents are fenced.** A drawer key can't add payees, exceed its limit or draw after the line expires.
- **Prices must stay in a band** ($0.995 to $1.05 for a $1 money-market fund) to back new lending, and maturity never waits for a price: without one, the whole pledge is redeemed and the excess refunded in USDC.

**Honest limits:**
- **Not audited; testnet only.** Test assets only. See [RISK.md](RISK.md) for the mapping to the SDF's DeFi security standards.
- **Mocked on testnet:** the fund token (TMMF), USDC (TUSDC), the transfer agent and the NAV signers. The organizers confirmed clearly labelled mocks are acceptable. Real funds need the issuer to approve the pool and its transfer agent to accept the pool's redemptions.
- **Demo windows are 10 minutes,** so demo fees are tiny. Production would use daily cutoffs and weekend windows of about 72 hours.
- **Someone has to call `mature`** before a cutoff; if nobody does, the redemption settles one cutoff later and lenders wait longer (fees keep running).
- **A NAV drop beyond the 0.5% haircut** between maturity and settlement is a real loss: the reserve takes it first, then that window's lenders.
- **A pause also stops draws on standby lines,** so a line's guaranteed capacity holds only while the pool isn't paused.
- **The testnet price is a fixed 1.0000000, re-signed twice a day** by a GitHub Actions job ([`nav-keeper.yml`](.github/workflows/nav-keeper.yml), [`scripts/nav_keeper.py`](scripts/nav_keeper.py)) holding the testnet signer keys as a repository secret. If it ever lapses, new lending shows "Needs a fresh price": that is the contract refusing to lend on a stale price, as designed. A real deployment would take the price from the fund's transfer agent, signed by independent attestors.
- **The Try it page uses a testnet faucet** in the mock transfer agent: it approves any wallet that asks, once, and sends 1,000 test shares and 2,000 test USDC a day. A real fund's issuer approves holders after KYC, and nothing hands out shares. On the page you lend and borrow in the same window yourself, so no other lender needs to be online; windows are 10 minutes, so you have up to about 8 minutes to finish borrowing in the window you lent into.
- **Varial (formerly Freighter) only,** for now, on the Try it page. Any wallet works from a terminal with the Stellar CLI.
- **Stellar testnet resets a few times a year** (none are left in 2026). `deploy.sh` and `demo.sh` rebuild everything in about 20 minutes.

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
./scripts/deploy.sh                 # or RELEASE=v0.1.2 ./scripts/deploy.sh for the attested build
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
