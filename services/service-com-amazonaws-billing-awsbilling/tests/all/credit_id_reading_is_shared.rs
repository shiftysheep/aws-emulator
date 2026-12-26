// SPDX-License-Identifier: CC0-1.0

//! A stored `CreditId` is read as a number by ONE reading, whichever operation
//! reads it — end to end over the awsJson1_0 wire.
//!
//! One rule: a `creditId` IS the number its digits denote (the modelled
//! `CreditId` is `^[0-9]+$`, `@length(min: 1, max: 32)`, and
//! `GetCreditAllocationHistory$creditId` carries the same id as a `Long` —
//! `smithy_query(query="operation", operation="GetCreditAllocationHistory")`),
//! so every reader of a stored id in this crate compares two spellings of one id
//! as the numbers they denote, and no reader has a reading of its own.
//!
//! The two operations here are the two kinds of reader: the `creditId` FILTER of
//! `GetCreditAllocationHistory`, which selects the allocations of the credit a
//! `Long` names, and the `credit/{creditId}/{option}` preference key of
//! `UpdateBillingPreferences`, which resolves the credit a key names against the
//! stored credits. Both must answer for one stored credit whatever spelling that
//! credit is stored under, which is what pins them to the single reading.
//!
//! The rows span what the rule generalises over: how the STORED id is spelled
//! (plain, one leading zero, several, padded to the modelled length maximum),
//! the magnitude of the number it denotes (small, large, the largest a `Long`
//! holds), the sign of the filter, and whether the number names a credit at all.
//!
//! The wire harness (`call`, `emulator`, `reported`, `at`) is the one
//! `credit_allocation_history.rs` owns, and the credit builder is `credits.rs`'s.

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{CreditAllocation, CreditAmount};
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;
use smithy_server_runtime::MultiServiceRouter;

use crate::credit_allocation_history::{at, call, emulator, reported, EntryId, ACCOUNT_ID};
use crate::credits::{credit, seed};

/// The feature whose keys name one credit.
const FEATURE: &str = "CREDIT_PREFERENCE_OPTIONS";

/// The billing month every seeded allocation is applied in, and a month the
/// window below selects by its own first instant.
const BILLING_MONTH: &str = "2025-02";

/// A real Amazon Web Services service name, as the seeded allocation's
/// `appliedServiceName`.
const APPLIED_SERVICE_NAME: &str = "Amazon Simple Storage Service";

/// The longest `CreditId` the model admits (`@length(max: 32)`), spelled as the
/// number one padded with leading zeros.
const PADDED_TO_THE_MAXIMUM: &str = "00000000000000000000000000000001";

/// One row of the table: a stored credit, and the number its id denotes.
struct Row {
    case: &'static str,
    /// The spelling the STORE holds the credit and its allocation under.
    stored_id: &'static str,
    /// The number those digits denote — what a `Long` filter and a preference
    /// key name the same credit by.
    number: i64,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a plain id",
            stored_id: "7",
            number: 7,
        },
        Row {
            case: "an id with one leading zero",
            stored_id: "07",
            number: 7,
        },
        Row {
            case: "an id with several leading zeros",
            stored_id: "0042",
            number: 42,
        },
        Row {
            case: "an id padded to the modelled length maximum",
            stored_id: PADDED_TO_THE_MAXIMUM,
            number: 1,
        },
        Row {
            case: "a long id",
            stored_id: "900000000000000001",
            number: 900_000_000_000_000_001,
        },
        Row {
            // The largest number a credit id can denote: the id is carried as a
            // `Long`, so the ids this service can issue are the ones that type
            // holds.
            case: "the largest id a Long holds",
            stored_id: "9223372036854775807",
            number: i64::MAX,
        },
    ]
}

/// The allocation of `credit_id` the world under test holds: one application of
/// one credit, to one service, in one billing month.
fn allocation(credit_id: &str) -> CreditAllocation {
    CreditAllocation {
        credit_id: credit_id.to_string(),
        credit_amount: CreditAmount {
            currency_code: "USD".to_string(),
            currency_amount: "12.00".to_string(),
        },
        description: Some("shared credit, storage".to_string()),
        account_id: ACCOUNT_ID.to_string(),
        applied_service_name: APPLIED_SERVICE_NAME.to_string(),
        billing_month: BILLING_MONTH.to_string(),
        is_estimated_bill: false,
    }
}

/// The entry a read of the world holding `stored_id` must report for it.
fn entry(stored_id: &str) -> EntryId {
    (
        BILLING_MONTH.to_string(),
        stored_id.to_string(),
        APPLIED_SERVICE_NAME.to_string(),
    )
}

/// One router over ONE shared engine holding a credit stored under `stored_id`
/// and one allocation of it.
///
/// Credits and their applications are minted by AWS's billing systems rather
/// than by an API of this service, so the store is seeded the way those systems
/// would (the seam `credits.rs` and `credit_allocation_history.rs` use) and then
/// driven over the wire.
fn world(case: &str, stored_id: &str) -> MultiServiceRouter {
    let (router, engine) = emulator();
    seed(&engine, vec![credit(stored_id, ACCOUNT_ID)]);
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let recorded = state.lock().record_credit_allocation(allocation(stored_id));
    assert!(
        recorded,
        "case {case:?}: the seeded allocation of {stored_id:?} must fit in the store"
    );
    router
}

/// The entries `GetCreditAllocationHistory` reports for the whole seeded window,
/// optionally narrowed to one credit.
async fn history(router: &MultiServiceRouter, case: &str, filter: Option<i64>) -> Vec<EntryId> {
    let mut request = json!({
        "accountId": ACCOUNT_ID,
        "startDate": at(2025, 1, 1, 0),
        "endDate": at(2025, 3, 1, 0),
    });
    if let Some(credit_id) = filter {
        request["creditId"] = json!(credit_id);
    }
    let (status, body) = call(router, "GetCreditAllocationHistory", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 for filter {filter:?}, got {status} {body:?}"
    );
    reported(&body)
}

/// Set the `status` preference of the credit the `Long` `number` names, with the
/// id spelled as that number's own digits.
async fn set_credit_preference(router: &MultiServiceRouter, number: i64) -> (u16, Value) {
    call(
        router,
        "UpdateBillingPreferences",
        &json!({
            "feature": FEATURE,
            "billingPreferencesPerKey": [
                { "key": format!("credit/{number}/status"), "value": "DISABLED" },
            ],
        }),
    )
    .await
}

/// The preference keys the store holds for [`FEATURE`].
async fn stored_preference_keys(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "GetBillingPreferences",
        &json!({ "features": [FEATURE] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the preference read to answer, got {status} {body:?}"
    );
    body["billingPreferences"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| entry["key"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn the_modelled_credit_id_length_bound_is_what_the_padded_row_stands_for() {
    // The bound the padded row stands for, so a typo in it fails here rather than
    // silently testing another case. Source: the modelled `CreditId`,
    // `@length(min: 1, max: 32)` over `^[0-9]+$`.
    assert_eq!(
        PADDED_TO_THE_MAXIMUM.len(),
        32,
        "case \"the padded id\": expected a 32-character id, got {PADDED_TO_THE_MAXIMUM:?}"
    );
}

#[tokio::test]
async fn one_number_names_one_stored_credit_for_every_reader_of_a_credit_id() {
    for row in rows() {
        let Row {
            case,
            stored_id,
            number,
        } = row;
        let router = world(case, stored_id);

        // The whole window reports the seeded allocation however its id is
        // spelled: the filter is what the rule is about, not what is stored.
        assert_eq!(
            history(&router, case, None).await,
            vec![entry(stored_id)],
            "case {case:?}: expected the unfiltered read to report the seeded allocation"
        );

        // Reader one: the `creditId` filter names the stored credit by the
        // number its digits denote.
        assert_eq!(
            history(&router, case, Some(number)).await,
            vec![entry(stored_id)],
            "case {case:?}: expected the filter {number} to select the allocation of {stored_id:?}"
        );

        // A different number names a different credit, so it selects nothing —
        // the spelling is not what matched.
        let other = number - 1;
        assert_eq!(
            history(&router, case, Some(other)).await,
            Vec::new(),
            "case {case:?}: expected the filter {other} to select nothing"
        );

        // No credit id denotes a negative number, so a negative filter names
        // none.
        let negative = -number;
        assert_eq!(
            history(&router, case, Some(negative)).await,
            Vec::new(),
            "case {case:?}: expected the filter {negative} to select nothing"
        );

        // Reader two: a preference key naming the same number resolves to the
        // same stored credit, and the honoured key is stored under that
        // number's own spelling.
        let (status, body) = set_credit_preference(&router, number).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the preference key for {number} to be honoured, \
             got {status} {body:?}"
        );
        assert_eq!(
            stored_preference_keys(&router, case).await,
            vec![format!("credit/{number}/status")],
            "case {case:?}: expected one slot for the credit stored as {stored_id:?}"
        );
    }
}

#[tokio::test]
async fn a_stored_id_no_long_can_name_is_selected_by_no_filter() {
    // The other end of the one reading: a stored id outside what a `Long` can
    // carry, or outside the modelled `CreditId` shape altogether, denotes no
    // number a filter can name — so every filter selects nothing, while the
    // unfiltered read still reports the entry.
    for (case, stored_id) in [
        (
            // One past the largest number a `Long` holds.
            "a stored id past the Long range",
            "9223372036854775808",
        ),
        (
            // One character past the modelled `@length(max: 32)`, so it is no
            // `CreditId` at all.
            "a stored id past the modelled length maximum",
            "000000000000000000000000000000001",
        ),
    ] {
        let (router, engine) = emulator();
        let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
        let recorded = state.lock().record_credit_allocation(allocation(stored_id));
        assert!(
            recorded,
            "case {case:?}: the seeded allocation of {stored_id:?} must fit in the store"
        );

        assert_eq!(
            history(&router, case, None).await,
            vec![entry(stored_id)],
            "case {case:?}: expected the unfiltered read to report the seeded allocation"
        );
        for filter in [0, 1, i64::MAX, i64::MIN] {
            assert_eq!(
                history(&router, case, Some(filter)).await,
                Vec::new(),
                "case {case:?}: expected the filter {filter} to select nothing"
            );
        }
    }
}
