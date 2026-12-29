// SPDX-License-Identifier: CC0-1.0

//! One spelling of the ledger's de-duplication key, driven through both metering
//! operations.
//!
//! A metering record is indexed under the keys it builds for itself, and the question
//! "does this record hold that key?" — the one an eviction asks when it has to repoint an
//! index entry — is answered from those same keys. So what the write path indexes and what
//! the lookup path answers cannot disagree, whatever a key is built from.
//!
//! This drives that one path through an operation on each side of it: `BatchMeterUsage`
//! writes a record whose key the ledger ends up holding NO record for once the record is
//! evicted, so its entry is dropped; `MeterUsage` writes two records under ONE key (the
//! second under a `ClientToken` of its own, the regime that may report a metered hour
//! again), so once the first is evicted its entry moves on to the record the ledger still
//! holds. Both answers are read back through the lookups the handlers themselves use.

use serde_json::{json, Value};

use service_com_amazonaws_marketplacemetering_awsmpmeteringservice::state::USAGE_BUCKET_SECS;

use super::*;

/// The start of the hour before the current one: every instant in it is in the past and no
/// more than two hours old, which both operations' backdating windows admit whatever second
/// of whatever hour the suite runs in.
fn reported_hour_start() -> i64 {
    let now = now_secs();
    now - now.rem_euclid(USAGE_BUCKET_SECS) - USAGE_BUCKET_SECS
}

/// One `MeterUsage` report of `quantity` at `timestamp`, under a `ClientToken` of its own —
/// the regime in which a second report of a metered hour takes a record of its own.
fn report_under_token(timestamp: i64, token: &str, quantity: i64) -> Value {
    let mut body = meter_usage_request(
        DIMENSIONS[0],
        timestamp,
        &json!({"UsageQuantity": quantity}),
    );
    body["ClientToken"] = json!(token);
    body
}

/// Fill the ledger with `count` records of hours no call in this suite reports, through the
/// state API the handlers write with: reaching the ledger's cap over HTTP would mean tens of
/// thousands of calls.
fn fill_ledger(engine: &engine::InMemoryEngine, count: usize) {
    let state = engine.state::<MeteringState>();
    let mut state = state.lock();
    for index in 0..count {
        let metering_record_id = state.mint_metering_record_id();
        state.record_usage(MeteringRecord {
            metering_record_id,
            product_code: PRODUCT.to_string(),
            license_arn: None,
            customer_identifier: String::new(),
            customer_aws_account_id: Some(caller_account()),
            dimension: DIMENSIONS[0].to_string(),
            // A distinct hour per filler, early in the epoch, so no filler takes a key any
            // call in this test reports.
            timestamp_secs: i64::try_from(index).expect("a filler hour fits in an i64")
                * USAGE_BUCKET_SECS,
            quantity: Quantity::from_whole(1),
            usage_allocations: Vec::new(),
            created_at: SystemTime::now(),
        });
    }
}

/// The id the instant-keyed index answers for one buyer's reported instant, as the handlers
/// read it.
fn entry_at_instant(
    engine: &engine::InMemoryEngine,
    customer: CustomerIdentity<'_>,
    dimension: &str,
    timestamp_secs: i64,
) -> Option<String> {
    engine
        .state::<MeteringState>()
        .lock()
        .dedup_entry_at_instant(PRODUCT, "", customer, dimension, timestamp_secs)
        .map(|entry| entry.metering_record_id.clone())
}

/// The same for the hour-keyed index `MeterUsage`'s once-per-hour rule is answered from.
fn entry_in_hour(
    engine: &engine::InMemoryEngine,
    customer: CustomerIdentity<'_>,
    dimension: &str,
    timestamp_secs: i64,
) -> Option<String> {
    engine
        .state::<MeteringState>()
        .lock()
        .dedup_entry_in_hour(PRODUCT, "", customer, dimension, timestamp_secs)
        .map(|entry| entry.metering_record_id.clone())
}

/// What an index entry holds is the OLDEST record the ledger holds under its key, and the
/// keys it is reachable by are exactly the keys the stored records build — the one rule both
/// metering operations' writes and the eviction walk's lookups go through.
#[tokio::test]
async fn the_index_holds_exactly_the_keys_the_stored_records_build() {
    let (router, engine) = seeded();
    let hour_start = reported_hour_start();
    // Three instants of ONE hour, so the hour-keyed index is exercised beside the
    // instant-keyed one.
    let batch_instant = hour_start + 90;
    let reported_instant = hour_start + 1_500;

    // `BatchMeterUsage` writes the first record, for a buyer named by its account id.
    let batched = ok_call(
        &router,
        "BatchMeterUsage",
        &json!({
            "ProductCode": PRODUCT,
            "UsageRecords": [record_naming(
                batch_instant,
                None,
                Some(CUSTOMER_BY_ACCOUNT),
                DIMENSIONS[1],
            )],
        }),
    )
    .await;
    let batched_id = metering_record_id_of("the batched record", &batched["Results"][0]);
    let batch_customer = CustomerIdentity::new(None, Some(CUSTOMER_BY_ACCOUNT));

    // `MeterUsage` writes TWO records under one key: the caller signs as the buyer, so both
    // name the same buyer at the same instant in the same dimension, and the second is
    // accepted because it carries a `ClientToken` of its own.
    let first = ok_call(
        &router,
        "MeterUsage",
        &report_under_token(reported_instant, "shared-key-report-a", 4),
    )
    .await;
    let first_id = metering_record_id("the first report", &first);
    let second = ok_call(
        &router,
        "MeterUsage",
        &report_under_token(reported_instant, "shared-key-report-b", 7),
    )
    .await;
    let second_id = metering_record_id("the second report", &second);
    assert_ne!(
        first_id, second_id,
        "case two reports under their own tokens: each takes a record of its own, got \
         {first_id:?} twice"
    );
    let account = caller_account();
    let reporting_customer = CustomerIdentity::new(None, Some(&account));

    // Every stored record answers for exactly the keys it is indexed under, and every entry
    // in either index names the oldest record the ledger holds under its key. Taken while
    // the ledger is small, before it is filled to its cap below.
    {
        let state = engine.state::<MeteringState>();
        let state = state.lock();
        assert_eq!(
            state.metering_records.len(),
            3,
            "case the three written records: both operations wrote, got {}",
            state.metering_records.len()
        );
        for (key, entry) in &state.dedup_index {
            let oldest = state
                .metering_records
                .iter()
                .find(|record| record.occupies(key))
                .map(|record| record.metering_record_id.clone());
            assert_eq!(
                oldest.as_deref(),
                Some(entry.metering_record_id.as_str()),
                "case the instant key {key:?}: the entry names the oldest record the ledger \
                 holds under it, got {oldest:?} against {:?}",
                entry.metering_record_id
            );
        }
        for (key, entry) in &state.hour_index {
            let oldest = state
                .metering_records
                .iter()
                .find(|record| record.occupies_hour(key))
                .map(|record| record.metering_record_id.clone());
            assert_eq!(
                oldest.as_deref(),
                Some(entry.metering_record_id.as_str()),
                "case the hour key {key:?}: the entry names the oldest record the hour holds, \
                 got {oldest:?} against {:?}",
                entry.metering_record_id
            );
        }
        for record in &state.metering_records {
            let id = &record.metering_record_id;
            for key in record.dedup_keys() {
                assert!(
                    state.dedup_index.contains_key(&key),
                    "case record {id:?}: the instant key {key:?} it builds is indexed"
                );
            }
            for key in record.hour_keys() {
                assert!(
                    state.hour_index.contains_key(&key),
                    "case record {id:?}: the hour key {key:?} it builds is indexed"
                );
            }
        }
    }

    // Fill the ledger to one record past its cap: the oldest record — the batched one — is
    // evicted, and its key holds no other record, so the entry goes with it.
    fill_ledger(&engine, MAX_METERING_RECORDS - 2);
    assert_eq!(
        ledger_len(&engine),
        MAX_METERING_RECORDS,
        "case the ledger at its cap: it holds {MAX_METERING_RECORDS} records, got {}",
        ledger_len(&engine)
    );
    let batched_now = entry_at_instant(&engine, batch_customer, DIMENSIONS[1], batch_instant);
    assert_eq!(
        batched_now, None,
        "case the evicted batched record: its key holds no record, so the index forgets the \
         instant, got {batched_now:?} (the evicted record was {batched_id:?})"
    );
    let batched_hour = entry_in_hour(&engine, batch_customer, DIMENSIONS[1], batch_instant);
    assert_eq!(
        batched_hour, None,
        "case the evicted batched record: its hour holds no record either, got {batched_hour:?}"
    );
    // The reports' own key still names the record recorded first under it: nothing about
    // them was evicted.
    let reported_now = entry_at_instant(
        &engine,
        reporting_customer,
        DIMENSIONS[0],
        reported_instant,
    );
    assert_eq!(
        reported_now.as_deref(),
        Some(first_id.as_str()),
        "case the reports before their first record is evicted: the key names the record \
         recorded first, got {reported_now:?}"
    );

    // One more record past the cap evicts the FIRST report. Its key still holds the second
    // report, so the entry moves on to it rather than being dropped.
    fill_ledger(&engine, 1);
    let repointed = entry_at_instant(
        &engine,
        reporting_customer,
        DIMENSIONS[0],
        reported_instant,
    );
    assert_eq!(
        repointed.as_deref(),
        Some(second_id.as_str()),
        "case the evicted first report: the key moves on to the record the ledger still \
         holds, got {repointed:?}"
    );
    let repointed_hour = entry_in_hour(
        &engine,
        reporting_customer,
        DIMENSIONS[0],
        reported_instant,
    );
    assert_eq!(
        repointed_hour.as_deref(),
        Some(second_id.as_str()),
        "case the evicted first report: the hour moves on to the same record, got \
         {repointed_hour:?}"
    );
    // And the record it moved on to is one the ledger really holds.
    {
        let state = engine.state::<MeteringState>();
        let state = state.lock();
        let held = state
            .metering_records
            .iter()
            .any(|record| record.metering_record_id == second_id);
        assert!(
            held,
            "case the repointed entry: it names a record the ledger holds, got {second_id:?} \
             missing"
        );
        let evicted_gone = state
            .metering_records
            .iter()
            .all(|record| record.metering_record_id != first_id);
        assert!(
            evicted_gone,
            "case the evicted first report: it is no longer in the ledger, got {first_id:?} \
             still held"
        );
    }
}
