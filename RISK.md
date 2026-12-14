# Risk disclosure

**Status: testnet prototype, unaudited, not for real funds.** This page maps the design to the Stellar Development Foundation's DeFi security standards and says plainly what is and isn't done.

## Privileged roles

| Role | Can | Cannot |
| --- | --- | --- |
| Pool admin | Pause and unpause new deposits, advances and lines | Move any funds, change any parameter, block repayment, maturity, settlement, withdrawal or claims |
| NAV signers (2 of 3) | Publish a price for the fund | Publish a stale, replayed, out-of-order or future-dated price, or a price for another attestor or asset |
| Fund issuer / transfer agent | Approve or freeze wallets (including the pool), claw back shares, settle redemptions | Be prevented by the pool: these are the issuer's legal controls. The pool detects them (`sync`) and pauses |

All pool parameters are fixed at deployment. There is no upgrade function.

## How the main risks are handled

| Risk | Design |
| --- | --- |
| Borrower doesn't repay | No liquidation and no market sale. At maturity the pool redeems only (debt + fee) / (NAV × (1 − haircut)) shares through the fund's own transfer agent, timed to settle at the same cutoff the lenders' window ends, and returns the rest to the holder. |
| NAV falls before settlement | The 0.5% haircut is the buffer. Anything beyond it is covered first by the first-loss reserve, then shared by that window's lenders, and recorded on-chain as a shortfall. |
| Oracle manipulation | No DEX prices are used. A price needs 2 of 3 independent signatures bound to this attestor, this asset, a timestamp and a strictly increasing sequence. Prices older than 26 h (74 h over weekends) or below the $0.995 floor block new advances. |
| Run on the pool | Lenders commit to one window and are paid when it ends; advances in that window mature before its cutoff. Standby lines reserve capacity that other borrowers can't use. |
| Concentration | One borrower can take at most 25% of a window's deposits. |
| Issuer freeze or clawback | `sync()` (anyone may call) detects either and pauses new risk. Clawback losses are shared pro rata across pledged shares. A frozen holder's returned shares are held for them to claim later. |
| Stolen agent (drawer) key | It can only draw within the line's limit, only to payees the holder approved. Adding a payee needs the holder's signature and waits 24 hours; removing a payee or rotating the drawer is instant. |
| First-depositor inflation | LP and pledge maths use virtual units; LP value ignores tokens donated to the pool. |
| Signed amounts drifting with time | Every user-signed transfer uses the exact amount the user passed in; the pool refunds any excess in the same transaction. |

## SDF DeFi security standards

| Standard | Status |
| --- | --- |
| Third-party audit; label unaudited code | Not audited. Labelled everywhere. |
| Disclosure policy | `SECURITY.md`. No bug bounty. |
| Stress tests | Unit tests for every risk path above, plus a randomised fuzzer (deposits, bridges, lines, draws, repayments, dividends, defaults, settlements, withdrawals) that checks share books, cash cover and lender repayment after every step. A 150-seed run covered 1,420 advances, 748 lines and 1,167 defaults settled by redemption with no invariant broken. |
| Concentration limits | Done (25% per borrower per window). |
| Oracle safeguards | Done (multi-signer, staleness, floor, replay protection). |
| First-loss buffer | Mechanism done; the reserve is small on testnet. |
| Documented privileged roles | This page. |
| Timelocks | No changeable parameters; payee changes wait 24 hours. |
| Narrow emergency powers | Pause stops new risk only and never touches funds. |
| Monitoring | `capacity`, `reserved`, `reserve`, `window_value`, `book_shares` views and contract events. |
| Incident response | Maintainer leads; preliminary report within 48 hours (see `SECURITY.md`). |

## Known limits

- Real redemptions of funds like BENJI need the issuer's transfer agent; here a mock contract plays that role.
- If nobody calls `mature` before a cutoff, the redemption settles one cutoff later and lenders wait longer (fees keep running).
- The pool's own wallet must be approved by the fund issuer; the issuer can freeze it at any time.
- Legal and regulatory review is the responsibility of whoever operates a real deployment.
