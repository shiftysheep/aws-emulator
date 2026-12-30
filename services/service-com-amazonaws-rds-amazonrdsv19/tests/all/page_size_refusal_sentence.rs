// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the sentences this front door refuses a PAGING ARGUMENT with: a
//! `MaxRecords` outside its published window, and a `Marker` the report never issued.
//!
//! The first rule: every paginated report of this front door publishes "Constraints: Minimum
//! 20, maximum 100" on its own `MaxRecords` member, and a value outside that window is refused
//! with the Query API's `InvalidParameterValue` carrying ONE complete sentence pair —
//! `Invalid value <n> for MaxRecords. Must be between <low> and <high>.` — whose fixed text
//! ends in a terminal period and whose variable parts are the value the REQUEST carried and
//! the bounds the member publishes. A client that distinguishes a paging-argument refusal from
//! the other causes of `InvalidParameterValue` by matching that text exactly finds it.
//!
//! The second: a `Marker` names the LAST record a page of that report served, so a token whose
//! key the report does not hold names no position in it and is refused rather than answered
//! with an empty page — and the DB cluster snapshot report words that refusal by NAMING the
//! token it could not place, decoded, before the two ways to ask again.
//!
//! The tables span what the rules generalise over: for the page size, the reports the window
//! belongs to (a snapshot report, a cluster report, an instance report and a catalogue report)
//! and the values on both sides of the window, beside each published bound itself and one step
//! inside, which are served; for the marker, the shapes a token that names no record takes (a
//! key the report never held, the key of another report's record, bytes that decode to no key
//! at all) beside a token naming a record the report DOES hold, which resumes it.

use service_com_amazonaws_rds_amazonrdsv19::state::{encode_marker, MAX_RECORDS_RANGE};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text, texts, wait_for_settle};

/// How this front door words a `MaxRecords` outside the window: fixed text around the value
/// the request sent and the bounds the member publishes, ending in a period.
fn out_of_range_message(value: i32) -> String {
    format!(
        "Invalid value {value} for MaxRecords. Must be between {} and {}.",
        MAX_RECORDS_RANGE.start(),
        MAX_RECORDS_RANGE.end()
    )
}

/// The reports the window is asserted over: each publishes the same `MaxRecords` constraint,
/// so each answers the same sentence.
const REPORTS: &[&str] = &[
    "DescribeDBClusterSnapshots",
    "DescribeDBClusters",
    "DescribeDBInstances",
    "DescribeDBEngineVersions",
];

/// RULE: a `MaxRecords` outside the published window is refused with `InvalidParameterValue`
/// and the complete sentence pair, whichever report it was sent to.
#[tokio::test]
async fn a_page_size_outside_the_published_window_is_refused_by_one_sentence() {
    let router = emulator();
    let low = *MAX_RECORDS_RANGE.start();
    let high = *MAX_RECORDS_RANGE.end();

    // (case, the value sent) — both sides of the window, and the two values that name no
    // page at all.
    let values: &[(&str, i32)] = &[
        ("one below the published minimum", low - 1),
        ("zero", 0),
        ("a negative page size", -1),
        ("one above the published maximum", high + 1),
    ];

    for action in REPORTS {
        for (label, value) in values {
            let case = format!("{action} with MaxRecords {label}");
            let body = expect_error(
                &case,
                call(&router, action, &[("MaxRecords", value.to_string())]).await,
                400,
                "InvalidParameterValue",
            );
            let message = text(&body, "Message");
            let expected = out_of_range_message(*value);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE: a `MaxRecords` INSIDE the window is served, which is what makes the refusals above
/// about the window rather than about the member.
#[tokio::test]
async fn a_page_size_inside_the_published_window_is_served() {
    let router = emulator();
    let low = *MAX_RECORDS_RANGE.start();
    let high = *MAX_RECORDS_RANGE.end();

    for action in REPORTS {
        for (label, value) in [
            ("the published minimum", low),
            ("one inside the minimum", low + 1),
            ("one inside the maximum", high - 1),
            ("the published maximum", high),
        ] {
            let case = format!("{action} with MaxRecords {label}");
            expect_ok(
                &case,
                call(&router, action, &[("MaxRecords", value.to_string())]).await,
            );
        }
    }
}

/// How the DB cluster snapshot report words a `Marker` it could not place: fixed text around
/// the token it names, and the two ways to ask again.
fn invalid_marker_message(named: &str) -> String {
    format!(
        "Invalid marker: {named}. Please use the marker returned from the prior request or \
         omit the marker parameter."
    )
}

/// The cluster the snapshots below are taken of.
const SNAPSHOT_CLUSTER: &str = "emu-paging-marker-cluster";

/// The snapshots the report under test holds, in the order it serves them (the identifier is
/// "stored as a lowercase string", and the report is in that order).
const SNAPSHOTS: [&str; 3] = [
    "emu-paging-marker-snap-1",
    "emu-paging-marker-snap-2",
    "emu-paging-marker-snap-3",
];

/// An emulator holding a cluster with [`SNAPSHOTS`] taken of it.
async fn seeded_snapshots() -> MultiServiceRouter {
    let router = emulator();
    expect_ok(
        "the cluster the snapshots are taken of",
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", SNAPSHOT_CLUSTER),
                ("Engine", "aurora-mysql"),
            ],
        )
        .await,
    );
    wait_for_settle();
    for snapshot in SNAPSHOTS {
        expect_ok(
            snapshot,
            call(
                &router,
                "CreateDBClusterSnapshot",
                &[
                    ("DBClusterSnapshotIdentifier", snapshot),
                    ("DBClusterIdentifier", SNAPSHOT_CLUSTER),
                ],
            )
            .await,
        );
    }
    wait_for_settle();
    router
}

/// RULE: a `Marker` naming no record of the report names no position in it and is refused,
/// with the sentence that names the token it could not place.
#[tokio::test]
async fn a_marker_the_snapshot_report_never_issued_is_refused_naming_it() {
    let router = seeded_snapshots().await;

    // (case, the token as sent, the spelling the sentence names it by). The rows span a key
    // the report never held, the key of a record of ANOTHER report of this front door, and
    // bytes that are no key at all — which the sentence can only name as they were sent.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a key the report never held",
            encode_marker("emu-paging-marker-snap-9"),
            "emu-paging-marker-snap-9".to_string(),
        ),
        (
            "the key of another report's record",
            encode_marker(SNAPSHOT_CLUSTER),
            SNAPSHOT_CLUSTER.to_string(),
        ),
        (
            "a key one character past the last record",
            encode_marker("emu-paging-marker-snap-3~"),
            "emu-paging-marker-snap-3~".to_string(),
        ),
        (
            "bytes that are no key at all",
            "not-a-token".to_string(),
            "not-a-token".to_string(),
        ),
    ];

    for (case, token, named) in rows {
        let body = expect_error(
            case,
            call(
                &router,
                "DescribeDBClusterSnapshots",
                &[
                    ("DBClusterIdentifier", SNAPSHOT_CLUSTER),
                    ("Marker", token.as_str()),
                ],
            )
            .await,
            400,
            "InvalidParameterValue",
        );
        let message = text(&body, "Message");
        let expected = invalid_marker_message(&named);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE: a `Marker` naming a record the report DOES hold resumes it beyond that record, which
/// is what makes the refusals above about the token rather than about the member.
#[tokio::test]
async fn a_marker_naming_a_record_the_snapshot_report_holds_resumes_beyond_it() {
    let router = seeded_snapshots().await;

    // (case, the record the token names, the records due after it).
    for (case, named, beyond) in [
        ("the first record", SNAPSHOTS[0], &SNAPSHOTS[1..]),
        ("the record before last", SNAPSHOTS[1], &SNAPSHOTS[2..]),
        ("the last record", SNAPSHOTS[2], &SNAPSHOTS[3..]),
    ] {
        let body = expect_ok(
            case,
            call(
                &router,
                "DescribeDBClusterSnapshots",
                &[
                    ("DBClusterIdentifier", SNAPSHOT_CLUSTER),
                    ("Marker", encode_marker(named).as_str()),
                ],
            )
            .await,
        );
        let served = texts(&body, "DBClusterSnapshotIdentifier");
        let expected: Vec<String> = beyond.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            served, expected,
            "case {case:?}: expected the records beyond {named:?}, got {served:?}"
        );
    }
}
