// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ROWS `GetPackageVersionHistory` serves, driven as real
//! restJson1 requests through the router.
//!
//! RULE: every `PackageVersionHistory` row is a projection of ONE stored revision of
//! the package — its `CreatedAt` is the instant THAT revision was recorded, so the
//! stamps run down a newest-first history and the head and tail of the history are the
//! `LastUpdatedAt` and `CreatedAt` the package's own record reports — and its
//! `CommitMessage` is written on EVERY row, as the text the revision was recorded with
//! and as an explicit null where that revision carries none, so a client reads the
//! member off the row instead of having to tell an absent member from a null one.
//!
//! The members asserted are `PackageVersionHistory`'s and `PackageDetails`'s own:
//!
//! ```text
//! smithy_query(query="shape",shape="PackageVersionHistory,PackageDetails",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```
//!
//! The rows differ along what the rule generalises over: whether the package is one the
//! SERVICE publishes or one this account created, how many revisions it has (one,
//! two, several), and whether each revision was recorded with a message, with an empty
//! message or with none at all.

use serde_json::{json, Value};
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state::published_packages;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every row is signed for.
const REGION: &str = "us-west-2";

/// `GetPackageVersionHistory` for one package.
async fn history(router: &MultiServiceRouter, package_id: &str) -> Answer {
    call_in(
        router,
        REGION,
        "GET",
        &format!("/2015-01-01/packages/{package_id}/history"),
        None,
    )
    .await
}

/// `DescribePackages` narrowed to one package.
async fn described(router: &MultiServiceRouter, package_id: &str, case: &str) -> Value {
    let answer = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages/describe",
        Some(&json!({"Filters": [{"Name": "PackageID", "Value": [package_id]}]})),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the describe must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer.at(case, "/PackageDetailsList/0").clone()
}

/// The rows of an accepted history read.
fn rows(answer: &Answer, case: &str) -> Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the history must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer
        .at(case, "/PackageVersionHistoryList")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: PackageVersionHistoryList is not a list, got {}",
                answer.body
            )
        })
        .clone()
}

/// The stamp a record reports under `member`, as seconds since the epoch.
fn stamp(record: &Value, member: &str, case: &str) -> f64 {
    record
        .pointer(&format!("/{member}"))
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: no numeric {member} in {record}"))
}

/// Assert `member` is WRITTEN on `record` — present, whether or not it holds a value —
/// and answer what it holds.
fn written<'a>(record: &'a Value, member: &str, case: &str) -> &'a Value {
    record.get(member).unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be written on every row, got {record}")
    })
}

/// Create one package and answer the id the service minted for it.
async fn created(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages",
        Some(&json!({
            "PackageName": name,
            "PackageType": "TXT-DICTIONARY",
            "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": format!("{name}/v1.txt")}
        })),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: the create must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer.text(name, "/PackageDetails/PackageID")
}

/// Import the package's next revision, under `message` where the row carries one.
async fn revised(
    router: &MultiServiceRouter,
    package_id: &str,
    ordinal: usize,
    message: Option<&str>,
    case: &str,
) {
    let mut body = json!({
        "PackageID": package_id,
        "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": format!("v{ordinal}.txt")}
    });
    if let Some(message) = message {
        body["CommitMessage"] = json!(message);
    }
    let answer = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages/update",
        Some(&body),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the update must answer 200, got {} {}",
        answer.status, answer.body
    );
}

/// RULE, on the packages the SERVICE publishes: each row carries that revision's own
/// stamp — distinct and decreasing down a newest-first history, with the head equal to
/// the package's `LastUpdatedAt` and the tail to its `CreatedAt` — and every row carries
/// `CommitMessage`, null where the revision was published with no note.
#[tokio::test]
async fn a_published_package_reports_one_row_per_revision_with_that_revisions_stamp() {
    let router = router();
    let catalog = published_packages();
    assert!(
        !catalog.is_empty(),
        "the service must publish a catalog at all, got {catalog:?}"
    );

    for package in &catalog {
        let case = format!("the published package {}", package.package_id);
        let read = history(&router, &package.package_id).await;
        let listed = rows(&read, &case);
        assert_eq!(
            listed.len(),
            package.versions.len(),
            "case {case:?}: expected one row per stored revision, got {listed:?}"
        );

        // The stored revisions, newest first — the order the history reports them in.
        for (index, (row, revision)) in listed
            .iter()
            .zip(package.versions.iter().rev())
            .enumerate()
        {
            let case = format!("{case}, row {index}");
            assert_eq!(
                row.pointer("/PackageVersion").and_then(Value::as_str),
                Some(revision.version.as_str()),
                "case {case:?}: expected the stored revision's own label, got {row}"
            );
            match &revision.commit_message {
                None => assert!(
                    written(row, "CommitMessage", &case).is_null(),
                    "case {case:?}: a revision with no message writes the member as a null, got \
                     {row}"
                ),
                Some(message) => assert_eq!(
                    written(row, "CommitMessage", &case),
                    &json!(message),
                    "case {case:?}: expected the stored message, got {row}"
                ),
            }
        }

        // Distinct and decreasing: each row is a different revision, so no two rows
        // share one stamp.
        let stamps: Vec<f64> = listed
            .iter()
            .map(|row| stamp(row, "CreatedAt", &case))
            .collect();
        for pair in stamps.windows(2) {
            assert!(
                pair[0] > pair[1],
                "case {case:?}: CreatedAt must strictly decrease down a newest-first history, \
                 got {stamps:?}"
            );
        }

        // …and the series runs between the package record's own pair.
        let record = described(&router, &package.package_id, &case).await;
        assert_eq!(
            stamps[0],
            stamp(&record, "LastUpdatedAt", &case),
            "case {case:?}: the newest row's CreatedAt is the package's LastUpdatedAt, got \
             {stamps:?} against {record}"
        );
        assert_eq!(
            stamps[stamps.len() - 1],
            stamp(&record, "CreatedAt", &case),
            "case {case:?}: the oldest row's CreatedAt is the package's CreatedAt, got {stamps:?} \
             against {record}"
        );
    }
}

/// RULE, on a package this ACCOUNT created: the same, over revision counts and over
/// whether each revision was recorded with a message, with an empty one or with none.
#[tokio::test]
async fn a_created_package_writes_every_rows_commit_message_and_its_own_stamps() {
    // (case, package name, the message each update after the create carries)
    let rows_under_test: [(&str, &str, &[Option<&str>]); 4] = [
        ("the create's revision alone", "history-one", &[]),
        (
            "one revision recorded with a message",
            "history-two",
            &[Some("the second revision of this dictionary")],
        ),
        (
            "revisions with and without a message",
            "history-mixed",
            &[Some("a note"), None, Some("another note")],
        ),
        (
            "a revision recorded with an empty message",
            "history-empty",
            &[Some("")],
        ),
    ];

    for (case, name, messages) in rows_under_test {
        let router = router();
        let package_id = created(&router, name).await;
        for (index, message) in messages.iter().enumerate() {
            revised(&router, &package_id, index + 2, *message, case).await;
        }

        let read = history(&router, &package_id).await;
        let listed = rows(&read, case);
        assert_eq!(
            listed.len(),
            messages.len() + 1,
            "case {case:?}: expected one row per revision, got {listed:?}"
        );

        // Newest first, so row `index` is the revision `messages.len() + 1 - index`;
        // the create's revision is recorded with no message at all.
        for (index, row) in listed.iter().enumerate() {
            let case = format!("{case}, row {index}");
            let ordinal = messages.len() + 1 - index;
            assert_eq!(
                row.pointer("/PackageVersion").and_then(Value::as_str),
                Some(format!("v{ordinal}").as_str()),
                "case {case:?}: expected the revision's own label, got {row}"
            );
            let recorded = if ordinal == 1 {
                None
            } else {
                messages[ordinal - 2]
            };
            match recorded {
                None => assert!(
                    written(row, "CommitMessage", &case).is_null(),
                    "case {case:?}: a revision recorded with no message writes the member as a \
                     null, got {row}"
                ),
                Some(message) => assert_eq!(
                    written(row, "CommitMessage", &case),
                    &json!(message),
                    "case {case:?}: expected the message the update recorded, got {row}"
                ),
            }
        }

        // Every row's stamp is its own revision's, so the series neither increases
        // down the list nor runs outside the package record's own pair.
        let stamps: Vec<f64> = listed
            .iter()
            .map(|row| stamp(row, "CreatedAt", case))
            .collect();
        for pair in stamps.windows(2) {
            assert!(
                pair[0] >= pair[1],
                "case {case:?}: CreatedAt must not increase down a newest-first history, got \
                 {stamps:?}"
            );
        }
        let record = described(&router, &package_id, case).await;
        assert_eq!(
            stamps[0],
            stamp(&record, "LastUpdatedAt", case),
            "case {case:?}: the newest row's CreatedAt is the package's LastUpdatedAt, got \
             {stamps:?} against {record}"
        );
        assert_eq!(
            stamps[stamps.len() - 1],
            stamp(&record, "CreatedAt", case),
            "case {case:?}: the oldest row's CreatedAt is the package's CreatedAt, got {stamps:?} \
             against {record}"
        );
    }
}
