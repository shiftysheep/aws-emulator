// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two members a protected-query response states about HOW its
//! results are written and HOW LONG it took.
//!
//! Rule 1 — the S3 output configuration a protected query reports states the single-file
//! output in force: the flag the configuration named, else the default the service writes
//! results under, never an absent member. Absent and false are different values to a client,
//! so a query whose configuration did not ask for single-file output reports the explicit
//! false.
//!
//! Rule 2 — a protected query reports `statistics.totalDurationInMillis`, the milliseconds
//! from its creation until it stopped being processed, on every read once it has settled,
//! however it settled; while it is still being processed it has no duration to report and
//! reports none.
//!
//! Each table varies what the rules generalise over: for rule 1 whether the configuration
//! named the flag and to what, whether it came from the call or the membership's stored
//! default, and which output configuration carries the S3 location; for rule 2 which terminal
//! status the query settled in. Each row is checked on every operation that reports a
//! protected query — the start, the read and the update — so the recorded case is one row of
//! one column.
//!
//! When a row needs the query in a particular status, it MOVES the instant the clock owes the
//! transition rather than racing it, and where a transition has to land the test polls for the
//! condition under a generous deadline.
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production
//! router uses.

use serde_json::{json, Value};
use service_com_amazonaws_cleanrooms_awsbastioncontrolplaneservicelambda::state as cleanrooms_state;

use super::cleanrooms_collaboration_lifecycle::{account_id, minimal_collaboration, Emulator};
use super::protected_queries::{
    get_query, join, minimal_query, poll_until_terminal, simple_membership, start_query,
    total_duration_in_millis,
};
use super::protected_query_cancellation::{
    defer_owed_transition, owe_transition_now, update_query,
};

/// A `StartProtectedQuery` body whose results go to one S3 location, with
/// `singleFileOutput` named only when `flag` says so.
fn query_to_s3(flag: Option<bool>) -> Value {
    let mut s3 = json!({ "resultFormat": "CSV", "bucket": "single-file-results" });
    if let Some(flag) = flag {
        s3["singleFileOutput"] = json!(flag);
    }
    let mut body = minimal_query();
    body["resultConfiguration"] = json!({ "outputConfiguration": { "s3": s3 } });
    body
}

/// A `StartProtectedQuery` body that DISTRIBUTES its results, so the S3 location sits inside
/// a location list beside a member location.
fn query_to_distribution(flag: Option<bool>) -> Value {
    let mut s3 = json!({ "resultFormat": "PARQUET", "bucket": "distributed-results" });
    if let Some(flag) = flag {
        s3["singleFileOutput"] = json!(flag);
    }
    let mut body = minimal_query();
    body["resultConfiguration"] = json!({
        "outputConfiguration": {
            "distribute": {
                "locations": [{ "s3": s3 }, { "member": { "accountId": account_id() } }],
            },
        },
    });
    body
}

/// A `CreateMembership` body carrying a stored default result configuration, with
/// `singleFileOutput` named only when `flag` says so.
fn membership_defaulting_to_s3(flag: Option<bool>) -> Value {
    let mut s3 = json!({ "resultFormat": "CSV", "bucket": "membership-default-results" });
    if let Some(flag) = flag {
        s3["singleFileOutput"] = json!(flag);
    }
    json!({
        "defaultResultConfiguration": {
            "outputConfiguration": { "s3": s3 },
            "roleArn": "arn:aws:iam::000000000000:role/clean-rooms-results",
        },
    })
}

/// The S3 output configuration a query reports directly under its result configuration.
fn direct_s3(query: &Value) -> Value {
    query["resultConfiguration"]["outputConfiguration"]["s3"].clone()
}

/// The S3 output configuration a query that distributes its results reports as the first of
/// its locations.
fn distributed_s3(query: &Value) -> Value {
    query["resultConfiguration"]["outputConfiguration"]["distribute"]["locations"][0]["s3"].clone()
}

/// One row of the single-file-output table.
struct FlagCase {
    label: &'static str,
    /// Extra members for the `CreateMembership` body — a row that tests the fallback puts the
    /// membership's `defaultResultConfiguration` here.
    membership: fn() -> Value,
    /// The `StartProtectedQuery` body this row sends.
    request: fn() -> Value,
    /// The flag every response must state.
    expected: bool,
    /// Where the reported S3 output configuration sits in the response.
    s3: fn(&Value) -> Value,
}

fn flag_cases() -> Vec<FlagCase> {
    vec![
        FlagCase {
            label: "the call's s3 configuration names no flag",
            membership: || json!({}),
            request: || query_to_s3(None),
            expected: cleanrooms_state::DEFAULT_SINGLE_FILE_OUTPUT,
            s3: direct_s3,
        },
        FlagCase {
            label: "the call asks for one file",
            membership: || json!({}),
            request: || query_to_s3(Some(true)),
            expected: true,
            s3: direct_s3,
        },
        FlagCase {
            label: "the call asks for multiple files",
            membership: || json!({}),
            request: || query_to_s3(Some(false)),
            expected: false,
            s3: direct_s3,
        },
        FlagCase {
            label: "the membership's stored default names no flag",
            membership: || membership_defaulting_to_s3(None),
            request: minimal_query,
            expected: cleanrooms_state::DEFAULT_SINGLE_FILE_OUTPUT,
            s3: direct_s3,
        },
        FlagCase {
            label: "the membership's stored default asks for one file",
            membership: || membership_defaulting_to_s3(Some(true)),
            request: minimal_query,
            expected: true,
            s3: direct_s3,
        },
        FlagCase {
            label: "a distributed location's s3 configuration names no flag",
            membership: || json!({}),
            request: || query_to_distribution(None),
            expected: cleanrooms_state::DEFAULT_SINGLE_FILE_OUTPUT,
            s3: distributed_s3,
        },
        FlagCase {
            label: "a distributed location asks for one file",
            membership: || json!({}),
            request: || query_to_distribution(Some(true)),
            expected: true,
            s3: distributed_s3,
        },
    ]
}

/// The flag `s3` states, which must be the one in force rather than an absent member.
fn assert_flag(label: &str, reported_by: &str, expected: bool, s3: &Value) {
    assert_eq!(
        s3["singleFileOutput"],
        json!(expected),
        "case {label:?}: {reported_by} must state singleFileOutput {expected}, got {s3}"
    );
}

#[tokio::test]
async fn every_protected_query_response_states_the_single_file_output_in_force() {
    let emulator = Emulator::new();

    for (row, case) in flag_cases().into_iter().enumerate() {
        let label = case.label;
        let membership = join(
            &emulator,
            minimal_collaboration(&format!("single-file-{row}")),
            (case.membership)(),
        )
        .await;
        let membership_id = membership["id"].as_str().expect("membership id").to_string();

        let (status, started) = start_query(&emulator, &membership_id, (case.request)()).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected StartProtectedQuery 200, got {status} with {started}"
        );
        let query_id = started["protectedQuery"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no protectedQuery.id in {started}"))
            .to_string();
        assert_flag(
            label,
            "StartProtectedQuery",
            case.expected,
            &(case.s3)(&started["protectedQuery"]),
        );
        // The run the clock owes is parked, so every read below reports the query as this
        // row left it instead of racing that transition.
        defer_owed_transition(&emulator, &membership_id, &query_id);

        let (status, fetched) = get_query(&emulator, &membership_id, &query_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetProtectedQuery 200, got {status} with {fetched}"
        );
        assert_flag(
            label,
            "GetProtectedQuery",
            case.expected,
            &(case.s3)(&fetched["protectedQuery"]),
        );

        let (status, updated) = update_query(
            &emulator,
            &membership_id,
            &query_id,
            cleanrooms_state::PROTECTED_QUERY_STATUS_CANCELLED,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected UpdateProtectedQuery 200, got {status} with {updated}"
        );
        assert_flag(
            label,
            "UpdateProtectedQuery",
            case.expected,
            &(case.s3)(&updated["protectedQuery"]),
        );

        // And on the settled query, which is what a client that polls to the end reads.
        owe_transition_now(&emulator, &membership_id, &query_id);
        let settled = poll_until_terminal(&emulator, &membership_id, &query_id).await;
        assert_flag(
            label,
            "the settled query",
            case.expected,
            &(case.s3)(&settled),
        );
    }
}

/// How a row drives its query to a settled status.
#[derive(Debug, Clone, Copy)]
enum Settle {
    /// A caller cancelled it, so the run it was waiting on was abandoned.
    Cancelled,
    /// The run the clock owed it happened and the engine refused the statement.
    Failed,
}

/// One row of the "a settled query reports its duration" table.
struct StatisticsCase {
    label: &'static str,
    settle: Settle,
    /// The `ProtectedQueryStatus` the row's query settles in.
    settled_in: &'static str,
}

fn statistics_cases() -> Vec<StatisticsCase> {
    vec![
        StatisticsCase {
            label: "a query a caller cancelled",
            settle: Settle::Cancelled,
            settled_in: cleanrooms_state::PROTECTED_QUERY_STATUS_CANCELLED,
        },
        StatisticsCase {
            label: "a query whose statement the engine refused",
            settle: Settle::Failed,
            settled_in: cleanrooms_state::PROTECTED_QUERY_STATUS_FAILED,
        },
    ]
}

#[tokio::test]
async fn a_protected_query_reports_the_duration_it_occupied_once_it_has_settled() {
    let emulator = Emulator::new();
    let membership = simple_membership(&emulator, "query-statistics").await;
    let membership_id = membership["id"].as_str().expect("membership id").to_string();

    for case in statistics_cases() {
        let label = case.label;
        let (status, started) = start_query(&emulator, &membership_id, minimal_query()).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected StartProtectedQuery 200, got {status} with {started}"
        );
        let query_id = started["protectedQuery"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no protectedQuery.id in {started}"))
            .to_string();
        // Nothing has stopped being processed yet, so there is no duration to report.
        assert!(
            started["protectedQuery"].get("statistics").is_none(),
            "case {label:?}: a query the service has accepted but not finished reports no \
             statistics, got {started}"
        );
        defer_owed_transition(&emulator, &membership_id, &query_id);

        if let Settle::Cancelled = case.settle {
            let (status, cancelling) = update_query(
                &emulator,
                &membership_id,
                &query_id,
                cleanrooms_state::PROTECTED_QUERY_STATUS_CANCELLED,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected UpdateProtectedQuery 200, got {status} with {cancelling}"
            );
            // A query being cancelled is still being processed, so it has not completed and
            // reports no duration yet.
            assert!(
                cancelling["protectedQuery"].get("statistics").is_none(),
                "case {label:?}: a query that is still being cancelled reports no statistics, \
                 got {cancelling}"
            );
        }

        owe_transition_now(&emulator, &membership_id, &query_id);
        let settled = poll_until_terminal(&emulator, &membership_id, &query_id).await;
        assert_eq!(
            settled["status"].as_str(),
            Some(case.settled_in),
            "case {label:?}: expected the query to settle in {}, got {settled}",
            case.settled_in
        );
        let duration = total_duration_in_millis(label, &settled);
        assert!(
            duration > 0,
            "case {label:?}: a settled query reports the time it occupied, got {settled}"
        );

        // The duration is the STORED outcome of the query, not something a read decides: a
        // second read reports the same one.
        let (status, again) = get_query(&emulator, &membership_id, &query_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetProtectedQuery 200, got {status} with {again}"
        );
        assert_eq!(
            total_duration_in_millis(label, &again["protectedQuery"]),
            duration,
            "case {label:?}: a later read reports the same duration, got {again}"
        );

        if let Settle::Cancelled = case.settle {
            // The model marks the update idempotent, so the repeated request on the settled
            // query reports the same record — statistics and all.
            let (status, repeated) = update_query(
                &emulator,
                &membership_id,
                &query_id,
                cleanrooms_state::PROTECTED_QUERY_STATUS_CANCELLED,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected UpdateProtectedQuery 200, got {status} with {repeated}"
            );
            assert_eq!(
                repeated["protectedQuery"], again["protectedQuery"],
                "case {label:?}: the repeat reports the settled query unchanged, got {repeated}"
            );
        }
    }
}
