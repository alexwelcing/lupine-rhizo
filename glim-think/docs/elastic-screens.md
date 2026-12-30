# Interpreting the three recurring elastic screens

Read `screen_result` and `issues` before inspecting the raw summaries.
These screens describe ledger rows. They do not verify checkpoint identities,
match training data, establish causes or establish independent replication.
Their criteria are distinct from the individual registered hypothesis tests.

| Claim type | Conditions for `threshold_met` |
| --- | --- |
| StructurePropertyScreen | FCC absolute Pearson r for C11 exceeds the larger of the C12 and C44 absolute correlations by at least 0.25. |
| ScaleFreeStructureScreen | FCC mean reference standard deviation is below 60% of BCC, FCC mean relative MAE is below 0.25 and the absolute FCC mean r is below 0.25. |
| DataIntegrityScreen | After excluding predictions above 1500 GPa in magnitude from the correlation only, mean BCC r exceeds mean FCC r by at least 0.30. |

Each mean weights C11, C12 and C44 equally. Relative MAE divides MAE
by mean absolute reference. The thresholds use the four-decimal cell
summaries and their four-decimal means. A correlation needs at least
three rows and variation in both columns. `threshold_not_met` means at
least one condition failed. MAE has no direction. A failed correlation
gap cannot identify contamination as the cause.

`insufficient_data` sets the legacy decision flag to null. Missing required
statistics, unidentified or repeated element/potential/axis cells,
conflicting references within an element and axis, unknown structures and
invalid observations block a decision. The retained raw aggregates can
include those rows and must not be used as substitute verdicts. The
contamination count and evidence links remain available. Source details
are redacted and confidence is uncalibrated and null.

Historical payloads without these fields use the earlier rules. This change
does not run the screens, edit existing records or request a backfill.

## Synchronous correlation preview

The [CLI preview](../../tools/README.md#inspect-before-requesting-a-diary)
uses the gated `POST /run` endpoint. Its `causal` field describes correlations
between stiffness predictions and references across C11, C12 and C44. The
sample unit is one element, potential ID and component. Several components
can share a tensor. Counts cannot establish independent replication.

The selector applies the requested element and style filters first. It
excludes missing identities, blank styles, incompatible units and outliers
under the existing range rules. Only explicit GPa values qualify. Identical
eligible repeats count once. Conflicting predictions or style assignments
for a cell, or different references for one element and component, withhold
the pooled result. Check `selection` and `error` alongside `pooledN`.

Pearson r needs at least three observations and variation in each column.
The legacy `paradoxDetected` field tests for a strictly opposite sign between
the pooled r and any element's r at four displayed decimals. It is null
unless the pool and every element have defined correlations and there are at
least two elements. Zero has no opposing sign. This is a descriptive screen
and cannot establish causation or a mechanism.

To preview over HTTP, send `{"analysis_types":[],"preview_analysis_types":["manifold","causal"]}`.
Require the diary status `skipped` and reason `preview`. A normal run skips
generation with `no_estimate` if every requested estimate is unavailable.
A partial diary response includes the stored article ID and names the index
write that failed. Check existing storage before considering another request.
The three writes are separate operations.
