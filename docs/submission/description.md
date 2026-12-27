# Submission text (DoraHacks)

## Name

Afterhours

## Tagline (under 80 characters)

24/7 cash against tokenized fund shares on Stellar. No liquidation.

## Short description (under 256 characters)

Pledge tokenized money-market fund shares on Stellar and get USDC in seconds, any hour, keeping the yield. Miss the deadline and the fund redeems only what you owe. Live on testnet; try it, no wallet needed. 129 tests, 45 verified transactions.

## Description

**The problem.** Tokenized funds trade on Stellar around the clock, but turning shares into cash waits for the fund's next business-day cutoff. BENJI is held by 1,417 approved wallets on Stellar; over the weekend of 19–20 December 2026 its issuer made 2,034 payments to 1,017 holders, and none of it could become cash before Monday. Other lending markets exist on Stellar, but 0 BENJI sits in any smart contract: the shares are permissioned, and a normal lending pool liquidates by selling to anyone.

**What Afterhours does.** An approved holder pledges fund shares and gets USDC in seconds, keeping the shares and their dividends. Repay by the deadline and every share comes back. Miss it, and the pool asks the fund's own transfer agent to redeem only what is owed, timed to settle at the same cutoff the lenders' money is due, and returns every other share. Lenders commit USDC to one window at a time and are paid at its cutoff. A standby line reserves capacity before the weekend and lets a separate key, such as an AI agent, draw in seconds, only to payees the holder approved. A post-quantum (ML-DSA-65) guardian can lock a line so no classical key can add a destination.

**Who it's for.** Trading desks and crypto treasuries holding tokenized T-bill funds, AI agents with a spending budget, USDC lenders who want short dated yield, and fund issuers who want 24/7 liquidity without changing how redemptions settle.

**What runs.** Three Soroban contracts on testnet, built and attested by GitHub Actions (release v0.1.2, byte-for-byte on-chain); 129 tests including two randomised fuzzers (one with a hostile issuer and oracle); a full weekend story, an AI agent over MCP and a post-quantum guardian scene, all on testnet with every transaction linked; a Stellar CLI plugin and an MCP server; a website that reads mainnet BENJI and the live pool straight from the chain, with a Try it page where anyone can run the whole loop, from the Varial wallet (formerly Freighter) or with a throwaway test key and no wallet: a test faucet approves them as a fund holder, then lend, open a standby line, draw, repay and withdraw. One command (`./scripts/verify.sh`) re-checks it all.

**What is mocked.** On testnet the fund token, USDC, the transfer agent and the NAV signers are test stand-ins, clearly labelled (the organizers confirmed this is acceptable). Not audited.

## Links

- Repository: https://github.com/phoenix-2203/afterhours
- Live site: https://phoenix-2203.github.io/afterhours/
- Try it, no wallet needed (testnet): https://phoenix-2203.github.io/afterhours/app/#try
- Claims and evidence: https://github.com/phoenix-2203/afterhours/blob/main/CLAIMS.md
- Pool contract (testnet): https://stellar.expert/explorer/testnet/contract/CC2PJQEVT4QDNKD5A2U7TLKPGJFMMNKKGKY7BQJWG4SY5LUFIZ45SUV4
- Demo video: https://youtu.be/233KyTj-8So (2:33)

## Images

- Logo: `docs/brand/app-icon-1024.png`
- Cover: `docs/brand/cover-1920x1080.png`
