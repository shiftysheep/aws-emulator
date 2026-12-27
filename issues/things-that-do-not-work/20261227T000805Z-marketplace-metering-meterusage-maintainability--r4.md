Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: f655ec7c79dd9addf3a49a78214082a8e285c381

# MeteringRecord::occupies re-implements the de-duplication key comparison that dedup_keys/dedup_key already express

_Filed: 2026-12-27T00:08:05Z_
_Operation: MeterUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f655ec7c79dd9addf3a49a78214082a8e285c381`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The ledger's de-duplication rule — which (product code, license ARN, customer form, dimension, reported instant) a stored metering record occupies — is implemented TWICE inside this crate's state module, over the same five components:

* `MeteringRecord::dedup_keys` builds the keys through `dedup_key(..)` (the one constructor of a `DedupKey`), and is what `record_usage` indexes a written record under.
* `MeteringRecord::occupies` re-states the SAME comparison by hand, destructuring the tuple and comparing each component against the record's own members.

The doc comment above `occupies` says so itself: it is "the comparison [`Self::dedup_keys`] expresses, taken over the record's own members instead". Because the two are written out separately, they can drift in meaning while still compiling: if the way a component is derived in `dedup_key`/`dedup_keys` ever changes (for example the instant being normalised, or the empty-license convention changing), `occupies` keeps comparing the raw members. The one caller of `occupies` is `oldest_dedup_entry`, which `record_usage` uses to repoint an index entry whose record was just evicted — so a drift there silently drops a live index entry (`None => self.dedup_index.remove(&key)`), i.e. the once-per-hour / per-instant de-duplication stops recognising a record the ledger still holds.

The duplication can be removed by expressing `occupies` through the keys the record already knows how to build (`self.dedup_keys().any(|k| k == *key)`), which keeps the exact same answer — `dedup_keys` filters empty customer forms and `CustomerIdentity::names` refuses an empty form, so the two agree component for component today. No response and no existing test changes.

## Evidence

Copy 1 — the hand-written comparison, which the comment admits is the same rule:
`services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs:239-250`
```
    /// Whether this record occupies `key` — the comparison [`Self::dedup_keys`] expresses,
    /// taken over the record's own members instead, so looking a key up in the ledger
    /// builds no key of its own.
    #[must_use]
    pub fn occupies(&self, key: &DedupKey) -> bool {
        let (product_code, license_arn, customer, dimension, timestamp_secs) = key;
        *timestamp_secs == self.timestamp_secs
            && self.dimension == *dimension
            && self.product_code == *product_code
            && self.license_arn.as_deref().unwrap_or_default() == *license_arn
            && self.customer().names(customer)
    }
```

Copy 2 — the same five components, built through the key constructor:
`services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs:252-267`
```
    pub fn dedup_keys(&self) -> impl Iterator<Item = DedupKey> + '_ {
        self.customer().forms().map(move |form| {
            dedup_key(
                &self.product_code,
                self.license_arn.as_deref().unwrap_or_default(),
                form,
                &self.dimension,
                self.timestamp_secs,
            )
        })
    }
```
and `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs:598-612` (`pub fn dedup_key(product_code, license_arn, customer, dimension, timestamp_secs) -> DedupKey`).

Both copies are reached from the one write path the two metering handlers share — `state.record_usage(..)` at `src/ops/meter_usage.rs:527` and `src/ops/batch_meter_usage.rs:533` — through `ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::record_usage` (`src/state.rs:483-516`), which indexes with `dedup_keys` and, on eviction, repoints with `oldest_dedup_entry` (`src/state.rs:525-530`): `self.metering_records.iter().find(|record| record.occupies(key))`.

Test coverage that must stay green and unchanged:
* `tests/all/metering_loop.rs:444` `caller_driven_stores_are_bounded` — drives `record_usage` past `MAX_METERING_RECORDS` (the only path that calls `occupies`) and asserts `state.dedup_index.len() == state.metering_records.len()` and that the evicted hour's entry is gone.
* `tests/all/metering_loop/record_time_de_duplication.rs:135` `batch_meter_usage_de_duplicates_records_on_the_instant_they_report` and `tests/all/metering_loop.rs:1218` `meter_usage_deduplicates_within_the_reported_hour` — pin the answers the index gives for both regimes.
* `tests/all/metering_loop.rs:4564` `de_duplication_reads_both_customer_members_a_record_names` — pins the customer-form half of the key.

## Steps to Reproduce

1. Open services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs and read `MeteringRecord::occupies` (lines 239-250) beside `MeteringRecord::dedup_keys` (lines 252-267) and `dedup_key` (lines 598-612): the same five-component membership rule is written out twice, once as a hand-rolled comparison and once through the key constructor.
2. Note that `occupies` has exactly one caller, `oldest_dedup_entry` (src/state.rs:525-530), reached only from `record_usage`'s eviction loop (src/state.rs:491-515), which is the shared write path of `MeterUsage` (src/ops/meter_usage.rs:527) and `BatchMeterUsage` (src/ops/batch_meter_usage.rs:533).
3. Change how one component is derived in `dedup_key`/`dedup_keys` only (for example round `timestamp_secs` to the hour) and observe that `occupies` still compiles and still compares the unrounded member, so the eviction fallback finds no record for a key the ledger still holds and `record_usage` removes a live `dedup_index` entry — the de-duplication a later call relies on is lost with no test or type error pointing at the second copy.
4. Express `occupies` through `self.dedup_keys().any(|key_of_record| key_of_record == *key)` and re-run `cargo test -p service-com-amazonaws-marketplacemetering-awsmpmeteringservice`: `caller_driven_stores_are_bounded`, `meter_usage_deduplicates_within_the_reported_hour`, `batch_meter_usage_de_duplicates_records_on_the_instant_they_report` and `de_duplication_reads_both_customer_members_a_record_names` must all still pass with identical responses.
