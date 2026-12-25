// SPDX-License-Identifier: CC0-1.0

//! A request breaking SEVERAL of the constraints an operation judges in its own handler is
//! reported with its clauses in the order the input shape declares the members.
//!
//! RULE: when an operation takes its header members off the request boundary
//! (`skip_validation`) and re-runs the framework's constraint walk itself, it writes those
//! members into the walk in the order its input shape declares them, so the report a caller
//! reads states one clause per rejected value in that same member order — the order the
//! boundary's own shape walk would have produced — because the walk hands its violations
//! back in the order they were accumulated and the envelope joins the clauses in that order.
//!
//! Why it matters: the clause order is the only thing telling a caller which member the
//! report is about FIRST, and a report whose clauses are ordered by the handler's writing
//! order rather than by the shape's is a different sentence from the one the same request
//! earns at the boundary — so two operations judging the same shared members would answer
//! one request two differently-ordered reports. A `Checksum` clause ahead of a `Progress`
//! one is exactly that divergence: `PutSnapshotBlockRequest` declares `Progress` first.
//!
//! Rows differ along what the rule generalises over: which operation carries the members,
//! WHICH members a request breaks at once (every adjacent pair, a non-adjacent pair and
//! every judged member together), how many clauses the report states (two, three, four),
//! which constraint each value breaks (a `@range` minimum, a `@range` maximum, a `@pattern`,
//! a `@length` maximum, an enum value set) and whether the optional member that comes FIRST
//! in the shape carries an admitted value or is absent altogether.

use crate::declared_block_inputs::assert_validation;
// The clause, the envelope and the requirement sentences are the ones the rest of this
// service's suites already state: one encoding of the framework's report per test binary, so
// no two suites can drift apart on what a clause looks like.
use crate::response_bodies_and_refusals::{
    assert_constraint_refusal, clause, constraint_report, enum_requirement,
    max_length_requirement, max_value_requirement, min_value_requirement, pattern_requirement,
    CHECKSUM_PATTERN, CONSTRAINT_REFUSAL_REASON, SUPPORTED_ALGORITHM,
};
use crate::snapshot_block_loop::{
    block_bytes, checksum, member, router, send, start_snapshot, Reply, BLOCK_SIZE,
};

/// The member order of the two input shapes whose header members their handlers judge, as
/// `smithy_query(query="shape",shape="com.amazonaws.ebs#PutSnapshotBlockRequest")` and
/// `smithy_query(query="shape",shape="com.amazonaws.ebs#CompleteSnapshotRequest")` report
/// them, reduced to the judged members and lower-camelled as a clause names them.
///
/// `PutSnapshotBlockRequest`: SnapshotId, BlockIndex, BlockData, DataLength, **Progress**,
/// **Checksum**, **ChecksumAlgorithm**.
const PUT_MEMBER_ORDER: &[&str] = &["progress", "checksum", "checksumAlgorithm"];
/// `CompleteSnapshotRequest`: SnapshotId, **ChangedBlocksCount**, **Checksum**,
/// **ChecksumAlgorithm**, **ChecksumAggregationMethod**.
const COMPLETE_MEMBER_ORDER: &[&str] = &[
    "changedBlocksCount",
    "checksum",
    "checksumAlgorithm",
    "checksumAggregationMethod",
];

/// The modelled `@range` of `com.amazonaws.ebs#PutSnapshotBlockRequest$Progress`
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#PutSnapshotBlockRequest")` reports
/// min 0, max 100).
const PROGRESS_RANGE: (i64, i64) = (0, 100);

/// The modelled `@range` minimum of `com.amazonaws.ebs#ChangedBlocksCount`
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#ChangedBlocksCount")`: min 0, no
/// maximum).
const CHANGED_BLOCKS_COUNT_MIN: i64 = 0;

/// The modelled `@length` maximum of `com.amazonaws.ebs#Checksum`
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#Checksum")`: `@length` 0..64).
const CHECKSUM_MAX_LENGTH: usize = 64;

/// The modelled form of `com.amazonaws.ebs#ChecksumAlgorithm`
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#ChecksumAlgorithm")`: `@length`
/// 0..32, this `@pattern`, and `SHA256` as the one value its enum declares).
const ALGORITHM_PATTERN: &str = "^[A-Za-z0-9]+$";
const ALGORITHM_MAX_LENGTH: usize = 32;

/// The one value `com.amazonaws.ebs#ChecksumAggregationMethod`'s enum declares
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#ChecksumAggregationMethod")`).
const AGGREGATION_METHODS: &[&str] = &["LINEAR"];

/// A pending snapshot of one GiB, which takes a write and can be completed.
async fn pending_snapshot(router: &smithy_server_runtime::MultiServiceRouter) -> String {
    let started = start_snapshot(router, &serde_json::json!({ "VolumeSize": 1 })).await;
    assert_eq!(
        started.status, 201,
        "the fixture snapshot must start, got {} with body {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    member(&started, "SnapshotId")
}

/// `PutSnapshotBlock` carrying whatever the row says for each judged header member; a
/// `Progress` the row leaves `None` is not sent at all.
async fn put_with_headers(
    router: &smithy_server_runtime::MultiServiceRouter,
    snapshot_id: &str,
    progress: Option<&str>,
    checksum_value: &str,
    algorithm: &str,
) -> Reply {
    let mut headers = vec![
        ("content-type", "application/octet-stream".to_string()),
        ("x-amz-Data-Length", BLOCK_SIZE.to_string()),
        ("x-amz-Checksum", checksum_value.to_string()),
        ("x-amz-Checksum-Algorithm", algorithm.to_string()),
    ];
    if let Some(value) = progress {
        headers.push(("x-amz-Progress", value.to_string()));
    }
    send(
        router,
        "PUT",
        &format!("/snapshots/{snapshot_id}/blocks/0"),
        &headers,
        block_bytes(23),
    )
    .await
}

/// `CompleteSnapshot` carrying whatever the row says for each judged header member; an
/// optional header the row leaves `None` is not sent at all.
async fn complete_with_headers(
    router: &smithy_server_runtime::MultiServiceRouter,
    snapshot_id: &str,
    changed_blocks_count: i32,
    checksum_value: Option<&str>,
    algorithm: Option<&str>,
    aggregation_method: Option<&str>,
) -> Reply {
    let mut headers = vec![(
        "x-amz-ChangedBlocksCount",
        changed_blocks_count.to_string(),
    )];
    if let Some(value) = checksum_value {
        headers.push(("x-amz-Checksum", value.to_string()));
    }
    if let Some(value) = algorithm {
        headers.push(("x-amz-Checksum-Algorithm", value.to_string()));
    }
    if let Some(value) = aggregation_method {
        headers.push(("x-amz-Checksum-Aggregation-Method", value.to_string()));
    }
    send(
        router,
        "POST",
        &format!("/snapshots/completion/{snapshot_id}"),
        &headers,
        Vec::new(),
    )
    .await
}

/// Assert the members a report names appear in `order`, which is the order the input shape
/// declares them: stated independently of the expected text so a report that happens to
/// differ from it in some other way still says WHICH member came first.
fn assert_clause_order(case: &str, message: &str, order: &[&str]) {
    let mut last = 0usize;
    let mut last_member = "";
    for path in order {
        let needle = format!(" at '{path}' failed to satisfy constraint: ");
        let Some(at) = message.find(&needle) else {
            continue;
        };
        assert!(
            at >= last,
            "case {case:?}: the clause naming {path:?} must come after the one naming \
             {last_member:?}, as the input shape declares those members, got {message:?}"
        );
        // The LAST clause naming this member, so a member stating two clauses is passed
        // over as one block.
        last = message
            .rfind(&needle)
            .expect("the needle just found is found again");
        last_member = path;
    }
}

/// One row of the `PutSnapshotBlock` table: the judged header values and the clauses the
/// report must state for them, in shape-member order.
struct PutRow {
    case: &'static str,
    progress: Option<String>,
    checksum: String,
    algorithm: String,
    clauses: Vec<String>,
}

/// RULE, on `PutSnapshotBlock`: its report states the `Progress` clause before the
/// `Checksum` one before the `ChecksumAlgorithm` one, which is the order
/// `PutSnapshotBlockRequest` declares those members.
#[tokio::test]
async fn put_snapshot_block_reports_its_clauses_in_shape_member_order() {
    let router = router();
    let snapshot_id = pending_snapshot(&router).await;

    let malformed_checksum = "not*a*checksum";
    let over_long_checksum = "A".repeat(CHECKSUM_MAX_LENGTH + 1);
    let over_long_algorithm = "A".repeat(ALGORITHM_MAX_LENGTH + 1);
    let malformed_algorithm = "SHA 256";
    let good_checksum = checksum(&block_bytes(23));

    let progress_over = clause(
        "150",
        "progress",
        &max_value_requirement(PROGRESS_RANGE.1),
    );
    let progress_under = clause(
        "-1",
        "progress",
        &min_value_requirement(PROGRESS_RANGE.0),
    );
    let checksum_pattern = clause(
        malformed_checksum,
        "checksum",
        &pattern_requirement(CHECKSUM_PATTERN),
    );
    let checksum_length = clause(
        &over_long_checksum,
        "checksum",
        &max_length_requirement(CHECKSUM_MAX_LENGTH),
    );
    let algorithm_length = clause(
        &over_long_algorithm,
        "checksumAlgorithm",
        &max_length_requirement(ALGORITHM_MAX_LENGTH),
    );
    let algorithm_pattern = clause(
        malformed_algorithm,
        "checksumAlgorithm",
        &pattern_requirement(ALGORITHM_PATTERN),
    );

    let rows: Vec<PutRow> = vec![
        PutRow {
            case: "a Progress past its maximum and a Checksum outside its pattern",
            progress: Some("150".to_string()),
            checksum: malformed_checksum.to_string(),
            algorithm: SUPPORTED_ALGORITHM.to_string(),
            clauses: vec![progress_over.clone(), checksum_pattern.clone()],
        },
        PutRow {
            case: "a Progress below its minimum and a Checksum past its maximum length",
            progress: Some("-1".to_string()),
            checksum: over_long_checksum.clone(),
            algorithm: SUPPORTED_ALGORITHM.to_string(),
            clauses: vec![progress_under.clone(), checksum_length.clone()],
        },
        PutRow {
            case: "a Progress past its maximum and an algorithm past its maximum length",
            progress: Some("150".to_string()),
            checksum: good_checksum.clone(),
            algorithm: over_long_algorithm.clone(),
            clauses: vec![progress_over.clone(), algorithm_length.clone()],
        },
        PutRow {
            case: "a Checksum outside its pattern and an algorithm outside its pattern",
            progress: Some("100".to_string()),
            checksum: malformed_checksum.to_string(),
            algorithm: malformed_algorithm.to_string(),
            clauses: vec![checksum_pattern.clone(), algorithm_pattern.clone()],
        },
        PutRow {
            case: "every judged member outside its form at once",
            progress: Some("-1".to_string()),
            checksum: malformed_checksum.to_string(),
            algorithm: malformed_algorithm.to_string(),
            clauses: vec![
                progress_under.clone(),
                checksum_pattern.clone(),
                algorithm_pattern.clone(),
            ],
        },
        PutRow {
            case: "no Progress header at all, with the other two outside their form",
            progress: None,
            checksum: malformed_checksum.to_string(),
            algorithm: malformed_algorithm.to_string(),
            clauses: vec![checksum_pattern.clone(), algorithm_pattern.clone()],
        },
        PutRow {
            case: "a Progress past its maximum alone",
            progress: Some("150".to_string()),
            checksum: good_checksum.clone(),
            algorithm: SUPPORTED_ALGORITHM.to_string(),
            clauses: vec![progress_over.clone()],
        },
    ];

    for row in &rows {
        let reply = put_with_headers(
            &router,
            &snapshot_id,
            row.progress.as_deref(),
            &row.checksum,
            &row.algorithm,
        )
        .await;
        let expected = constraint_report(&row.clauses);
        assert_validation(row.case, &reply, CONSTRAINT_REFUSAL_REASON, &expected);
        assert_clause_order(row.case, &member(&reply, "Message"), PUT_MEMBER_ORDER);
    }

    // The control: with every judged member inside its form the same write is stored, so
    // each refusal above was about the values the row carried and none of them wrote a
    // block.
    let stored = put_with_headers(
        &router,
        &snapshot_id,
        Some("100"),
        &good_checksum,
        SUPPORTED_ALGORITHM,
    )
    .await;
    assert_eq!(
        stored.status, 201,
        "case \"every judged member inside its form\": PutSnapshotBlock must answer 201, got {} \
         with body {}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );
}

/// One row of the `CompleteSnapshot` table.
struct CompleteRow {
    case: &'static str,
    changed_blocks_count: i32,
    checksum: Option<String>,
    algorithm: Option<String>,
    aggregation_method: Option<String>,
    clauses: Vec<String>,
}

/// RULE, on the sibling that shares those members: `CompleteSnapshot` states
/// `ChangedBlocksCount`, then `Checksum`, then `ChecksumAlgorithm`, then
/// `ChecksumAggregationMethod` — the order `CompleteSnapshotRequest` declares them — so one
/// request earns one clause order from both operations that judge the shared members.
#[tokio::test]
async fn complete_snapshot_reports_its_clauses_in_shape_member_order() {
    let router = router();
    let snapshot_id = pending_snapshot(&router).await;

    let malformed_checksum = "not*a*checksum";
    let malformed_algorithm = "SHA 256";
    let outside_the_set = "NOTLINEAR";
    let in_form_algorithm = "MD5";

    let count_under = clause(
        "-1",
        "changedBlocksCount",
        &min_value_requirement(CHANGED_BLOCKS_COUNT_MIN),
    );
    let checksum_pattern = clause(
        malformed_checksum,
        "checksum",
        &pattern_requirement(CHECKSUM_PATTERN),
    );
    let algorithm_pattern = clause(
        malformed_algorithm,
        "checksumAlgorithm",
        &pattern_requirement(ALGORITHM_PATTERN),
    );
    let algorithm_enum = clause(
        malformed_algorithm,
        "checksumAlgorithm",
        &enum_requirement(&[SUPPORTED_ALGORITHM]),
    );
    let in_form_algorithm_enum = clause(
        in_form_algorithm,
        "checksumAlgorithm",
        &enum_requirement(&[SUPPORTED_ALGORITHM]),
    );
    let method_enum = clause(
        outside_the_set,
        "checksumAggregationMethod",
        &enum_requirement(AGGREGATION_METHODS),
    );

    let rows: Vec<CompleteRow> = vec![
        CompleteRow {
            case: "a ChangedBlocksCount below its minimum and a Checksum outside its pattern",
            changed_blocks_count: -1,
            checksum: Some(malformed_checksum.to_string()),
            algorithm: None,
            aggregation_method: None,
            clauses: vec![count_under.clone(), checksum_pattern.clone()],
        },
        CompleteRow {
            case: "a Checksum outside its pattern and an aggregation method outside its set",
            changed_blocks_count: 0,
            checksum: Some(malformed_checksum.to_string()),
            algorithm: None,
            aggregation_method: Some(outside_the_set.to_string()),
            clauses: vec![checksum_pattern.clone(), method_enum.clone()],
        },
        CompleteRow {
            case: "a ChangedBlocksCount below its minimum and an algorithm outside its form",
            changed_blocks_count: -1,
            checksum: None,
            algorithm: Some(malformed_algorithm.to_string()),
            aggregation_method: None,
            clauses: vec![
                count_under.clone(),
                algorithm_pattern.clone(),
                algorithm_enum.clone(),
            ],
        },
        CompleteRow {
            case: "every judged member outside its form at once",
            changed_blocks_count: -1,
            checksum: Some(malformed_checksum.to_string()),
            algorithm: Some(in_form_algorithm.to_string()),
            aggregation_method: Some(outside_the_set.to_string()),
            clauses: vec![
                count_under.clone(),
                checksum_pattern.clone(),
                in_form_algorithm_enum.clone(),
                method_enum.clone(),
            ],
        },
    ];

    for row in &rows {
        let reply = complete_with_headers(
            &router,
            &snapshot_id,
            row.changed_blocks_count,
            row.checksum.as_deref(),
            row.algorithm.as_deref(),
            row.aggregation_method.as_deref(),
        )
        .await;
        let expected = constraint_report(&row.clauses);
        assert_constraint_refusal(row.case, &reply, &expected);
        assert_clause_order(row.case, &member(&reply, "Message"), COMPLETE_MEMBER_ORDER);
    }

    // The control: the snapshot none of those refusals touched is still open, so it takes
    // the completion whose members are all inside their form.
    let sealed = complete_with_headers(
        &router,
        &snapshot_id,
        0,
        None,
        Some(SUPPORTED_ALGORITHM),
        Some(AGGREGATION_METHODS[0]),
    )
    .await;
    assert_eq!(
        sealed.status, 202,
        "case \"every judged member inside its form\": CompleteSnapshot must answer 202, got {} \
         with body {}",
        sealed.status,
        String::from_utf8_lossy(&sealed.body)
    );
}
