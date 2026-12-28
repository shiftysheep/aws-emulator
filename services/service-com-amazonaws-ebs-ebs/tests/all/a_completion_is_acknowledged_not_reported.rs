// SPDX-License-Identifier: CC0-1.0

//! What `CompleteSnapshot`'s `Accepted` answer reports: the status the record it was taken
//! against was in.
//!
//! Every test drives real HTTP through the same `MultiServiceRouter` the production router
//! uses, over the harness `snapshot_block_loop` owns.
//!
//! RULE: `CompleteSnapshot` is modelled `@http(method: POST, uri:
//! "/snapshots/completion/{SnapshotId}", code: 202)` with a single output member, `Status`
//! targeting the modelled `Status` enum — "The status of the snapshot"
//! (`smithy_query(query="operation",operation="CompleteSnapshot")`,
//! `smithy_query(query="shape",shape="com.amazonaws.ebs#Status")`) — so the answer carries a
//! status the SNAPSHOT holds, and which one is decided by the record the request was taken
//! against: the seal is taken for processing behind the `Accepted` answer, so a snapshot that
//! was still open for writes is reported `pending`, and one whose completion had already been
//! applied is reported in the status that completion finalised it to — `completed`, or `error`
//! for a record whose declared account did not describe the blocks written into it.
//!
//! Why it matters: `Status` is the whole body, so a producer driving a write-then-seal loop
//! reads the outcome of an earlier completion off a later call to this very operation; a
//! constant tells it nothing, and a record that finalised to `error` must be
//! distinguishable from one that completed cleanly.
//!
//! Rows differ along what the rule generalises over: how many blocks were written, what the
//! completion declares about them (a count that matches, one that does not, the aggregate the
//! content produces, an aggregate it does not, no aggregate at all), the status the record
//! therefore finalises to, and whether the completion is the first the snapshot has taken or
//! a second one arriving after the record is already final — including a second one declaring
//! a different account from the first, which changes nothing.

use smithy_server_runtime::MultiServiceRouter;

use crate::aggregate_checksum_of_a_completion::linear_aggregate;
use crate::changed_blocks_count_decides_the_terminal_status::{
    assert_finalised_completed, assert_finalised_error,
};
use crate::snapshot_block_loop::{
    block_bytes, checksum, member, put_block, router, send, start_snapshot, Reply, BLOCK_SIZE,
};

/// `CompleteSnapshot` with the count the row declares and, where it declares one, the
/// aggregate beside the algorithm and the aggregation method that name how it was computed.
async fn complete(
    router: &MultiServiceRouter,
    snapshot_id: &str,
    changed_blocks_count: i32,
    aggregate: Option<&str>,
) -> Reply {
    let mut headers = vec![(
        "x-amz-ChangedBlocksCount",
        changed_blocks_count.to_string(),
    )];
    if let Some(value) = aggregate {
        headers.push(("x-amz-Checksum", value.to_string()));
        headers.push(("x-amz-Checksum-Algorithm", "SHA256".to_string()));
        headers.push(("x-amz-Checksum-Aggregation-Method", "LINEAR".to_string()));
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

/// Assert `reply` is the answer of an accepted completion: the modelled 202, no error of any
/// kind, and the `expected_status` the record it was taken against was in.
fn assert_reports_status(case: &str, reply: &Reply, expected_status: &str) {
    assert_eq!(
        reply.status, 202,
        "case {case:?}: an accepted completion must answer the modelled 202, got {} with body {}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    assert!(
        reply.error_code().is_empty(),
        "case {case:?}: an accepted completion carries no error code, got {:?}",
        reply.error_code()
    );
    assert_eq!(
        member(reply, "Status"),
        expected_status,
        "case {case:?}: the answer must report the status the record this completion was taken \
         against was in, expected {expected_status:?}, got {}",
        reply.json()
    );
}

/// What a row declares about the content it wrote.
enum Declared {
    /// Just the count — the member the model requires.
    Count(i32),
    /// The count, beside the aggregate the blocks WRITTEN really produce.
    CountAndOwnAggregate(i32),
    /// The count, beside a well-formed aggregate the content does not produce.
    CountAndOtherAggregate(i32),
}

/// One row: the writes a producer makes, what its completion declares, and the status the
/// record therefore finalises to.
struct Row {
    case: &'static str,
    /// `(block index, byte seed)` writes, in write order.
    writes: &'static [(i32, u8)],
    declared: Declared,
    /// `true` when the declared account describes the content, so the record completes.
    completes: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a count of nothing against a snapshot nothing was written to",
        writes: &[],
        declared: Declared::Count(0),
        completes: true,
    },
    Row {
        case: "a count that matches two writes",
        writes: &[(0, 11), (1, 12)],
        declared: Declared::Count(2),
        completes: true,
    },
    Row {
        case: "a count one short of two writes",
        writes: &[(0, 13), (4, 14)],
        declared: Declared::Count(1),
        completes: false,
    },
    Row {
        case: "the aggregate the content produces beside a matching count",
        writes: &[(2, 15)],
        declared: Declared::CountAndOwnAggregate(1),
        completes: true,
    },
    Row {
        case: "an aggregate the content does not produce beside a matching count",
        writes: &[(2, 16), (9, 17)],
        declared: Declared::CountAndOtherAggregate(2),
        completes: false,
    },
    Row {
        case: "an aggregate the content does not produce against a snapshot with no block",
        writes: &[],
        declared: Declared::CountAndOtherAggregate(0),
        completes: false,
    },
    Row {
        case: "the aggregate of five sparse writes beside a matching count",
        writes: &[(0, 18), (3, 19), (7, 20), (11, 21), (2047, 22)],
        declared: Declared::CountAndOwnAggregate(5),
        completes: true,
    },
];

impl Row {
    /// The aggregate the blocks this row WROTE produce, computed here independently of the
    /// service (the composition `aggregate_checksum_of_a_completion.rs` owns).
    fn own_aggregate(&self) -> String {
        let mut by_index: std::collections::BTreeMap<i32, u8> = std::collections::BTreeMap::new();
        for (index, seed) in self.writes {
            by_index.insert(*index, *seed);
        }
        let checksums: Vec<String> = by_index
            .values()
            .map(|seed| checksum(&block_bytes(*seed)))
            .collect();
        linear_aggregate(&checksums)
    }

    /// A well-formed aggregate this row's content does not produce: the aggregate of one
    /// block that was never written.
    fn other_aggregate(&self) -> String {
        let absent = linear_aggregate(&[checksum(&block_bytes(199))]);
        assert_ne!(
            absent,
            self.own_aggregate(),
            "case {:?}: the row must name an aggregate its content does not produce",
            self.case
        );
        absent
    }

    /// The modelled `Status` value the seal this row asks for finalises the record to, which
    /// is the status a LATER completion of that record is taken against.
    fn finalised(&self) -> &'static str {
        if self.completes {
            "completed"
        } else {
            "error"
        }
    }

    /// The count this row's completion declares.
    fn count(&self) -> i32 {
        match self.declared {
            Declared::Count(count)
            | Declared::CountAndOwnAggregate(count)
            | Declared::CountAndOtherAggregate(count) => count,
        }
    }

    /// The aggregate this row's completion declares, where it declares one.
    fn aggregate(&self) -> Option<String> {
        match self.declared {
            Declared::Count(_) => None,
            Declared::CountAndOwnAggregate(_) => Some(self.own_aggregate()),
            Declared::CountAndOtherAggregate(_) => Some(self.other_aggregate()),
        }
    }
}

/// Start a snapshot of one GiB and make this row's writes into it.
async fn pending_snapshot(router: &MultiServiceRouter, row: &Row) -> String {
    let started = start_snapshot(router, &serde_json::json!({ "VolumeSize": 1 })).await;
    assert_eq!(
        started.status, 201,
        "case {:?}: StartSnapshot must answer 201, got {} with body {}",
        row.case,
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    let snapshot_id = member(&started, "SnapshotId");
    for (block_index, seed) in row.writes {
        let data = block_bytes(*seed);
        let digest = checksum(&data);
        let written = put_block(router, &snapshot_id, *block_index, data, BLOCK_SIZE, &digest).await;
        assert_eq!(
            written.status, 201,
            "case {:?}: PutSnapshotBlock at index {block_index} must answer 201, got {} with body \
             {}",
            row.case,
            written.status,
            String::from_utf8_lossy(&written.body)
        );
    }
    snapshot_id
}

/// RULE, applied to the FIRST completion a snapshot takes: the record it is taken against is
/// still open for writes, so the 202 reports `pending` — and the status the seal finalises
/// that record to is what the calls that report the record then show.
#[tokio::test]
async fn the_first_completion_reports_the_open_record_it_was_taken_against() {
    for row in ROWS {
        // A fresh router per row: no row can pass on another's state.
        let router = router();
        let snapshot_id = pending_snapshot(&router, row).await;

        let accepted = complete(
            &router,
            &snapshot_id,
            row.count(),
            row.aggregate().as_deref(),
        )
        .await;
        assert_reports_status(row.case, &accepted, "pending");

        if row.completes {
            assert_finalised_completed(&router, row.case, &snapshot_id).await;
        } else {
            assert_finalised_error(&router, row.case, &snapshot_id).await;
        }
    }
}

/// RULE, applied to a completion that arrives once the record is already final: the record it
/// is taken against is the one the first completion finalised, so the 202 reports THAT status
/// — `completed` or `error`, whatever account this second request declares — and it applies no
/// second completion, so the record stays as the accepted one left it.
#[tokio::test]
async fn a_completion_of_a_finalised_record_reports_that_record_and_changes_nothing() {
    for row in ROWS {
        let router = router();
        let snapshot_id = pending_snapshot(&router, row).await;

        let first = complete(
            &router,
            &snapshot_id,
            row.count(),
            row.aggregate().as_deref(),
        )
        .await;
        assert_reports_status(row.case, &first, "pending");

        // The second completion declares a DIFFERENT account from the first: another count,
        // and an aggregate the content does not produce.
        let case = format!("{}, completed a second time", row.case);
        let again = complete(
            &router,
            &snapshot_id,
            row.count().saturating_add(7),
            Some(&row.other_aggregate()),
        )
        .await;
        assert_reports_status(&case, &again, row.finalised());

        // And the record is still the one the FIRST completion finalised: the second applied
        // nothing.
        if row.completes {
            assert_finalised_completed(&router, &case, &snapshot_id).await;
        } else {
            assert_finalised_error(&router, &case, &snapshot_id).await;
        }
    }
}

/// RULE, as a property of the RECORD rather than of a call's position in a sequence: each of
/// three completions in a row reports the record it was taken against — the first the snapshot
/// still open for writes, every later one the record that first completion finalised, so no
/// call after the record is final reports the `pending` of a snapshot still open for writes —
/// and the token reported is the one every later observation of the record agrees with (the
/// read path resolving a snapshot that completed and refusing one that finalised to `error`).
#[tokio::test]
async fn every_reported_status_is_the_record_the_completion_was_taken_against() {
    for row in ROWS {
        let router = router();
        let snapshot_id = pending_snapshot(&router, row).await;

        let mut reported: Vec<String> = Vec::new();
        for _ in 0..3 {
            let reply = complete(
                &router,
                &snapshot_id,
                row.count(),
                row.aggregate().as_deref(),
            )
            .await;
            reported.push(member(&reply, "Status"));
        }

        // Each expected token is one of `com.amazonaws.ebs#Status`'s values
        // (`smithy_query(query="shape",shape="com.amazonaws.ebs#Status")`: completed | pending
        // | error).
        let expected: Vec<String> = ["pending", row.finalised(), row.finalised()]
            .iter()
            .map(|status| (*status).to_string())
            .collect();
        assert_eq!(
            reported, expected,
            "case {:?}: three completions in a row must report the record each was taken \
             against, got {reported:?}",
            row.case
        );

        // And the record itself, read through the calls that report it, holds the status the
        // later completions named.
        if row.finalised() == "completed" {
            assert_finalised_completed(&router, row.case, &snapshot_id).await;
        } else {
            assert_finalised_error(&router, row.case, &snapshot_id).await;
        }
    }
}
