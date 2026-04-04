# Solana x402 Services

This file records the **live x402 services we found whose payment network was `solana`** during the hackathon.

Snapshot time:

- `2026-04-04 10:30 UTC`

Discovery source:

- Coinbase x402 discovery API
- Filter: `accepts[].network == "solana"`

Result:

- `10` Solana-priced services out of `13,691` total discovery entries at the time of the snapshot

All 10 services were priced in Solana USDC:

- Mint: `EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v`

## Services

| Vendor | Price (USDC) | URL |
|-------|--------------:|-----|
| `xhashtag-twitter-reach` | `0.001` | `https://dev-api2.xhashtag.io/api/v1/proxy/0ccb65df-d937-423c-946b-6967bf94a2f7/twitter-reach` |
| `blocksearch-transfers` | `0.01` | `https://blocksearch.dev/api/transfers` |
| `blocksearch-entity-search` | `0.01` | `https://blocksearch.dev/api/entity/search` |
| `blocksearch-entity-flow` | `0.01` | `https://blocksearch.dev/api/entity/flow` |
| `blocksearch-insights-list` | `0.01` | `https://blocksearch.dev/api/insights/list` |
| `blocksearch-insights-trending` | `0.01` | `https://blocksearch.dev/api/insights/trending` |
| `emc2-einstein-report` | `0.5` | `https://emc2ai.io/x402/einstein/report` |
| `emc2-zora-volume` | `0.6` | `https://emc2ai.io/x402/bitquery/zora-volume/raw` |
| `emc2-smart-money` | `0.85` | `https://emc2ai.io/x402/bitquery/smart-money/raw` |
| `emc2-rug-pull-scanner` | `1.0` | `https://emc2ai.io/x402/bitquery/rug-pull-scanner/raw` |

## Recommended MVP Targets

If you want to wire one cheap, realistic Solana action first, the best candidates are:

- `blocksearch-entity-search`
- `blocksearch-transfers`
- `blocksearch-entity-flow`

Why:

- cheap (`0.01 USDC`)
- clearly Solana-priced
- straightforward analytics-style use cases for an agent

## Notes

- This is a **snapshot**, not a guaranteed permanent list.
- The targets page preset in Sentinel is meant to be editable after import.
- Sentinel now keeps URL paths when normalizing destinations, so multiple services on the same host (for example `blocksearch.dev`) can coexist in the registry.
- The machine-readable version of this same snapshot lives in:
  - `data/solana-x402-services.json`
