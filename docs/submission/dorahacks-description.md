**Borrow USDC at any hour against tokenized money-market fund shares on Stellar. You keep the shares, and nothing is ever liquidated.**

[Try it, no wallet needed (testnet)](https://phoenix-2203.github.io/afterhours/app/#try) · [Live site](https://phoenix-2203.github.io/afterhours/) · [Demo video (2:33)](https://youtu.be/233KyTj-8So) · [GitHub](https://github.com/phoenix-2203/afterhours)

https://youtu.be/233KyTj-8So

## The problem

Tokenized fund shares move on Stellar every day, but turning them into cash waits for the fund's next business-day cutoff.

- BENJI, the largest tokenized fund on Stellar, is held by **1,417 approved wallets**, and **0 BENJI sits in any smart contract** (read from Stellar Horizon on 27 December 2026 by `scripts/mainnet_proof.py`).
- Over the weekend of 19 December 2026 its issuer made **2,034 payments to 1,017 holders**. None of it could become cash before Monday.
- Other lending markets exist on Stellar, but none of their contracts holds any BENJI. The shares are permissioned (the issuer can freeze and claw back), and an ordinary lending pool liquidates by selling to anyone.

So a holder who needs dollars on a Saturday sells yield-bearing shares, or waits.

## How it works

1. **Lenders** put USDC into a window that ends at the fund's own cutoff.
2. **A holder** pledges fund shares and gets USDC in seconds, either at once (a bridge) or from a **standby line** reserved before the weekend. A small commitment fee pays lenders for holding that cash ready.
3. **A drawer key**, a person or an AI agent, can draw from the line, but only to payees the holder approved.
4. **Repay by the deadline** and every share comes back, dividends included.
5. **Miss it**, and the pool asks the fund's transfer agent to redeem only (debt + fee) worth of shares, at the same cutoff the lenders' money is due. Every other share goes back. Nothing is sold to a market.

## What you can do with it

- Get weekend cash without selling fund shares
- Reserve guaranteed capacity before the weekend with a standby line
- Give an AI agent a budget it can't send anywhere new (payee allowlist, 24-hour delay, optional ML-DSA-65 post-quantum guardian)
- Earn short, dated USDC yield as a lender
- Watch the pool's `solvency()`, a one-page Monday Report and an Issuer view, all read live from the contract

## Built on Stellar

- **Regulated assets**: the test fund token carries BENJI's issuer flags (auth required, revocable, clawback). Holders and the pool must be approved; the pool detects freezes and clawbacks and pauses new lending.
- **Soroban** contracts (soroban-sdk 30): the pool, a 2-of-3 ed25519 NAV attestor, and a mock fund transfer agent that is the fund SAC's admin.
- **Stellar Asset Contracts** for every share and USDC movement.
- **ML-DSA-65 verification** (Protocol 30) for the post-quantum line guardian.
- A **Stellar CLI plugin** (`stellar afterhours …`) and an **MCP server** for AI agents.
- **Varial wallet** on the Try it page, or a throwaway test key if you have no wallet; Horizon and Soroban RPC read live in the browser.

## Proof

- **129 tests** (pool 84, attestor 21, transfer agent 24), including two randomised fuzzers, one with a hostile issuer and oracle
- **45 of 45** recorded testnet transactions re-checked by one read-only command: `./scripts/verify.sh`
- Release **v0.1.2** built and attested by GitHub Actions; the wasm on testnet matches its hash
- Every claim mapped to its test and transaction in [CLAIMS.md](https://github.com/phoenix-2203/afterhours/blob/main/CLAIMS.md)

| Contract (testnet) | ID |
|---|---|
| Pool | `CC2PJQEVT4QDNKD5A2U7TLKPGJFMMNKKGKY7BQJWG4SY5LUFIZ45SUV4` |
| NAV attestor | `CBDWBLDKYEWIPYF2FXWJ3HNP7GGX6R2BHDF7UCLL4WOXZV3ZQPSE3HRV` |
| Mock transfer agent | `CBOQZ2MMSUWVKMULYX5GHI4EU7PGUPLAX3KDU3CD56TB5RPYYNG5P7CQ` |

All transaction hashes are in the [README](https://github.com/phoenix-2203/afterhours#a-real-run-from-a-browser-wallet).

## What is mocked

On testnet, the fund token (TMMF), USDC (TUSDC), the fund's transfer agent and the price signers are labelled stand-ins; the organisers confirmed mocks are fine. A testnet faucet approves any wallet and hands out test shares so anyone can try it. A scheduled job closes loans that testers leave overdue. Not audited.

## Run it

```bash
git clone https://github.com/phoenix-2203/afterhours && cd afterhours
./scripts/verify.sh      # tests, then the 45 testnet transactions (read-only, no keys)
```

Full instructions: [README](https://github.com/phoenix-2203/afterhours#run-it) and [AGENTS.md](https://github.com/phoenix-2203/afterhours/blob/main/AGENTS.md).

## Roadmap

- **Now:** testnet prototype with a mock fund; wallet Try it page; agent tools
- **Next:** a pilot with a fund issuer's transfer agent; an independent security audit
- **Later:** mainnet with real fund shares

Built solo by ph0enix for Stellar Hacks: Full Orbit, with Claude as a coding assistant. MIT licence.
