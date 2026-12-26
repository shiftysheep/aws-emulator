// SPDX-License-Identifier: CC0-1.0

//! WHICH of `PutSnapshotBlock`'s two block-data refusals a request earns is decided by the
//! length the request DECLARES, never by how many bytes its payload turned out to carry.
//!
//! RULE: `DataLength` has exactly one accepted value, `524288`
//! (`smithy_query(query="doc",shape="com.amazonaws.ebs#PutSnapshotBlockRequest",member="DataLength")`:
//! "Currently, the only supported size is 524288 bytes. Valid values: 524288"), so a
//! declared length the service never writes is refused on its own value — the refusal names
//! the rejected length and that one size — whatever the payload delivered; the failed-read
//! sentence is left to a payload whose byte count diverges from a declared length the
//! service COULD have written.
//!
//! The sibling suites each sweep one slice of that: `declared_block_inputs.rs` sweeps the
//! declared lengths (against a payload of exactly the declared bytes, and against a full
//! block), `sealed_status_and_fixed_refusal_text.rs` sweeps the payload byte counts against
//! the one supported declared length, and `payload_checksum_integrity.rs` owns the checksum
//! binding judged ahead of both. This suite sweeps the GRID of the two, which is where the
//! precedence between the two refusals actually lives: every row carries the checksum of the
//! bytes it sends, so the integrity binding holds and the pair (declared length, payload
//! length) is all that is left to decide the answer.
//!
//! A declared length that is no count of bytes at all (a negative one) is not a row here:
//! no payload delivers it, so it is the read that answers, and
//! `sealed_status_and_fixed_refusal_text.rs` owns that.

use crate::declared_block_inputs::{
    assert_validation, invalid_length_message, payload_of_declared_length,
};
use crate::sealed_status_and_fixed_refusal_text::FAILED_TO_READ_BLOCK_DATA;
use crate::snapshot_block_loop::{
    block_bytes, checksum, complete_snapshot, get_block, list_blocks, listed_blocks, member,
    put_block, router, start_snapshot, BLOCK_SIZE,
};

/// The declared lengths swept: zero, one byte, a round value no block has, half a block, one
/// short of a block, the one supported size, one over it and two blocks.
const DECLARED_LENGTHS: &[i32] = &[
    0,
    1,
    1000,
    BLOCK_SIZE / 2,
    BLOCK_SIZE - 1,
    BLOCK_SIZE,
    BLOCK_SIZE + 1,
    BLOCK_SIZE * 2,
];

/// The payload byte counts swept against each declared length: none, one byte, a round
/// count, half a block and a full block.
const PAYLOAD_LENGTHS: &[i32] = &[0, 1, 1000, BLOCK_SIZE / 2, BLOCK_SIZE];

/// RULE, over the grid of (declared `DataLength`, payload byte count): an unsupported
/// declared length earns the length refusal for every payload, the one supported length
/// earns the failed-read refusal exactly when the payload does not deliver it, and the
/// single pair that agrees on the supported size is written — and read back byte for byte,
/// so the rows that were refused are rows that stored nothing.
#[tokio::test]
async fn which_block_write_refusal_a_request_earns_depends_on_the_declared_length_alone() {
    let router = router();
    let started = start_snapshot(&router, &serde_json::json!({ "VolumeSize": 1 })).await;
    assert_eq!(
        started.status, 201,
        "the fixture's StartSnapshot must answer 201, got {} with body {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    let snapshot_id = member(&started, "SnapshotId");
    assert!(
        snapshot_id.starts_with("snap-"),
        "the fixture must mint a snapshot id, got {snapshot_id:?}"
    );

    let full = block_bytes(91);
    let mut accepted_pairs = 0_usize;

    for declared in DECLARED_LENGTHS {
        for payload_length in PAYLOAD_LENGTHS {
            let case =
                format!("a declared DataLength of {declared} carrying {payload_length} bytes");
            let payload = payload_of_declared_length(*payload_length, &full);
            // The checksum OF THE BYTES THIS ROW SENDS, so the request's integrity binding
            // holds and the declared length is what is left to judge.
            let payload_checksum = checksum(&payload);
            let reply = put_block(
                &router,
                &snapshot_id,
                0,
                payload,
                *declared,
                &payload_checksum,
            )
            .await;

            if *declared != BLOCK_SIZE {
                // Judged on the declared value alone: the payload's byte count does not
                // enter into it, not even when it happens to equal the declared length.
                assert_validation(
                    &case,
                    &reply,
                    "INVALID_PARAMETER_VALUE",
                    &invalid_length_message(*declared),
                );
            } else if *payload_length != BLOCK_SIZE {
                // A length the service COULD have written, not delivered: the read is what
                // answers, with its fixed sentence.
                assert_validation(
                    &case,
                    &reply,
                    "INVALID_PARAMETER_VALUE",
                    FAILED_TO_READ_BLOCK_DATA,
                );
            } else {
                accepted_pairs += 1;
                assert_eq!(
                    reply.status, 201,
                    "case {case:?}: the supported size delivered in full must answer 201, got {} \
                     with body {}",
                    reply.status,
                    String::from_utf8_lossy(&reply.body)
                );
            }
        }
    }

    assert_eq!(
        accepted_pairs, 1,
        "exactly one pair of the grid agrees on the supported block size, got {accepted_pairs}"
    );

    // Everything the grid refused stored nothing: the snapshot holds the one block the
    // accepted pair wrote, and it reads back byte for byte. (The read path serves a
    // snapshot whose content is final, which is the rule
    // `read_path_requires_a_completed_snapshot.rs` owns, so the snapshot is sealed first.)
    let sealed = complete_snapshot(&router, &snapshot_id, 1).await;
    assert_eq!(
        sealed.status, 202,
        "the fixture's CompleteSnapshot must be accepted, got {} with body {}",
        sealed.status,
        String::from_utf8_lossy(&sealed.body)
    );
    let listed = listed_blocks(&list_blocks(&router, &snapshot_id, "").await);
    let indexes: Vec<i32> = listed.iter().map(|(index, _)| *index).collect();
    assert_eq!(
        indexes,
        vec![0],
        "only the accepted write may be stored, got the indexes {indexes:?}"
    );
    let (block_index, block_token) = &listed[0];
    let fetched = get_block(&router, &snapshot_id, *block_index, block_token).await;
    assert_eq!(
        fetched.status, 200,
        "the stored block must be fetchable, got {} with body {} bytes",
        fetched.status,
        fetched.body.len()
    );
    assert_eq!(
        fetched.body.len(),
        full.len(),
        "the stored block must be the full block that was accepted, got {} bytes",
        fetched.body.len()
    );
    assert!(
        fetched.body == full,
        "the stored block must be byte-identical to the accepted payload, got a body whose \
         checksum is {:?}",
        checksum(&fetched.body)
    );
}
