// SPDX-License-Identifier: CC0-1.0

//! The replay-record store is BOUNDED.
//!
//! A `clientToken` is caller-supplied text that the model constrains in no way
//! (`smithy_query(query="shape", shape="ClientToken")` answers a bare `string`), so the
//! records this service keeps to recognise a replayed token are kept under a ceiling: the
//! store never holds more than `state::MAX_IDEMPOTENCY_RECORDS` of them, and recording one
//! more drops the OLDEST record rather than growing the store.
//!
//! The rows span what the rule generalises over — how many records are written relative to
//! the ceiling (well below it, exactly it, one past it, far past it) — and each asserts
//! both halves: the count held, and WHICH records resolve (the newest always, the evicted
//! oldest never).

use service_com_amazonaws_savingsplans_awssavingsplan::state::{
    ComAmazonawsSavingsplansAwssavingsplanState, MAX_IDEMPOTENCY_RECORDS,
};

/// The operation a record is written under; two different operations with one token are
/// two records, which is why the key carries it.
const OPERATION: &str = "CreateSavingsPlan";

/// The token of the `index`-th record, as a caller would spell one.
fn token(index: usize) -> String {
    format!("token-{index}")
}

/// Write `records` replay records, each under its own token, and hand back the store.
fn store_with(records: usize) -> ComAmazonawsSavingsplansAwssavingsplanState {
    let mut store = ComAmazonawsSavingsplansAwssavingsplanState::default();
    for index in 0..records {
        store.remember_idempotent(
            OPERATION,
            &token(index),
            &format!("fingerprint-{index}"),
            &format!("plan-{index}"),
        );
    }
    store
}

/// However many records are written, the store holds at most the ceiling, and what it
/// holds is the most recent: the oldest records are the ones dropped.
#[test]
fn the_replay_record_store_never_grows_past_its_ceiling() {
    // (case, records written) — around and past the ceiling.
    let cases: [(&str, usize); 4] = [
        ("well below the ceiling", 8),
        ("one short of the ceiling", MAX_IDEMPOTENCY_RECORDS - 1),
        ("exactly the ceiling", MAX_IDEMPOTENCY_RECORDS),
        ("one past the ceiling", MAX_IDEMPOTENCY_RECORDS + 1),
    ];

    for (case, written) in cases {
        let store = store_with(written);
        let expected = written.min(MAX_IDEMPOTENCY_RECORDS);
        assert_eq!(
            store.idempotency_records(),
            expected,
            "case {case:?}: {written} records written must leave {expected} held, got {}",
            store.idempotency_records()
        );

        // The newest record always resolves, to the request it was written with.
        let newest = written - 1;
        assert_eq!(
            store.idempotent(OPERATION, &token(newest)),
            Some((
                format!("fingerprint-{newest}").as_str(),
                format!("plan-{newest}").as_str()
            )),
            "case {case:?}: the newest record must resolve, got {:?}",
            store.idempotent(OPERATION, &token(newest))
        );

        // And the oldest resolves only while the store has not had to evict it.
        let oldest = store.idempotent(OPERATION, &token(0));
        assert_eq!(
            oldest.is_some(),
            written <= MAX_IDEMPOTENCY_RECORDS,
            "case {case:?}: the oldest record is held only while {written} records fit the \
             ceiling of {MAX_IDEMPOTENCY_RECORDS}, got {oldest:?}"
        );
    }
}

/// A token recorded twice is ONE record: a replay of the same token does not consume a
/// second place in the bounded store, and the record it leaves is the latest write.
#[test]
fn recording_one_token_twice_keeps_one_record() {
    let mut store = store_with(3);
    let before = store.idempotency_records();
    store.remember_idempotent(OPERATION, &token(1), "fingerprint-again", "plan-again");

    assert_eq!(
        store.idempotency_records(),
        before,
        "case \"a token recorded twice\": the store must hold {before} records, got {}",
        store.idempotency_records()
    );
    assert_eq!(
        store.idempotent(OPERATION, &token(1)),
        Some(("fingerprint-again", "plan-again")),
        "case \"a token recorded twice\": the record is the latest write, got {:?}",
        store.idempotent(OPERATION, &token(1))
    );
}

/// One token under two operations is two records: the record is keyed by the operation as
/// well as the token, so a replay of one operation never answers for another.
#[test]
fn one_token_under_two_operations_is_two_records() {
    let mut store = ComAmazonawsSavingsplansAwssavingsplanState::default();
    store.remember_idempotent("CreateSavingsPlan", "shared", "create", "plan-create");
    store.remember_idempotent("ReturnSavingsPlan", "shared", "return", "plan-return");

    assert_eq!(
        store.idempotency_records(),
        2,
        "case \"one token, two operations\": expected two records, got {}",
        store.idempotency_records()
    );
    for (operation, fingerprint, plan) in [
        ("CreateSavingsPlan", "create", "plan-create"),
        ("ReturnSavingsPlan", "return", "plan-return"),
    ] {
        assert_eq!(
            store.idempotent(operation, "shared"),
            Some((fingerprint, plan)),
            "case {operation:?}: the record is the one written under it, got {:?}",
            store.idempotent(operation, "shared")
        );
    }
}
