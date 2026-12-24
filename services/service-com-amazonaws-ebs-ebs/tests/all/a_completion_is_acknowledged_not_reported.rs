// SPDX-License-Identifier: CC0-1.0

//! What `CompleteSnapshot`'s `Accepted` answer says, and what it does NOT say.
//!
//! Every test drives real HTTP through the same `MultiServiceRouter` the production router
//! uses, over the harness `snapshot_block_loop` owns.
//!
//! RULE: `CompleteSnapshot` is modelled `@http(method: POST, uri:
//! "/snapshots/completion/{SnapshotId}", code: 202)` with a single output member, `Status`
//! (`smithy_query(query="operation",operation="CompleteSnapshot")`), so its answer
//! ACKNOWLEDGES the sealing request: a completion whose members satisfy their modelled form
//! is accepted, and the status the acknowledgement carries is the snapshot's with that
//! sealing outstanding — `pending`, the modelled `Status` value of a snapshot whose content
//! is not final (`smithy_query(query="shape",shape="com.amazonaws.ebs#Status")`). It is
//! never the status the seal finalises the record to; that status belongs to the calls that
//! READ the record, so this service's read path resolves a snapshot that completed and
//! refuses one that finalised to `error`, whichever the acknowledgement said.
//!
//! Why it matters: a producer that reads `completed` off the acknowledgement believes its
//! upload is final the moment the call returns, and a producer that reads `error` off it
//! believes a completion it may yet retry has failed. The acknowledgement answers whether
//! the request was taken; the record answers what became of the snapshot.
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

/// Assert `reply` is the acknowledgement of an accepted completion: the modelled 202, no
/// error of any kind, and the snapshot reported with its sealing outstanding.
fn assert_acknowledged(case: &str, reply: &Reply) {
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
        "pending",
        "case {case:?}: the acknowledgement must report the snapshot with its sealing \
         outstanding, got {}",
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

/// RULE: every completion inside its modelled form is acknowledged with the 202 reporting the
/// snapshot with its sealing outstanding, and the status the seal finalised the record to is
/// read off the record instead.
#[tokio::test]
async fn an_accepted_completion_is_acknowledged_with_the_snapshot_still_unsealed() {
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
        assert_acknowledged(row.case, &accepted);

        if row.completes {
            assert_finalised_completed(&router, row.case, &snapshot_id).await;
        } else {
            assert_finalised_error(&router, row.case, &snapshot_id).await;
        }
    }
}

/// RULE, applied to a completion that arrives once the record is already final: it is
/// acknowledged exactly as the first one was — the same 202 and the same unsealed status,
/// whatever account it declares — and it applies no second completion, so the record stays
/// the one the accepted completion finalised.
#[tokio::test]
async fn a_completion_of_a_finalised_record_is_acknowledged_the_same_way_and_changes_nothing() {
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
        assert_acknowledged(row.case, &first);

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
        assert_acknowledged(&case, &again);

        // And the record is still the one the FIRST completion finalised: the second applied
        // nothing.
        if row.completes {
            assert_finalised_completed(&router, &case, &snapshot_id).await;
        } else {
            assert_finalised_error(&router, &case, &snapshot_id).await;
        }
    }
}
