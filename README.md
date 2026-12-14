# Afterhours

24/7 liquidity for permissioned money-market fund shares on Stellar.

Work in progress for Stellar Hacks: Full Orbit (Dec 2026). Testnet only, unaudited, not for real funds.

## Contracts

| Contract | Purpose |
| --- | --- |
| `nav_attestor` | Stores the fund's net asset value (NAV) only when k of n known signers agree. Rejects stale, replayed and out-of-order prices. |
| `mock_transfer_agent` | Stands in for the fund's transfer agent on testnet: approves wallets, pays dividends as new shares, and redeems shares for USDC at the daily cutoff. |
| `afterhours` | The pool: lenders commit USDC to windows ending at fund cutoffs; holders pledge fund shares for instant USDC; unpaid advances are repaid by redeeming only what is owed. |

## Build and test

```sh
make test    # unit tests
make build   # wasm via stellar contract build
```

Requires Rust with the `wasm32v1-none` target and Stellar CLI 30.
