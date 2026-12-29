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
