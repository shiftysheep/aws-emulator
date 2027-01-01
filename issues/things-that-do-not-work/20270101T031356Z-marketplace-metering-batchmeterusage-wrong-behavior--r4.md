Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: f4f6901d80944f1c0907a6cac3cbab9e65dea28a

# The ledger's shared writer and MeterUsage both state that only MeterUsage's ClientToken regime can put a second record under one HOUR key, which BatchMeterUsage's own instant-based de-duplication contradicts

_Filed: 2027-01-01T03:13:56Z_
_Operation: BatchMeterUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f4f6901d80944f1c0907a6cac3cbab9e65dea28a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::record_usage` is, by its own doc, "The one place a metering record is written, so `MeterUsage` and `BatchMeterUsage` cannot drift on what 'already metered' means" (src/state.rs:501-504). It indexes EVERY record it is handed into `hour_index` (src/state.rs:526-528), for both operations. Its doc nevertheless asserts that a second record of one hour comes from one regime of one operation: "A second record of one hour is what the `ClientToken` regime appends, the hour being no de-duplication key there" (src/state.rs:514-516). `MeterUsage`'s handler repeats the same claim as a parenthetical restriction: "A second write into an hour the index already holds — which only the token regime can make — ..." (src/ops/meter_usage.rs:470-471).

Both statements are false of this crate's own `BatchMeterUsage`. That handler de-duplicates on the INSTANT a record reports, not on the hour, and says so in the same words: "So a second record for one buyer and dimension at ANOTHER instant — inside the same hour or not — repeats nothing and is metered on its own" (src/ops/batch_meter_usage.rs:508-512), implemented by `dedup_entry_at_instant` (src/ops/batch_meter_usage.rs:514-522). Two `BatchMeterUsage` records for one product/licence/buyer/dimension a minute apart therefore both reach `record_usage`, and both fill the SAME hour key — a second write into an hour the index already holds, made with no `ClientToken` anywhere in the request, from the operation that does not even declare that member.

No response changes today, because `or_insert_with` is the right write either way ("You can't modify values after they're recorded"). The defect is that the crate's shared writer — the one seam whose stated job is to keep the two metering handlers from drifting — documents an invariant about its own callers that one of those callers breaks on every ordinary two-record batch. A maintainer reading src/state.rs:514-516 would conclude the hour index holds at most one record per key outside MeterUsage's token path, and that the `oldest_entry_in_hour` eviction fallback beside it (src/state.rs:590-597) exists only for that path — so simplifying either is licensed by the comment and would silently change what `MeterUsage`'s once-per-hour rule replays for hours that `BatchMeterUsage` metered more than once.

Fix: restate src/state.rs:514-516 and src/ops/meter_usage.rs:470-471 so the second record of one hour is attributed to what actually appends it — `MeterUsage`'s `ClientToken` regime AND every `BatchMeterUsage` record reported at another instant inside an already-metered hour. No handler, response, or test changes.

## Evidence

The shared writer indexes every record into the hour index, for both operations — src/state.rs:526-528:
```
        for key in record.hour_keys() {
            self.hour_index.entry(key).or_insert_with(|| entry.clone());
        }
```
and its doc restricts the second record of an hour to one regime of one operation — src/state.rs:501-504 and 514-516:
```
    /// Append `record` to the ledger and index it for de-duplication.
    ///
    /// The one place a metering record is written, so `MeterUsage` and
    /// `BatchMeterUsage` cannot drift on what "already metered" means
...
    /// later record's instant falls, EARLIER instants included. A second record of one hour
    /// is what the `ClientToken` regime appends, the hour being no de-duplication key
    /// there; it joins the ledger without touching either index entry it would fill.
```
The same claim in the MeterUsage handler — src/ops/meter_usage.rs:470-471:
```
        // has metered it yet. A second write into an hour the index already holds — which
        // only the token regime can make — leaves the hour's entry naming the record that
```
The sibling handler that breaks it, in its own words — src/ops/batch_meter_usage.rs:504-513:
```
            // What this record repeats, judged on the INSTANT it reports: a usage record
            // is "a quantity of usage for a given product, customer, dimension and time"
            // (`UsageRecord`), and the status this decides is defined by that same time —
            // "A previously metered UsageRecord had the same customer, dimension, and
            // time, but a different quantity" (`UsageRecordResult$Status`). So a second
            // record for one buyer and dimension at ANOTHER instant — inside the same hour
            // or not — repeats nothing and is metered on its own
```
and the lookup that implements it, which consults the instant key and never the hour key — src/ops/batch_meter_usage.rs:514-522:
```
            let already_metered = state
                .dedup_entry_at_instant(
                    &product_code,
                    license_arn.as_deref().unwrap_or_default(),
                    identity,
                    &record.dimension,
                    timestamp_secs,
                )
                .cloned();
```
`BatchMeterUsage` declares no `ClientToken` member at all (OPERATIONS.md:29: "**Input:** `UsageRecords` (list<UsageRecord>, len 0..25, required), `ProductCode` (string, ...)"), so a batch that fills one hour twice cannot be "the `ClientToken` regime".

Test coverage that must stay green and unchanged: `tests/all/metering_loop/record_time_de_duplication.rs` (pins that two batch records inside one hour are two records), `tests/all/metering_loop/client_token_regimes.rs`, `tests/all/metering_loop.rs::meter_usage_deduplicates_within_the_reported_hour` (src/../tests/all/metering_loop.rs:1223-1239), and `src/state.rs::an_hour_is_bounded_by_its_first_and_its_last_whole_second`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs` at lines 501-516 and read `record_usage`'s doc: it is "The one place a metering record is written, so `MeterUsage` and `BatchMeterUsage` cannot drift", and it states "A second record of one hour is what the `ClientToken` regime appends".
2. Read lines 526-528 of the same file: `for key in record.hour_keys() { self.hour_index.entry(key).or_insert_with(...) }` runs for EVERY record handed to the writer, whichever operation produced it.
3. Open `src/ops/batch_meter_usage.rs` at lines 504-522: the handler de-duplicates on the INSTANT (`dedup_entry_at_instant`) and states "a second record for one buyer and dimension at ANOTHER instant — inside the same hour or not — repeats nothing and is metered on its own".
4. Send one `BatchMeterUsage` with two records for the same published `ProductCode`, the same `CustomerAWSAccountId`, the same `Dimension`, different `Timestamp`s a minute apart inside one hour, and different quantities. Both are answered `Success` with distinct `MeteringRecordId`s, and both were written through `record_usage`, so the hour key for (product, "", account, dimension) now has two ledger records behind its single `hour_index` entry — a second write into an already-held hour made by an operation with no `ClientToken` member (OPERATIONS.md:29).
5. Read `src/ops/meter_usage.rs:470-471`, which asserts such a write is one "only the token regime can make", and confirm step 4 contradicts it.
