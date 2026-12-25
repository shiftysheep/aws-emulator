// SPDX-License-Identifier: CC0-1.0

//! What a `Marker` this service cannot PLACE asks a cluster read for, and what a
//! `ClusterIdentifier` filter asks it for beside it — end to end over the awsQuery
//! wire.
//!
//! The RULE under test: the `Marker` of a paginated read is the opaque cursor a
//! previous page handed out, so a value this service never issued names no position
//! in the sequence — and what such a value gets is a property of the READ, not of
//! the cursor. `DescribeClusters` answers it as the sequence's empty END: HTTP 200
//! with an empty `Clusters` collection, the same page a cursor naming a position
//! past every stored cluster is served. The paginated reads recorded refusing one
//! keep refusing it with this service's invalid-marker sentence, which is what makes
//! this a per-operation attribute rather than one pager rule
//! (`crate::cluster_lifecycle` and the sibling suites pin that half).
//!
//! The rows differ along what the rule generalises over: HOW the value fails to be a
//! cursor this service issued (opaque text, a cursor whose tag does not match its
//! offset, a cursor of only one half, a value shaped like one but never handed out),
//! how many clusters the account holds, and — for the refusing half — which read
//! carries it. A cursor this read DID issue still resumes the walk, which is what
//! makes the empty page an answer about the cursor and not about the read.
//!
//! The `ClusterIdentifier` filter is driven beside it, because the two select the
//! same collection: an identifier naming a stored cluster is that one-cluster page,
//! and one naming nothing is the read's own not-found fault rather than an empty
//! page.

use crate::cluster_lifecycle::{all_text, invalid_marker_message, Answer, Emulator};

/// The code this service answers a parameter it cannot honour with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// Ask `DescribeClusters` with `marker` as its cursor.
async fn describe_from(emulator: &Emulator, marker: &str) -> Answer {
    emulator
        .call("DescribeClusters", &[("Marker", marker)])
        .await
}

/// The cluster identifiers a served page reports, in the order it reported them.
fn reported(answer: &Answer) -> Vec<String> {
    all_text(&answer.body, "ClusterIdentifier")
}

/// The values a caller can present that this service never issued as a cursor: they
/// differ in FORM, since the representation of a cursor is this service's own.
const UNPLACEABLE: [(&str, &str); 5] = [
    ("opaque text", "not-a-real-marker"),
    ("a cursor whose tag does not match its offset", "0.deadbeef"),
    ("the offset half alone", "7"),
    ("the tag half alone", ".0123abcd"),
    ("a cursor of another shape entirely", "eyJvZmZzZXQiOjB9"),
];

#[tokio::test]
async fn a_marker_describe_clusters_cannot_place_is_served_as_the_end_of_the_sequence() {
    let emulator = Emulator::new();

    // Driven against an empty account and against one holding clusters: the answer
    // is about the cursor, so neither the page nor the status follows what the
    // store holds.
    for (store_case, holding) in [
        ("an empty store", Vec::new()),
        (
            "a store holding clusters",
            vec!["marker-end-one", "marker-end-two"],
        ),
    ] {
        for identifier in &holding {
            let created = emulator.create_minimal(identifier).await;
            assert_eq!(
                created.status, 200,
                "case seed {identifier:?}: expected 200, got {} with body {}",
                created.status, created.body
            );
        }

        for (why, marker) in UNPLACEABLE {
            let case = format!("{why} against {store_case}");
            let answered = describe_from(&emulator, marker).await;
            assert_eq!(
                (answered.status, answered.error_code()),
                (200, None),
                "case {case:?}: expected the empty end of the sequence, got {} with body {}",
                answered.status,
                answered.body
            );
            assert!(
                reported(&answered).is_empty(),
                "case {case:?}: expected no cluster reported, got body {}",
                answered.body
            );
            assert!(
                answered.text("Marker").is_none(),
                "case {case:?}: expected no further page, got body {}",
                answered.body
            );
        }
    }

    // A cursor this read DID issue still resumes the walk where it left off, so the
    // empty page above is an answer about the cursor rather than about the read.
    let first = emulator
        .call("DescribeClusters", &[("MaxRecords", "20")])
        .await;
    assert_eq!(
        first.status, 200,
        "case the first page: expected 200, got {} with body {}",
        first.status, first.body
    );
    assert_eq!(
        reported(&first).len(),
        2,
        "case the first page: expected both clusters, got body {}",
        first.body
    );
}

#[tokio::test]
async fn the_cluster_identifier_filter_selects_the_cluster_it_names() {
    let emulator = Emulator::new();
    let held = "identifier-filter-held";
    let created = emulator.create_minimal(held).await;
    assert_eq!(
        created.status, 200,
        "case seed {held:?}: expected 200, got {} with body {}",
        created.status, created.body
    );

    // (case, the value, the status it earns, the error code beside it)
    let rows: [(&str, &str, u16, Option<&str>); 3] = [
        ("a stored cluster", held, 200, None),
        (
            "a well-formed identifier naming nothing",
            "identifier-filter-absent",
            404,
            Some("ClusterNotFound"),
        ),
        (
            "a value outside the identifier grammar",
            "Identifier_Filter_Bad",
            400,
            Some(INVALID_PARAMETER_VALUE),
        ),
    ];
    for (case, value, status, code) in rows {
        let answered = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", value)])
            .await;
        assert_eq!(
            (answered.status, answered.error_code().as_deref()),
            (status, code),
            "case {case:?}: expected {status} {code:?}, got {} with body {}",
            answered.status,
            answered.body
        );
        if code.is_none() {
            assert_eq!(
                reported(&answered),
                vec![held.to_string()],
                "case {case:?}: expected the one cluster it names, got body {}",
                answered.body
            );
        }
    }
}

#[tokio::test]
async fn the_reads_recorded_refusing_an_unplaceable_marker_still_refuse_it() {
    let emulator = Emulator::new();
    // The reads that page under the family's own window, each with the members it
    // needs to reach the pager at all.
    let refusing: [(&str, &[(&str, &str)]); 4] = [
        ("DescribeClusterVersions", &[]),
        ("DescribeClusterParameterGroups", &[]),
        ("DescribeEventSubscriptions", &[]),
        ("DescribeHsmConfigurations", &[]),
    ];
    for (action, extra) in refusing {
        for (why, marker) in UNPLACEABLE {
            let case = format!("{action} with {why}");
            let mut params: Vec<(&str, &str)> = vec![("Marker", marker)];
            params.extend_from_slice(extra);
            let answered = emulator.call(action, &params).await;
            assert_eq!(
                (answered.status, answered.error_code().as_deref()),
                (400, Some(INVALID_PARAMETER_VALUE)),
                "case {case:?}: expected 400 {INVALID_PARAMETER_VALUE}, got {} with body {}",
                answered.status,
                answered.body
            );
            assert_eq!(
                answered.text("Message").as_deref(),
                Some(invalid_marker_message(marker).as_str()),
                "case {case:?}: expected the invalid-marker sentence, got body {}",
                answered.body
            );
        }
    }
}
