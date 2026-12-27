Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 32ade1c6113f179dc47051cf783c38fe087c2e92

# A ClientToken report backdated inside an already-metered hour repoints what the once-per-hour rule replays

_Filed: 2026-12-27T04:24:05Z_
_Operation: MeterUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `32ade1c6113f179dc47051cf783c38fe087c2e92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

MeterUsage's token-less regime answers an hour from `dedup_entry_in_hour`, which returns the entry with the SMALLEST reported instant inside the hour (`self.dedup_index.range(from..=through).next()`), not the record the hour was first metered with. The handler, the state accessor and the crate's own test all state the opposite rule: a further record added to a metered hour (which only the `ClientToken` regime can add) must join the ledger "without repointing what the hour answers", because "You can't modify values after they're recorded".

`record_usage` honours that only for a key the index ALREADY holds (`dedup_index.entry(key).or_insert_with(..)`). A token-carrying report that re-stamps an instant EARLIER in the same hour writes a brand-new key, and because that key sorts first in the hour's range it becomes the entry the once-per-hour rule answers with. Two observable consequences for a later token-less report of that hour:

* a report repeating the quantity the hour was FIRST metered with no longer replays that record's `MeteringRecordId` — it is refused `DuplicateRequestException` (HTTP 400), a success turned into an error;
* a report of the quantity only the backdated record carries now replays THAT record's id, i.e. the id the hour answers with has been repointed — exactly what the handler comment says cannot happen.

The crate's table-driven test for this rule only ever adds LATER instants to the metered hour (`later: vec![Report::whole(1_800, 4)]`, `1_805/2_400/3_599`, `hour_start + 2_500`), so the earlier-instant direction is unpinned and the stated invariant silently fails there.

## Evidence

The rule the handler states, over the lookup that breaks it — `src/ops/meter_usage.rs:467-489`:
```
        // What is written is stored at the instant it reports under either regime, and this
        // lookup searches the hour that instant falls in: the index answers a LATER call
        // that carries no token, and such a call may report an hour only where nothing has
        // metered it yet. A second write into an hour the index already holds — which only
        // the token regime can make — leaves the entry for its own instant naming the record
        // that instant was first metered with ("You can't modify values after they're
        // recorded"), so a token the ledger has forgotten re-reports its usage without
        // repointing what the once-per-hour rule answers.
        let already_metered = if input.client_token.is_some() {
            None
        } else {
            state
                .dedup_entry_in_hour(
```

What that lookup actually answers — the EARLIEST instant in the hour, not the first-recorded one — `src/state.rs:571-592`:
```
    /// (see [`DedupKey`]). The earliest instant in the hour is the record that hour was
    /// metered with, which is the id a repeat of it replays.
...
        let (first_secs, last_secs) = hour_bounds(timestamp_secs);
        customer.forms().find_map(|form| {
            let from = dedup_key(product_code, license_arn, form, dimension, first_secs);
            let through = dedup_key(product_code, license_arn, form, dimension, last_secs);
            self.dedup_index
                .range(from..=through)
                .next()
                .map(|(_, entry)| entry)
        })
```

The write path that inserts the new, earlier-sorting key (its `or_insert_with` protects only keys the index already holds) — `src/state.rs:483-489`:
```
    pub fn record_usage(&mut self, record: MeteringRecord) {
        let entry = record.as_dedup_entry();
        // Under EVERY form the record names its buyer by, so a later call naming the same
        // buyer by its other form finds this usage already metered.
        for key in record.dedup_keys() {
            self.dedup_index.entry(key).or_insert_with(|| entry.clone());
        }
```

The test that states the same invariant and covers only later instants — `tests/all/metering_loop/client_token_regimes.rs:709-718`:
```
/// What the once-per-hour rule replays for an hour is the record that hour was FIRST
/// metered with. A later record of the same hour — which only the `ClientToken` regime can
/// add, the hour being no de-duplication key there — joins the ledger without repointing
/// what the hour answers, because `MeterUsage` states "You can't modify values after
/// they're recorded".
```
and its rows, every one of which places the further report AFTER the first (`client_token_regimes.rs:641-698`: `first: Report::whole(120, 10), later: vec![Report::whole(1_800, 4)]`; `first: Report::whole(0, 1), later: vec![Report::whole(1_805, 2), Report::whole(2_400, 3), Report::whole(3_599, 8)]`) plus `client_token_regimes.rs:825-827` ("the instant re-stamped later in the same hour", `hour_start + 2_500`). The hour the suite uses is the PREVIOUS whole hour (`client_token_regimes.rs:135-141`), so every instant in it is backdatable inside MeterUsage's six-hour window — an earlier-stamped report of the same hour is as reachable as the later one the rows send.

## Steps to Reproduce

1. Seed a published product entitling the caller, exactly as `tests/all/metering_loop/client_token_regimes.rs` `seeded()` does, and let `hour_start` be the start of the previous whole hour (`client_token_regimes.rs:138-141`).
2. POST `AWSMPMeteringService.MeterUsage` with `{ProductCode, UsageDimension, Timestamp: hour_start + 2000, UsageQuantity: 10}` and NO `ClientToken` → 200, note the returned `MeteringRecordId` as r1 (the record the hour was first metered with).
3. POST MeterUsage with `{ProductCode, UsageDimension, Timestamp: hour_start + 100, UsageQuantity: 4, ClientToken: "3f9ab1c4-0000-4000-8000-000000000001"}` → 200, a second record r2 in the SAME hour at an EARLIER instant (the token regime, where the hour is no de-duplication key).
4. POST MeterUsage with `{ProductCode, UsageDimension, Timestamp: hour_start + 2900, UsageQuantity: 10}` and no `ClientToken`. Expected per `src/ops/meter_usage.rs:467-474` and `client_token_regimes.rs:709-718`: 200 replaying r1. Actual: `dedup_entry_in_hour` returns r2's entry (quantity 4 ≠ 10) and the call is refused 400 `DuplicateRequestException`.
5. POST MeterUsage with `{..., Timestamp: hour_start + 2950, UsageQuantity: 4}` and no `ClientToken` → 200 replaying r2's id: the id the once-per-hour rule answers for that hour has been repointed to the record written second.
