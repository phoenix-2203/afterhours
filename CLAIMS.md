# Claims and evidence

Every claim below has a unit test and, where it happens on-chain, a testnet transaction from `scripts/demo.sh`. Re-check all of it with:

```sh
./scripts/verify.sh   # runs the tests, then confirms each transaction on testnet RPC
```

**Testnet deployment** (mock assets: TMMF fund token, TUSDC):

| Contract | Address |
| --- | --- |
| afterhours (pool) | [`CCDNQY…6L37`](https://stellar.expert/explorer/testnet/contract/CCDNQYMVDZ5Z4CLHFWIXCZAXIUI4Y6X72MTUMST5SIRSZ26YNV5L6L37) |
| nav_attestor | [`CAFWZQ…V5WX`](https://stellar.expert/explorer/testnet/contract/CAFWZQDPBPGJJOAZRESL5XA5SME2PGQ2BXN2Y46JUSBJPGKVPQQOV5WX) |
| mock_transfer_agent | [`CBDGOD…ZP3I`](https://stellar.expert/explorer/testnet/contract/CBDGODVVII6Y6XBHFTYMEAASFZ2CYQOGPSVHHRQTLRIKQ2BIXC7WZP3I) |
| TMMF (gated fund token SAC) | [`CDEAA3…MDQQ`](https://stellar.expert/explorer/testnet/contract/CDEAA32NC7NRLCFETFIGIF5XSHBLO27YZBBUTGT3QYX2YY6DFFNCMDQQ) |

| # | Claim | Test(s) | Testnet evidence |
| --- | --- | --- | --- |
| 1 | Pledge fund shares, receive USDC immediately (the holder keeps the shares' economics) | `bridge_pays_usdc_and_holds_shares` | [41aa394e53…](https://stellar.expert/explorer/testnet/tx/41aa394e532cc8de1f52e33f7e14e4d6dc9a83fe19e557a64a2d5c1ed99d3fbf) |
| 2 | Dividends minted to the pool are shared pro rata across advances | `dividends_split_pro_rata_across_two_advances` · `sync_reports_dividend_shares` | [b806459428…](https://stellar.expert/explorer/testnet/tx/b806459428b39858ad49c7463bbd391f9ecc5fe1e813da60209ee88706d04a47) |
| 3 | Full repayment returns every pledged share plus dividends | `repay_returns_all_shares_plus_dividends` | [a28928a5c4…](https://stellar.expert/explorer/testnet/tx/a28928a5c43d89f03e2b4c2347d4a6c03493cffd93f30705a03de19cb91da759) |
| 4 | Standby line reserves capacity other borrowers can't take | `line_capacity_is_guaranteed_against_other_borrowers` | [967aa68cfc…](https://stellar.expert/explorer/testnet/tx/967aa68cfc6842e9db67bb43ac12a474c76fbbdbd753e38815993fe9b64b9c6a) |
| 5 | A separate drawer key (an agent) draws in one call | `only_drawer_key_authorizes_draws` | [48669c25c6…](https://stellar.expert/explorer/testnet/tx/48669c25c6ff0833db1c12f12626c75bf05d084b36e3397837cef107810ca811) |
| 6 | The drawer can only pay pre-approved payees | `draw_only_to_allowed_payee` | rejected on-chain simulation: `Error(Contract, #26)` |
| 7 | A stolen drawer key can't add a payee; new payees wait 24 h | `stolen_drawer_key_cannot_add_payee` · `new_payee_waits_out_the_delay` | unit test |
| 8 | A missed deadline redeems only (debt + fee) through the transfer agent and returns the rest | `mature_redeems_only_debt_plus_fee_and_returns_rest` | [8b7d977762…](https://stellar.expert/explorer/testnet/tx/8b7d97776226eec2ced4636def05b8e7bb86d10879265feb9e81c0198994fe24) |
| 9 | Redemption is timed to settle at the window's own cutoff; the pool authorizes its own share transfer | `mature_works_without_mocked_auth` | [eb73297880…](https://stellar.expert/explorer/testnet/tx/eb7329788056fff867da68652f57cb76ba057adeaf3ca97470c7615a368f000f) |
| 10 | Lenders are repaid in full with fees when the window closes | `settle_credits_window_and_lps_whole` · `two_lps_share_fees_pro_rata` | [1796a6eae4…](https://stellar.expert/explorer/testnet/tx/1796a6eae4518f30eb852ee26d7ea5a532a53ffc0dba4a872529058a689cc4f6) |
| 11 | A late transfer agent delays lenders but loses nothing | `late_transfer_agent_settlement_delays_but_does_not_lose` | unit test |
| 12 | Shortfalls hit the first-loss reserve before lenders | `reserve_absorbs_shortfall_before_lenders` | unit test |
| 13 | Prices need 2 of 3 signatures; stale, replayed, reordered or cross-contract prices are rejected | `two_of_three_signatures_accepted` · `replayed_nav_rejected` · `cross_contract_nav_rejected` · `stale_nav_blocks_bridge` | unit test |
| 14 | Only issuer-approved wallets can borrow; no trustline counts as unapproved | `unauthorized_holder_cannot_bridge` · `no_trustline_counts_as_unauthorized` | unit test |
| 15 | Issuer freeze or clawback is detected and pauses new risk | `issuer_freeze_pauses_pool` · `clawback_shortfall_written_down` | unit test |
| 16 | The admin can only pause; repayment always works | `pause_blocks_new_risk_but_not_repayment` · `only_admin_can_pause` | unit test |
| 17 | Per-second fees with a 1-hour minimum that can't be dodged | `fee_accrues_per_second_with_minimum` · `minimum_fee_cannot_be_dodged_by_paying_principal_only` | unit test |
| 18 | Signed amounts never drift with the clock (found and fixed on testnet) | `repay_signs_exact_amount_and_refunds_excess` · `line_fee_quote_is_a_safe_max_after_time_passes` | unit test |
| 19 | Shares are conserved: the pool's books always equal its real balance | `share_conservation_through_full_cycle` | unit test |

## Agent access (MCP server and Stellar CLI plugin)

Run by `./scripts/agent_demo.py`, which talks to `agent/mcp_server.py` over MCP exactly as an AI agent would (results in `deployments/testnet.agent.json`):

| Claim | Evidence |
| --- | --- |
| An AI agent draws from a standby line through MCP, signed by its own drawer key | [d642123425…](https://stellar.expert/explorer/testnet/tx/d64212342551baf6d1dc8bb8967e92f09e56b81f17d44cd4af7cd325a9783cb9) |
| The same agent cannot pay an address the holder didn't approve | `rejected by contract: PayeeNotAllowed (#26)` |
| The agent repays with a buffer and the excess is refunded on-chain | [3d6a3775dc…](https://stellar.expert/explorer/testnet/tx/3d6a3775dcef19a5a2f40c32b32257dafd43efedfb42118a63d0e62565364340) (paid 250.0011416 of 251.0011416 sent) |
| The agent never handles a secret key | Signing goes through the Stellar CLI keystore by alias (`agent/afterhours_agent/__init__.py`) |

## Mainnet evidence for the problem

Read-only, from Stellar's public Horizon API (`./scripts/mainnet_proof.py`, saved to `deployments/mainnet-proof.json`, as of 2026-12-14):

| Fact about the real BENJI asset (`BENJI:GBH…ZIW5`) | Value |
| --- | --- |
| Wallets the issuer has approved to hold it | 1,411 |
| BENJI held by approved wallets | 1,150,125,046 |
| Issuer controls switched on | auth required, revocable, clawback |
| BENJI held in any smart contract | 0 |
| Issuer payments of BENJI over the weekend of 2026-12-12–2026-12-14 (UTC) | 2,030 payments, 256,136 BENJI, to 1,015 holders |

Cash redemptions wait for a business day, so none of that weekend BENJI could become cash before Monday. Reading the weekend payments as dividends paid in new shares is an inference: BENJI pays its daily dividend that way, and subscriptions and redemptions don't settle on weekends.

Demo timing: testnet windows are 10 minutes (production: daily cutoffs, weekend windows of about 72 hours), so fees in the demo are tiny.
