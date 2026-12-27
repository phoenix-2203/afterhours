<img src="docs/brand/app-icon-512.png" alt="afterhours logo: the name stacked, after over hours, on an ink tile" width="128">

**Borrow USDC at any hour against tokenized money-market fund shares on Stellar. You keep the shares, and nothing is ever liquidated.**

[![The Try it page on Stellar testnet: a review of "Draw 250.00 TUSDC from line #8" listing what signing does and the network fee, before the wallet opens](docs/screens/try-draw.png)](https://phoenix-2203.github.io/afterhours/app/#try)

**Try it in five minutes, no wallet needed:** open [the Try it page](https://phoenix-2203.github.io/afterhours/app/#try) and press **Try it without a wallet**. It makes a throwaway testnet key that stays in that browser tab. Or connect the Varial wallet (formerly Freighter) on testnet. A test faucet approves you and gives you fund shares and test USDC; then you lend, open a standby line against your shares, draw, repay and get every share back. Each step shows what you'll sign, and the fee, before anything is signed.

| | |
|---|---|
| **Live** | [Site](https://phoenix-2203.github.io/afterhours/) · [Try it, no wallet needed](https://phoenix-2203.github.io/afterhours/app/#try) · [Live pool](https://phoenix-2203.github.io/afterhours/app/), read from the contract · Mirror on Vercel: [afterhoursfinance.vercel.app](https://afterhoursfinance.vercel.app/) |
| **Network** | Stellar testnet, release [v0.1.2](https://github.com/phoenix-2203/afterhours/releases/tag/v0.1.2), built and attested by GitHub Actions |
| **Proof** | 129 tests · 45 of 45 testnet transactions checked by one read-only command, `./scripts/verify.sh` · every claim mapped to its test and transaction in [CLAIMS.md](CLAIMS.md) |
| **Demo video** | [Watch on YouTube](https://youtu.be/233KyTj-8So) (2:33) |
| **Built for** | Stellar Hacks: Full Orbit (Stellar Development Foundation, DoraHacks, December 2026) |
| **Builder** | ph0enix ([@phoenix-2203](https://github.com/phoenix-2203)), solo |

Jump to: [Problem](#the-problem) · [One line's life](#one-standby-lines-life) · [Your own wallet](#a-real-run-from-a-browser-wallet) · [Why Stellar](#what-only-stellar-makes-possible) · [Compare](#how-it-compares) · [Contracts](#contracts-on-testnet) · [Verified](#what-has-been-verified) · [Limits](#trust-model-and-honest-limits) · [Agents](#for-ai-agents) · [Run it](#run-it) · [Roadmap](#roadmap)

## The problem

Tokenized fund shares move on Stellar every day of the week, but turning them into cash waits for the fund's next business-day cutoff.

- **BENJI**, the largest tokenized fund on Stellar, is held by **1,417 wallets** the issuer has approved, and **0 BENJI sits in any smart contract** ([`mainnet-proof.json`](deployments/mainnet-proof.json), read from Stellar Horizon on 27 December 2026 by [`scripts/mainnet_proof.py`](scripts/mainnet_proof.py)).
- Over the weekend of 19 December 2026 the issuer made **2,034 payments (231,514 BENJI) to 1,017 holders**. None of it could become cash before Monday. (Reading those payments as dividends paid in new shares is our inference.)
- Other lending markets exist on Stellar, but none of their contracts holds any BENJI. The shares are permissioned: the issuer can freeze and claw back, and an ordinary lending pool liquidates by selling to anyone.
- So a holder who needs dollars on a Saturday sells yield-bearing shares and buys them back later, or waits.

Tokenized funds and treasuries on Stellar passed $5 billion during 2026 ([Full Orbit brief](https://dorahacks.io/hackathon/stellar-hacks-full-orbit/detail)). Afterhours makes those shares useful outside business hours.

## One standby line's life

A holder reserves cash before the weekend, an agent draws it on Saturday, and Monday ends one of two ways. Every arrow is a contract call; the testnet run of each step is linked [below](#a-real-run-from-a-browser-wallet).

```mermaid
sequenceDiagram
    autonumber
    participant L as Lender
    participant P as Pool (afterhours)
    participant H as Holder
    participant D as Drawer key (person or AI agent)
    participant T as Fund transfer agent
    L->>P: deposit USDC into the window ending at Monday's cutoff
    H->>P: open_line: pledge fund shares, reserve USDC, pay a small commitment fee
    Note over P: lenders earn the fee while the money waits
    D->>P: draw (Saturday, 03:00)
    P->>H: USDC in seconds, only to payees the holder approved
    alt repaid before the deadline
        H->>P: repay
        P->>H: every share back, dividends included
    else deadline missed
        P->>T: mature: redeem only (debt + fee) worth of shares, at Monday's cutoff
        P->>H: every other share back
        T->>P: settle: USDC at the cutoff, any excess refunded to the holder
    end
    P->>L: withdraw after the cutoff: principal plus fees
```

The window ends at the fund's own cutoff, and every loan in it is due just before that cutoff. So a missed repayment is settled by the fund on the same day the lenders' money is due, at the price the fund pays. Nothing is sold to a market.

## A real run from a browser wallet

The [Try it page](https://phoenix-2203.github.io/afterhours/app/#try), driven end to end on testnet with a throwaway key standing in for the wallet extension ([`deployments/testnet.try.json`](deployments/testnet.try.json), wallet [`GAUFMD…GOEX`](https://stellar.expert/explorer/testnet/account/GAUFMDBTNZPD2355UFVTGA675YTSVSY6RXL5EVUWNVI3HD4O3Y4IGOEX)):

| Step | Transaction |
|---|---|
| Add trustlines for the test assets | [`07be828f…`](https://stellar.expert/explorer/testnet/tx/07be828f5bf08ea3d5a4ac5e71dc2e6a95e79744d5cab2fa4b4c165065286673) |
| Faucet: approved as a holder, 1,000 TMMF and 2,000 TUSDC | [`8653665c…`](https://stellar.expert/explorer/testnet/tx/8653665ca3812f3a6712a071fa7bdc0d6ed783d00fda50adce7cfa786eca09d2) |
| Lend 1,000 TUSDC into the coming window | [`076c84ef…`](https://stellar.expert/explorer/testnet/tx/076c84efb25bef72025ee6012602ba54f6dac1b81f037a4c70751960d2326d65) |
| Open a 250 TUSDC standby line against the shares | [`011ce82f…`](https://stellar.expert/explorer/testnet/tx/011ce82f543e3c79335ad97fb28d59dc9e72c24115afed146c8d228a64f52457) |
| Draw 250 TUSDC | [`f63d2211…`](https://stellar.expert/explorer/testnet/tx/f63d22111778f3716c99a9fa693b2b0c6144129a945ebe382654a596993cf2a6) |
| Repay: every pledged share comes back | [`42fbd028…`](https://stellar.expert/explorer/testnet/tx/42fbd0282544c5b70c3aa59d89b17b3a346aee364134e6cbb9fea643df6ce17e) |
| Withdraw as the lender after the cutoff | [`b119478c…`](https://stellar.expert/explorer/testnet/tx/b119478cf52cf421edf16daf50a69e69c19e9c16bbcee35d6038e72d4ee29c94) |

The same steps also ran on 27 December 2026 through **Try it without a wallet**, with the page's own throwaway key ([`GCPTD6…JQBH`](https://stellar.expert/explorer/testnet/account/GCPTD6GI2GVMT4AFHJRHYO6AC4EODNQMLLY6GNWJU5RHNA6U7FECJQBH)).

On the page you play both sides, lender and borrower, so nobody else has to be online. The demo video shows a second run of the same page, recorded on Saturday 19 December 2026 at 01:31 UTC.

<details>
<summary><b>The full story on testnet</b>: bridge, standby line, agent draw, refused payee, dividend, missed deadline, settlement</summary>

Played against the attested release with 10-minute demo windows ([`deployments/testnet.demo.json`](deployments/testnet.demo.json)):

1. A lender commits 10,000 TUSDC to the window: [`e89ffc4e…`](https://stellar.expert/explorer/testnet/tx/e89ffc4e2bc821a8b2d04b4a7182874cadbd575690129cee488b8b3c620e3c22)
2. Bridge: a holder pledges 1,000 TMMF and gets 500 TUSDC at once: [`b0bd34b2…`](https://stellar.expert/explorer/testnet/tx/b0bd34b26e02fb18c817651f7b5dbaaf471e0d27e2ad3be5ef5692845b2dd571)
3. Standby line: 1,500 TMMF pledged, 600 TUSDC reserved, a separate drawer key named: [`a01af666…`](https://stellar.expert/explorer/testnet/tx/a01af666a66d0f2714c34f175d68194b192675dc97b3f254d666e6025ae07c4d)
4. The drawer key draws 400 TUSDC to the approved payee: [`3659e461…`](https://stellar.expert/explorer/testnet/tx/3659e46191021299913db1cd1a5ed3c80cdf09fd0faaf6d8bacf16772c89d95c)
5. It tries to pay an address the holder never approved, and the contract refuses: `Error(Contract, #26)`
6. A weekend dividend lands on the pool as new shares: [`0cce7cbe…`](https://stellar.expert/explorer/testnet/tx/0cce7cbe5f447bbb132ec167d0dbb7f85bd55d41732025293566d82b03b8b6cd), and the pool books it: [`ca32c5ef…`](https://stellar.expert/explorer/testnet/tx/ca32c5ef1d0d84c6cd2412ca36369be73f2721234024fd7aafef529d1ab46d28)
7. The bridge is repaid; every share comes back, dividend included: [`dda8b5b3…`](https://stellar.expert/explorer/testnet/tx/dda8b5b3142ad331e03e44be4c63d5da85dd0aba4f1635cab7adddbae8834578)
8. The line misses its deadline. The pool files a redemption for only what is owed and returns the rest: [`c8d2e5e6…`](https://stellar.expert/explorer/testnet/tx/c8d2e5e6ff27ce2e12d4eca52edc00b871b7cd21fadb6982b1572829e0e07e9e) (owed 400.0018 TUSDC, redeemed 402.01 of about 1,501 TMMF)
9. At the cutoff the transfer agent pays, [`c6ffd1ac…`](https://stellar.expert/explorer/testnet/tx/c6ffd1ac1a957915f95ca0f70aee282f45aad448beedbda5d0030c33e25b04f5), and the pool collects and refunds the holder's buffer: [`766fa962…`](https://stellar.expert/explorer/testnet/tx/766fa9629da79c8138001a856bed4ea23bfc71ea7d2e1420ef8c5082bcbe3339)
10. The lender withdraws principal plus fees: [`734b6798…`](https://stellar.expert/explorer/testnet/tx/734b67987c02fbf87b5190465e1b6c25e02ff82b732d371cdc9ad5724a30b487)

**An AI agent over MCP** ([`deployments/testnet.agent.json`](deployments/testnet.agent.json)) draws 250 TUSDC from a standby line ([`10d145f6…`](https://stellar.expert/explorer/testnet/tx/10d145f6ebc6aec5b0dfd5c2c0eb358f22d3169b4699a2e50b521d43a296df70)), is refused when it tries an unapproved payee (`PayeeNotAllowed (#26)`), and repays with a buffer the pool refunds ([`f90db645…`](https://stellar.expert/explorer/testnet/tx/f90db6458a4188297d7230dec28cc532aabd190bae1cccd3722ea7e35d103499)).

**A post-quantum guardian** ([`deployments/testnet.pq.json`](deployments/testnet.pq.json)): the holder attaches an ML-DSA-65 key ([`dfe5432f…`](https://stellar.expert/explorer/testnet/tx/dfe5432f6400dc60a4faaf4a13bf3c0bee1d12ec51c0892e4c8881838ea28604)); their own classical key is then refused (`GuardianRequired (#32)`); a tampered signature is refused by the host; a guardian-signed payee is added by another account ([`6d3c2bee…`](https://stellar.expert/explorer/testnet/tx/6d3c2beea6f48232645cfc631f8beb36643993b6d01c8822aa88aa7f7b790fda)) and paid at once ([`26374aad…`](https://stellar.expert/explorer/testnet/tx/26374aad8506b2227f4f84f47738af768d7dd3210f75ed0abdd92d56f806df8b)).

</details>

## What makes it different

- **No liquidation.** An unpaid loan is closed by redeeming only (debt + fee) worth of shares through the fund's own transfer agent. The rest go back to the holder.
- **Timed to the fund's calendar.** Lenders' money and every loan in a window come due at the same fund cutoff.
- **Capacity promised before the weekend.** A standby line reserves the cash on Friday; lenders are paid a commitment fee for holding it.
- **The issuer stays in charge.** The pool must be approved by the issuer like any holder; freezes and clawbacks are respected, detected by `sync()`, and pause new lending.
- **Safe to hand to an AI agent.** A drawer key can only draw within its limit, only to payees the holder approved. New payees wait 24 hours, or need a post-quantum guardian's signature.

## What only Stellar makes possible

| Stellar feature | What Afterhours does with it | Where |
|---|---|---|
| **Regulated assets** (auth required, revocable, clawback) | The test fund token carries the same issuer flags as BENJI. Holders and the pool must be approved, and the pool detects freezes and clawbacks | [`scripts/deploy.sh`](scripts/deploy.sh); `fund_authorized`, `sync` in [`lib.rs`](contracts/afterhours/src/lib.rs) |
| **Stellar Asset Contract** | Every share and USDC movement goes through the SAC; the transfer agent is the fund SAC's admin (mint, clawback, set_authorized) | [`mock_transfer_agent`](contracts/mock_transfer_agent/src/lib.rs) |
| **Soroban auth** | The pool authorizes its own share transfer to the transfer agent; every amount a user signs is fixed and the excess refunded, so nothing drifts with the clock | `mature`, `repay`, `open_line` in [`lib.rs`](contracts/afterhours/src/lib.rs) |
| **ed25519 in contracts** | The fund price is stored only when 2 of 3 signers agree, bound to this attestor, asset, time and sequence | [`nav_attestor`](contracts/nav_attestor/src/lib.rs) |
| **ML-DSA-65 (Protocol 30)** | Post-quantum guardian on a line; about 2.8M CPU instructions per check | `add_payee_pq` in [`lib.rs`](contracts/afterhours/src/lib.rs), [`scripts/pq/`](scripts/pq/) |
| **Stellar CLI plugins** | `stellar afterhours status / quote / line / draw / owed / repay` | [`agent/stellar-afterhours`](agent/stellar-afterhours) |
| **Wallets (Varial)** | The Try it page builds, simulates and explains each transaction before the wallet signs it | [`web/assets/wallet.js`](web/assets/wallet.js) |
| **Horizon and Soroban RPC** | Mainnet BENJI facts; the live pool, Monday Report and Issuer view simulate the contract's own views in the browser | [`web/assets/app.js`](web/assets/app.js), [`web/assets/common.js`](web/assets/common.js) |

It gives back: fund shares already issued on Stellar become usable collateral at any hour, without the issuer giving up any control.

## How it compares

| | Afterhours | Selling the shares | A liquidating lending pool | Issuer instant redemption |
|---|---|---|---|---|
| Works at 3am on a Sunday | Yes | Only if there's a buyer | Yes | Only if offered, while cash lasts |
| You keep your shares and their yield | Yes | No | Yes | No |
| No forced sale | Yes: redeems only what is owed | Not applicable | No | Yes |
| Capacity guaranteed before the weekend | Yes, with a standby line | No | No | No |
| Issuer keeps freeze and clawback | Yes, and the pool detects them | Depends on the venue | Usually breaks it | Yes |
| Safe to give an AI agent | Payee allowlist, delay, post-quantum guardian | No | No | No |
| Cost | 4% a year, per second; 0.5% haircut | Spread both ways | Interest plus liquidation risk | Usually free |
| Status | **Testnet prototype, unaudited** | Live | Live | Live for some funds |

## Who it's for

| Use | Who | Status |
|---|---|---|
| Weekend cash without selling: pledge fund shares, get USDC, repay Monday | Trading desks, crypto treasuries | **Live** on testnet |
| Guaranteed capacity: a standby line reserved before the weekend, drawn in seconds | Desks with margin exposure | **Live** on testnet |
| An agent with a budget: a drawer key limited to one line and approved payees | Owners of AI agents | **Live** on testnet (MCP server, CLI plugin) |
| Short, dated USDC yield: lend into one window, paid at its cutoff | USDC holders | **Live** on testnet |
| Monitoring: `solvency()`, a one-page Monday Report and an Issuer view | Risk desks, issuers | **Live** on the [app](https://phoenix-2203.github.io/afterhours/app/) |
| Real BENJI, SWEEP or Spiko shares | Fund holders | **Plan:** needs the issuer to approve the pool and its transfer agent to accept redemptions |

| Live pool, read from the contract | Issuer view |
|---|---|
| ![Live pool page in dark mode: solvency ring at 100%, lender money, pledged shares, signed fund price, a money-flow diagram and on-chain activity](docs/screens/pool.png) | ![Issuer view in dark mode: approve holders, freeze a wallet, claw back shares and redeem at the cutoff, each with what the pool does](docs/screens/issuer.png) |

<details>
<summary><b>When money moves</b></summary>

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

</details>

## Contracts on testnet

Built from release [v0.1.2](https://github.com/phoenix-2203/afterhours/releases/tag/v0.1.2) by GitHub Actions with signed build provenance. The wasm running on testnet hashes to the release files.

| Contract | Address | wasm SHA-256 |
|---|---|---|
| Pool (`afterhours`) | [`CC2PJQ…SUV4`](https://stellar.expert/explorer/testnet/contract/CC2PJQEVT4QDNKD5A2U7TLKPGJFMMNKKGKY7BQJWG4SY5LUFIZ45SUV4) | `15b3b38da3d2c552…` |
| NAV attestor | [`CBDWBL…3HRV`](https://stellar.expert/explorer/testnet/contract/CBDWBLDKYEWIPYF2FXWJ3HNP7GGX6R2BHDF7UCLL4WOXZV3ZQPSE3HRV) | `cab06c0bb5f16f8e…` |
| Mock transfer agent | [`CBOQZ2…P7CQ`](https://stellar.expert/explorer/testnet/contract/CBOQZ2MMSUWVKMULYX5GHI4EU7PGUPLAX3KDU3CD56TB5RPYYNG5P7CQ) | `0b432a5e61c4d1a8…` |
| TMMF, mock gated fund token (SAC) | [`CAFWH5…AF56`](https://stellar.expert/explorer/testnet/contract/CAFWH54NXP4Z2KB3LGDHIARNJANESPQH7HB2L635BTSXAAJ5P44AAF56) | Stellar Asset Contract |
| TUSDC, mock USDC (SAC) | [`CDIKQX…2GRG`](https://stellar.expert/explorer/testnet/contract/CDIKQX6FQJIRHP2WFGCNORQYBSEUH4XPXJT6WNIO4L3RNV2SX35C2GRG) | Stellar Asset Contract |

All addresses: [`deployments/testnet.json`](deployments/testnet.json). Check a release file: `gh attestation verify afterhours_v0.1.2.wasm -R phoenix-2203/afterhours`.

## What has been verified

| Check | Where | Result |
|---|---|---|
| Pool unit tests, including a fresh wallet lending, borrowing, repaying and withdrawing alone (the Try it path) | [`contracts/afterhours/src/test.rs`](contracts/afterhours/src/test.rs) | 84 pass |
| NAV attestor: thresholds, replay, ordering, staleness, cross-contract and cross-asset signatures | [`contracts/nav_attestor/src/test.rs`](contracts/nav_attestor/src/test.rs) | 21 pass |
| Mock transfer agent: approvals, freeze, clawback, dividends, calendar, settlement, and the faucet (once a day, signed by the wallet itself, never unfreezes a frozen wallet) | [`contracts/mock_transfer_agent/src/test.rs`](contracts/mock_transfer_agent/src/test.rs) | 24 pass |
| Every recorded testnet transaction succeeded, and every designed rejection was refused | `./scripts/verify.sh` | 45 of 45 |
| The wasm on testnet is the attested release build | `stellar contract fetch` + `sha256sum` against [SHA256SUMS](deployments/wasm-v0.1.2/SHA256SUMS) | match |
| Format, clippy with warnings as errors, tests and wasm build on every push | [CI](.github/workflows/ci.yml) | green |

<details>
<summary><b>Fuzzers, the whole-repo audit, and the eight bugs they found</b></summary>

| Check | Where | Result |
|---|---|---|
| Randomised invariant fuzzer: share books never exceed the real balance, the pool never holds less USDC than it owes, every window with debt is at least 100% collateralised; at the end every lender is repaid | [`test/fuzz.rs`](contracts/afterhours/src/test/fuzz.rs) | 12 seeds in CI; a 300-seed run covered 2,885 advances, 1,504 lines and 2,386 defaults with no violation |
| Hostile fuzzer: the same, plus issuer clawbacks and freezes, price swings of ±2%, silent signers and admin pauses | [`test/fuzz.rs`](contracts/afterhours/src/test/fuzz.rs) | 12 seeds in CI; a 300-seed run covered 732 advances and 536 defaults with no violation |
| Whole-repository audit: code checks, docs against code, the agent's error table against the contract, input validation, secrets, links, the wasm on testnet against the release | [`scripts/audit.py`](scripts/audit.py) | run before every release |
| The Try it page end to end: the real page driven by Playwright with a throwaway testnet key | [`deployments/testnet.try.json`](deployments/testnet.try.json) | 8 of 8 steps, 7 signed transactions, no script errors |

Each bug below got a regression test that failed first:

- During the build: a signed amount that drifted with the clock (found on testnet), a minimum fee a borrower could dodge, and dividends not booked before shares moved (found by the fuzzer).
- In a later audit, fixed in the second release: a clawback of every pledged share could lock a window's lenders in; maturity depended on a fresh price, so silent signers could do the same; a payee proposed before a guardian was attached could still become active; there was no price ceiling; and shares kept for a frozen holder dodged clawbacks and missed dividends. The audit also hardened the agent's inputs.

</details>

## Trust model and honest limits

- **No admin access to money.** The admin can only pause new deposits, advances and lines. Repay, mature, settle and withdraw always work. Parameters are fixed at deployment and there is no upgrade function.
- **Prices need 2 of 3 signers** and must sit in a band ($0.995 to $1.05 for a $1 fund) to back new lending. Maturity never waits for a price: without one, the whole pledge is redeemed and the excess refunded.
- **The issuer keeps its legal controls.** It can freeze the pool or claw back shares; `sync()` detects either and pauses new lending.

**What is mocked on testnet** (the organisers confirmed clearly labelled mocks are fine):

- The fund token (TMMF), USDC (TUSDC), the fund's transfer agent and the NAV signers.
- A **testnet faucet** in the mock transfer agent approves any wallet that asks and sends 1,000 test shares and 2,000 test USDC once a day. A real issuer approves holders after KYC.
- The testnet price is a fixed 1.0000000, re-signed twice a day by a GitHub Actions job ([`nav-keeper.yml`](.github/workflows/nav-keeper.yml)). If it lapses, the contract refuses new lending on a stale price, as designed.

**Other limits:**

- **Not audited; testnet only.** [RISK.md](RISK.md) maps the design to the SDF's DeFi security standards.
- **Demo windows are 10 minutes,** so demo fees are tiny. Production would use daily cutoffs and weekend windows of about 72 hours.
- **Someone has to call `mature`** before a cutoff; if nobody does, the redemption settles one cutoff later and lenders wait longer. That happened here: a loan left on 18 December stayed open until 27 December. A scheduled job now closes overdue loans on the testnet pool ([`overdue_keeper.py`](scripts/overdue_keeper.py), [transactions](CLAIMS.md#overdue-loans-on-the-live-pool)). It also acts as the mock transfer agent's back office, so it needs that testnet operator key. GitHub can start scheduled jobs late.
- **A price drop beyond the 0.5% haircut** between maturity and settlement is a real loss: the reserve takes it first, then that window's lenders.
- **A pause also stops draws on standby lines.**
- **Varial is the only wallet the Try it page connects to** for now. Without it, the page can use a throwaway testnet key, kept in that tab's session storage. Any wallet works from a terminal with the Stellar CLI.

## For AI agents

An agent gets a **drawer key**: it can draw from one line, within its limit, only to payees the holder approved. It can't add payees, raise its limit or draw after the line expires.

```bash
export PATH="$PWD/agent:$PATH"
stellar afterhours status            # windows, capacity, price
stellar afterhours quote 250 --hours 62           # what borrowing 250 over a weekend costs
stellar afterhours draw 2 250 --to <payee>        # draw from line 2 to an approved payee
python3 agent/mcp_server.py          # the same commands as MCP tools over stdio
```

Keys never leave the Stellar CLI keystore; set `AFTERHOURS_DRAWER` to a key alias. More in [AGENTS.md](AGENTS.md).

## Run it

Prerequisites: Rust stable with the `wasm32v1-none` target, Stellar CLI 30.x, Python 3 with `pip install -r agent/requirements.txt`, and Node 20+ for the guardian signer.

```bash
cargo test --workspace              # 129 tests
stellar contract build
./scripts/verify.sh                 # read-only, no keys: tests, then the 45 testnet transactions

./scripts/deploy.sh                 # your own testnet deployment with mock assets
./scripts/demo.sh                   # the full story (15-20 min: it waits for real 10-minute windows)
./scripts/agent_demo.py             # an MCP client draws from a standby line
./scripts/pq_demo.py                # post-quantum guardian

./scripts/build_web.sh && python3 -m http.server -d web 8000   # the site locally
```

<details>
<summary><b>Architecture and repository layout</b></summary>

```
web/ (static site) ──► Horizon (mainnet BENJI)        agent/ (CLI plugin, MCP server)
        │                                                   │
        └──► Soroban RPC: simulate solvency(), config() ◄───┘  (signing via the Stellar CLI keystore)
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
| `scripts/` | Deploy, NAV signing and keeper, the testnet stories, verify, mainnet proof, claims, site build |
| `deployments/` | Testnet addresses, recorded runs, mainnet snapshot, release hashes |
| `web/` | The website and app, published by [`pages.yml`](.github/workflows/pages.yml) |
| `docs/` | Brand kit, screenshots, submission text |

</details>

## Roadmap

| | |
|---|---|
| **Now** (built) | Testnet prototype with a mock fund and transfer agent; the Try it page (with or without a wallet), faucet, price keeper and overdue-loan keeper; agent tools; release v0.1.2 attested |
| **Next** (plan) | A pilot with a fund issuer's transfer agent on testnet; an independent security audit; a keeper that calls `mature` and `settle` on time |
| **Later** (plan) | Mainnet with real fund shares (BENJI, SWEEP or Spiko on Stellar), a second price source beside the signed NAV, and USDC after hours every weekend |

## Builder

| Member | Role |
|---|---|
| ph0enix ([@phoenix-2203](https://github.com/phoenix-2203)) | Solo builder: contracts, agent tools, website, testnet runs, video |

Built with Claude as a coding assistant. Brand kit: [`docs/brand/`](docs/brand/).

## Licence

[MIT](LICENSE), © 2026 ph0enix.
