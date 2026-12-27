# Risk disclosure

**Status: testnet prototype, unaudited, not for real funds.** This page maps the design to the Stellar Development Foundation's DeFi security standards and says plainly what is and isn't done.

## Privileged roles

| Role | Can | Cannot |
| --- | --- | --- |
| Pool admin | Pause and unpause new deposits, advances, lines and draws on lines | Move any funds, change any parameter, block repayment, maturity, settlement, withdrawal or claims |
| NAV signers (2 of 3) | Publish a price for the fund | Publish a stale, replayed, out-of-order or future-dated price, or a price for another attestor or asset. A price outside the pool's band ($0.995 to $1.05) is ignored for lending |
| Fund issuer / transfer agent | Approve or freeze wallets (including the pool), claw back shares, settle redemptions | Be prevented by the pool: these are the issuer's legal controls. The pool detects them (`sync`) and pauses |
| Testnet faucet (mock transfer agent only) | Approve any wallet that signs for itself, once, and send it 1,000 test shares and 2,000 test USDC a day | Re-approve a wallet the issuer froze, claim for another wallet, or touch the pool. A real transfer agent has no such function |
| Testnet price keeper (GitHub Actions) | Re-sign the fixed testnet price twice a day with the testnet signer keys, kept as a repository secret | Publish outside the pool's band and still back lending |
| Testnet overdue-loan keeper (GitHub Actions) | Call `mature` and `settle` like anyone else; settle redemptions as the mock transfer agent, with its testnet operator key kept as a repository secret | Touch the pool's money. If stolen, that key could approve, freeze or claw back mock fund shares, as an issuer could |

All pool parameters are fixed at deployment. There is no upgrade function.

## How the main risks are handled

| Risk | Design |
| --- | --- |
| Borrower doesn't repay | No liquidation and no market sale. At maturity the pool redeems only (debt + fee) / (NAV × (1 − haircut)) shares through the fund's own transfer agent, timed to settle at the same cutoff the lenders' window ends, and returns the rest to the holder. |
| NAV falls before settlement | The 0.5% haircut is the buffer. Anything beyond it is covered first by the first-loss reserve, then shared by that window's lenders, and recorded on-chain as a shortfall. |
| Oracle manipulation | No DEX prices are used. A price needs 2 of 3 independent signatures bound to this attestor, this asset, a timestamp and a strictly increasing sequence. Prices older than 26 h (74 h over weekends) or outside the $0.995 to $1.05 band block new advances, so even a compromised signer majority can't inflate collateral by more than 5%. |
| Oracle goes silent | Maturity never waits for a price: without a usable one, `mature` redeems the whole pledge, and settlement refunds everything above the debt to the holder in USDC. |
| Run on the pool | Lenders commit to one window and are paid when it ends; advances in that window mature before its cutoff. Standby lines reserve capacity that other borrowers can't use. |
| Concentration | One borrower can take at most 25% of a window's deposits. |
| Issuer freeze or clawback | `sync()` (anyone may call) detects either and pauses new risk. Clawback losses are shared pro rata across every share in the pool, including shares kept for frozen holders, which also keep earning dividends until claimed. If a clawback takes every share behind an advance, the advance still closes (as a shortfall) so lenders are never locked in. |
| Stolen agent (drawer) key | It can only draw within the line's limit, only to payees the holder approved. Adding a payee needs the holder's signature and waits 24 hours; removing a payee or rotating the drawer is instant. |
| First-depositor inflation | LP and pledge maths use virtual units; LP value ignores tokens donated to the pool. |
| Signed amounts drifting with time | Every user-signed transfer uses the exact amount the user passed in; the pool refunds any excess in the same transaction. |

## SDF DeFi security standards

| Standard | Status |
| --- | --- |
| Third-party audit; label unaudited code | Not audited. Labelled everywhere. |
| Disclosure policy | `SECURITY.md`. No bug bounty. |
| Stress tests | Unit tests for every risk path above, plus two randomised fuzzers. The first (deposits, bridges, lines, draws, repayments, dividends, defaults, settlements, withdrawals) checks share books, cash cover, collateral coverage and lender repayment after every step; a 300-seed run covered 2,885 advances, 1,504 lines and 2,386 defaults settled by redemption. The second adds a hostile issuer and oracle (clawbacks, freezes, price swings of ±2%, silent signers, pauses) and checks that every advance closes and no lender is locked in; a 300-seed run covered 732 advances and 536 defaults. No invariant broke. |
| Concentration limits | Done (25% per borrower per window). |
| Oracle safeguards | Done (multi-signer, staleness, price band, replay protection, maturity without a price). |
| First-loss buffer | Mechanism done; the reserve is small on testnet. |
| Documented privileged roles | This page. |
| Timelocks | No changeable parameters; payee changes wait 24 hours. |
| Narrow emergency powers | Pause stops new risk only (including draws on standby lines) and never touches funds. |
| Monitoring | `capacity`, `reserved`, `reserve`, `window_value`, `book_shares` views and contract events. |
| Incident response | Maintainer leads; preliminary report within 48 hours (see `SECURITY.md`). |

## Known limits

- A pause, by the admin or by `sync()` after a freeze or clawback, also stops draws on standby lines, so a line's guaranteed capacity is guaranteed only while the pool is not paused. The commitment fee is not refunded.
- Without a usable price at maturity, the holder gets USDC back for the excess instead of shares.
- Stellar testnet is reset a few times a year (none left in 2026; 2027 dates are announced at least two weeks ahead). `deploy.sh` and `demo.sh` recreate everything in about 20 minutes.

- Real redemptions of funds like BENJI need the issuer's transfer agent; here a mock contract plays that role, with a testnet-only faucet so anyone can try the product from a browser wallet.
- If nobody calls `mature` before a cutoff, the redemption settles one cutoff later and lenders wait longer (fees keep running).
- The pool's own wallet must be approved by the fund issuer; the issuer can freeze it at any time.
- Legal and regulatory review is the responsibility of whoever operates a real deployment.
