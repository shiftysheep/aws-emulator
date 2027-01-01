// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the sentences this front door refuses a PAGING ARGUMENT with: a
//! `MaxRecords` outside its published window, and a `Marker` the report never issued.
//!
//! The first rule: every paginated report of this front door publishes "Constraints: Minimum
//! 20, maximum 100" on its own `MaxRecords` member, and a value outside that window is refused
//! with the Query API's `InvalidParameterValue` carrying ONE sentence pair —
//! `Invalid value <n> for MaxRecords. Must be between <low> and <high>` — whose variable parts
//! are the value the REQUEST carried and the bounds the member publishes. A client that
//! distinguishes a paging-argument refusal from the other causes of `InvalidParameterValue` by
//! matching that text exactly finds it. Amazon RDS does not END that pair alike on every
//! report: the DB cluster SNAPSHOT report's recorded refusal closes with a terminal period and
//! every other recorded one closes at the maximum, so each report is asserted against the text
//! IT states.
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
//!
//! The third: the DB CLUSTER report places a `Marker` by its own KEY ORDER instead, so a token
//! naming a key it does not hold still names the stretch of that order after it — the clusters
//! beyond that key, and the EMPTY page with no marker for a key past every cluster — while a
//! token that is no token of this front door at all is still refused. Such a token carries no
//! state and leaves none: the listing that follows it reports what it did before, over the rows
//! spanning the token forms a client carries into a listing it never came from.

use service_com_amazonaws_rds_amazonrdsv19::state::{encode_marker, MAX_RECORDS_RANGE};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, emulator, expect_error, expect_ok, optional_text, text, texts, wait_for_settle,
};

/// How this front door words a `MaxRecords` outside the window: fixed text around the value
/// the request sent and the bounds the member publishes, closed by the ending the report
/// states.
fn out_of_range_message(value: i32, ending: &str) -> String {
    format!(
        "Invalid value {value} for MaxRecords. Must be between {} and {}{ending}",
        MAX_RECORDS_RANGE.start(),
        MAX_RECORDS_RANGE.end()
    )
}

/// The reports the window is asserted over, each with the ending ITS recorded refusal closes
/// the sentence pair with: each publishes the same `MaxRecords` constraint, so each answers
/// the same sentence up to that ending.
const REPORTS: &[(&str, &str)] = &[
    ("DescribeDBClusterSnapshots", "."),
    ("DescribeDBClusters", ""),
    ("DescribeDBInstances", ""),
    ("DescribeDBEngineVersions", ""),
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

    for (action, ending) in REPORTS {
        for (label, value) in values {
            let case = format!("{action} with MaxRecords {label}");
            let body = expect_error(
                &case,
                call(&router, action, &[("MaxRecords", value.to_string())]).await,
                400,
                "InvalidParameterValue",
            );
            let message = text(&body, "Message");
            let expected = out_of_range_message(*value, ending);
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

    for (action, _ending) in REPORTS {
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

/// The sentence the DB cluster report words a token it cannot place AT ALL with: entirely
/// fixed text, naming the two ways to ask again and nothing of the token.
const UNPLACEABLE_TOKEN: &str = "Invalid marker. Please use the marker returned from a prior \
                                request or omit the marker parameter.";

/// The clusters the DB cluster report below holds, in the order it serves them (the
/// identifier is "stored as a lowercase string", and the report is in that order).
const MARKER_CLUSTERS: [&str; 3] = [
    "emu-marker-cluster-a",
    "emu-marker-cluster-b",
    "emu-marker-cluster-c",
];

/// An emulator holding [`MARKER_CLUSTERS`].
async fn seeded_clusters() -> MultiServiceRouter {
    let router = emulator();
    for cluster in MARKER_CLUSTERS {
        expect_ok(
            cluster,
            call(
                &router,
                "CreateDBCluster",
                &[
                    ("DBClusterIdentifier", cluster),
                    ("Engine", "aurora-mysql"),
                ],
            )
            .await,
        );
    }
    wait_for_settle();
    router
}

/// RULE: the DB CLUSTER report places a `Marker` in its own KEY ORDER — the page is the
/// clusters BEYOND the key the token carries, whether or not the report still holds a cluster
/// of that key — so a token it never issued is served rather than refused, and one naming a key
/// past every cluster answers the empty page with no `Marker` to follow.
///
/// The rows span where the key the token names falls in that order: before every cluster,
/// exactly on one the report holds, between two of them, and past them all.
#[tokio::test]
async fn a_marker_the_cluster_report_never_issued_resumes_in_key_order() {
    let router = seeded_clusters().await;

    // (case, the key the token names, the clusters due after it)
    let rows: [(&str, &str, &[&str]); 5] = [
        ("a key before every cluster", "emu-marker-cluster-", &MARKER_CLUSTERS[..]),
        ("the key of the first cluster", MARKER_CLUSTERS[0], &MARKER_CLUSTERS[1..]),
        (
            "a key between the first and the second",
            "emu-marker-cluster-a~",
            &MARKER_CLUSTERS[1..],
        ),
        ("the key of the last cluster", MARKER_CLUSTERS[2], &[]),
        ("a key past every cluster", "zzz-no-such-cluster", &[]),
    ];

    for (case, key, beyond) in rows {
        let body = expect_ok(
            case,
            call(
                &router,
                "DescribeDBClusters",
                &[("Marker", encode_marker(key).as_str())],
            )
            .await,
        );
        let served = texts(&body, "DBClusterIdentifier");
        let expected: Vec<String> = beyond.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            served, expected,
            "case {case:?}: expected the clusters beyond {key:?}, got {served:?}"
        );
        let marker = optional_text(&body, "Marker");
        assert_eq!(
            marker, None,
            "case {case:?}: a page that leaves nothing behind owes no Marker, got {marker:?}"
        );
    }

    // A token this front door's codec could not have produced names no position in any order,
    // and is refused rather than resynchronised to the first page.
    for token in ["!!!!", "not-a-token", "/////w=="] {
        let case = format!("a token that is no token of this front door: {token:?}");
        let body = expect_error(
            &case,
            call(&router, "DescribeDBClusters", &[("Marker", token)]).await,
            400,
            "InvalidParameterValue",
        );
        let message = text(&body, "Message");
        let expected = UNPLACEABLE_TOKEN;
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE: a `Marker` the DB cluster report never issued carries no state and leaves none — the
/// stray token is read as a position in the report's order, and the next listing of the same
/// filter reports what it did before, so a caller resuming an enumeration from a token it
/// inherited reads an ordinary page rather than a refusal and can carry on.
///
/// The rows span the token forms a client really carries into a listing it never came from: one
/// no page of this front door ever issued, one issued for a record of ANOTHER report, and one
/// naming a cluster this report has since been asked to delete.
#[tokio::test]
async fn a_stray_marker_leaves_the_cluster_report_as_it_found_it() {
    let router = seeded_clusters().await;
    // The report the rows below resume: narrowed by a filter to ONE of the clusters, which is
    // what a client enumerating its own resource does.
    let subject = MARKER_CLUSTERS[1];
    let filtered: [(&str, &str); 2] = [
        ("Filters.Filter.1.Name", "db-cluster-id"),
        ("Filters.Filter.1.Values.Value.1", subject),
    ];

    // (case, the key the stray token names, the filtered report's clusters beyond it)
    let mut rows: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "a token no page of this listing ever issued",
            "a-token-this-listing-never-issued".to_string(),
            vec![subject],
        ),
        (
            "a token naming a key past the filtered report",
            "zzz-no-such-cluster".to_string(),
            Vec::new(),
        ),
        (
            "a token issued for a record of another report",
            SNAPSHOT_CLUSTER.to_string(),
            Vec::new(),
        ),
    ];

    // A cluster the report held when the token was issued and holds no longer: the token still
    // names the stretch of the order after that key.
    let retired = MARKER_CLUSTERS[0];
    expect_ok(
        "retiring the cluster the last token was issued for",
        call(
            &router,
            "DeleteDBCluster",
            &[
                ("DBClusterIdentifier", retired),
                ("SkipFinalSnapshot", "true"),
            ],
        )
        .await,
    );
    wait_for_settle();
    rows.push((
        "a token issued before the cluster it named was deleted",
        retired.to_string(),
        vec![subject],
    ));

    for (case, key, beyond) in rows {
        let mut params: Vec<(&str, String)> = filtered
            .iter()
            .map(|(name, value)| (*name, (*value).to_string()))
            .collect();
        params.push(("Marker", encode_marker(&key)));
        let body = expect_ok(case, call(&router, "DescribeDBClusters", &params).await);
        let served = texts(&body, "DBClusterIdentifier");
        let expected: Vec<String> = beyond.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            served, expected,
            "case {case:?}: expected the filtered clusters beyond {key:?}, got {served:?}"
        );
        let marker = optional_text(&body, "Marker");
        assert_eq!(
            marker, None,
            "case {case:?}: a page that leaves nothing behind owes no Marker, got {marker:?}"
        );

        // The stray token left nothing behind: the same filtered listing, asked for a page the
        // member publishes, still reports the caller's cluster.
        let mut again: Vec<(&str, String)> = filtered
            .iter()
            .map(|(name, value)| (*name, (*value).to_string()))
            .collect();
        again.push(("MaxRecords", MAX_RECORDS_RANGE.start().to_string()));
        let body = expect_ok(case, call(&router, "DescribeDBClusters", &again).await);
        let served = texts(&body, "DBClusterIdentifier");
        assert_eq!(
            served,
            vec![subject.to_string()],
            "case {case:?}: after the stray token the filtered listing still reports the \
             cluster, got {served:?}"
        );
        let marker = optional_text(&body, "Marker");
        assert_eq!(
            marker, None,
            "case {case:?}: the whole filtered report fits one page, got {marker:?}"
        );
    }
}
