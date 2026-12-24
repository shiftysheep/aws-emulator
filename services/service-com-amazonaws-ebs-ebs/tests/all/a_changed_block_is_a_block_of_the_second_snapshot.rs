// SPDX-License-Identifier: CC0-1.0

//! The one rule this suite asserts, end-to-end over `ListChangedBlocks` and driven over the
//! same wire the sibling suites use (the shared harness in [`super::snapshot_block_loop`]):
//!
//! A CHANGED BLOCK IS AN INDEX THE TWO SNAPSHOTS HOLD DIFFERENT CONTENT AT, AND EACH SIDE'S
//! TOKEN IS REPORTED EXACTLY WHERE THAT SIDE HOLDS THE INDEX. A `ChangedBlock` is "a block of
//! data in an Amazon Elastic Block Store snapshot that is different from another snapshot of
//! the same volume/snapshot lineage"
//! (`smithy_query(query="doc",shape="com.amazonaws.ebs#ChangedBlock")`) and its
//! `FirstBlockToken` "is absent if the first snapshot does not have the changed block that is
//! on the second snapshot"
//! (`smithy_query(query="doc",shape="com.amazonaws.ebs#ChangedBlock",member="FirstBlockToken")`),
//! so a reported index is one of EITHER side's content and a side holding no block there
//! reports no token for it: the reported set is the symmetric difference of what the two sides
//! hold — every index one side holds and the other does not, plus every index both hold other
//! bytes at. Reversing the two sides therefore reports the same indexes with the two tokens
//! swapped.
//!
//! The rows differ along what each side holds (an index only the first side holds, several of
//! them, an index only the second holds, each side holding one the other does not, a first
//! side holding a single block, a side holding the same bytes everywhere the other one does),
//! along
//! the block indexes and byte contents involved, and along the declared volume size — and the
//! second test drives the same rule over a parent and the child that inherited from it, in
//! both directions, so no row is the specification.

use smithy_server_runtime::MultiServiceRouter;

use super::changed_blocks_between_snapshots::{compared, reported, sealed_snapshot, Changed};
use super::snapshot_block_loop::{block_bytes, checksum, get_block, router, BLOCK_SIZE};

/// One row of the table: the case, the declared volume size, the `(block index, byte seed)`
/// pairs the FIRST side holds, the pairs the SECOND side holds, and the changed indexes the
/// comparison must report — every index the two sides do not hold the same bytes at.
type Row = (
    &'static str,
    i64,
    Vec<(i32, u8)>,
    Vec<(i32, u8)>,
    Vec<i32>,
);

/// The byte seed a side holds at `block_index`, or `None` when it holds no block there.
fn seed_at(blocks: &[(i32, u8)], block_index: i32) -> Option<u8> {
    blocks
        .iter()
        .find(|(index, _)| *index == block_index)
        .map(|(_, seed)| *seed)
}

/// Assert, for one side of one reported block, that the side's token is reported exactly when
/// that side holds the index, and that a reported token reads exactly that side's bytes back
/// through `GetSnapshotBlock`.
async fn assert_side_token(
    router: &MultiServiceRouter,
    case: &str,
    side: &str,
    snapshot_id: &str,
    block: &Changed,
    token: Option<&str>,
    held_seed: Option<u8>,
) {
    assert_eq!(
        token.is_some(),
        held_seed.is_some(),
        "case {case:?}: block {} must carry a {side} token exactly when the {side} snapshot \
         holds that block, got {block:?}",
        block.block_index
    );
    let (Some(token), Some(seed)) = (token, held_seed) else {
        return;
    };

    let expected = block_bytes(seed);
    let fetched = get_block(router, snapshot_id, block.block_index, token).await;
    assert_eq!(
        fetched.status,
        200,
        "case {case:?}: the {side} token of block {} must read that block of {snapshot_id} \
         back, got {} with body {}",
        block.block_index,
        fetched.status,
        String::from_utf8_lossy(&fetched.body)
    );
    assert!(
        fetched.body == expected,
        "case {case:?}: the {side} token of block {} must read the bytes that side holds, got \
         {} bytes with checksum {:?}",
        block.block_index,
        fetched.body.len(),
        checksum(&fetched.body)
    );
    assert_eq!(
        fetched.header("x-amz-Data-Length"),
        BLOCK_SIZE.to_string(),
        "case {case:?}: the {side} read of block {} must report the stored length, got {:?}",
        block.block_index,
        fetched.header("x-amz-Data-Length")
    );
}

/// Assert, for one answered comparison, that every block it reported is an index the two sides
/// differ at: each side's token is reported exactly where that side holds the index, and each
/// reported token reads that side's own bytes back.
async fn assert_blocks_are_the_indexes_the_sides_differ_at(
    router: &MultiServiceRouter,
    case: &str,
    first: &str,
    second: &str,
    first_blocks: &[(i32, u8)],
    second_blocks: &[(i32, u8)],
    blocks: &[Changed],
) {
    for block in blocks {
        let index = block.block_index;
        let first_seed = seed_at(first_blocks, index);
        let second_seed = seed_at(second_blocks, index);
        assert!(
            first_seed != second_seed,
            "case {case:?}: block {index} is reported as changed, so the two sides must not \
             hold the same bytes there, got {first_seed:?} and {second_seed:?}"
        );
        assert!(
            block.first_block_token.is_some() || block.second_block_token.is_some(),
            "case {case:?}: block {index} must carry at least one side's token, got {block:?}"
        );

        assert_side_token(
            router,
            case,
            "first",
            first,
            block,
            block.first_block_token.as_deref(),
            first_seed,
        )
        .await;
        assert_side_token(
            router,
            case,
            "second",
            second,
            block,
            block.second_block_token.as_deref(),
            second_seed,
        )
        .await;
    }
}

/// THE RULE over two snapshots of one lineage whose held sets the row states: the comparison
/// reports every index the two sides do not hold the same bytes at, whichever side holds it.
///
/// Each row builds its own lineage — an empty base with no parent, and one child of it per
/// side writing exactly the blocks the row gives that side — so the two sides share a lineage
/// while holding whatever the row says, in either relation to each other.
#[tokio::test]
async fn every_index_the_two_snapshots_differ_at_is_reported_as_changed() {
    let router = router();
    let case = "the lineages under comparison";

    let rows: Vec<Row> = vec![
        (
            "an index only the first side holds",
            1,
            vec![(0, 1), (9, 2)],
            vec![(0, 1)],
            vec![9],
        ),
        (
            "an index only the first side holds beside one both hold other bytes at",
            1,
            vec![(0, 1), (5, 2), (9, 3)],
            vec![(0, 1), (5, 4)],
            vec![5, 9],
        ),
        (
            "several indexes only the first side holds",
            1,
            vec![(0, 1), (1, 2), (2, 3), (3, 4)],
            vec![(0, 1)],
            vec![1, 2, 3],
        ),
        (
            "an index only the second side holds",
            1,
            vec![(0, 1)],
            vec![(0, 1), (7, 5)],
            vec![7],
        ),
        (
            "each side holding an index the other does not",
            1,
            vec![(0, 1), (4, 6)],
            vec![(0, 1), (8, 7)],
            vec![4, 8],
        ),
        (
            // The least a side may hold and still be comparable at all: one block, at an
            // index the other side holds nothing at, so every index either side holds is
            // reported (a side holding NO block is refused instead, which
            // `super::changed_blocks_between_snapshots::an_empty_snapshot_on_either_side_is_refused`
            // asserts).
            "a first side holding a single block the second does not hold",
            1,
            vec![(1, 8)],
            vec![(0, 1), (3, 2)],
            vec![0, 1, 3],
        ),
        (
            "high indexes over a larger volume",
            4,
            vec![(2048, 9), (8191, 10)],
            vec![(2048, 11)],
            vec![2048, 8191],
        ),
        (
            "a second side holding the same bytes everywhere it holds a block",
            2,
            vec![(0, 21), (5, 22), (6, 23)],
            vec![(5, 22)],
            vec![0, 6],
        ),
    ];

    for (case_row, volume_size, first_blocks, second_blocks, expected) in rows {
        let base = sealed_snapshot(&router, case, volume_size, None, &[]).await;
        let first = sealed_snapshot(&router, case, volume_size, Some(&base), &first_blocks).await;
        let second = sealed_snapshot(&router, case, volume_size, Some(&base), &second_blocks).await;

        let reply = compared(&router, case_row, &first, &second, "maxResults=10000").await;
        let blocks = reported(&reply);
        let indexes: Vec<i32> = blocks.iter().map(|block| block.block_index).collect();
        assert_eq!(
            indexes, expected,
            "case {case_row:?}: expected the changed indexes {expected:?}, got {}",
            reply.json()
        );
        assert_blocks_are_the_indexes_the_sides_differ_at(
            &router,
            case_row,
            &first,
            &second,
            &first_blocks,
            &second_blocks,
            &blocks,
        )
        .await;
    }
}

/// One row of the direction table: the case, the first side and the `(block index, byte
/// seed)` pairs it holds, the second side and the pairs it holds, and the changed indexes the
/// comparison must report.
type DirectionRow<'a> = (
    &'a str,
    &'a str,
    &'a [(i32, u8)],
    &'a str,
    &'a [(i32, u8)],
    Vec<i32>,
);

/// THE SAME RULE over a parent and the child that inherited from it, in BOTH directions: the
/// child's own block is reported whichever side of the comparison the child is, carrying the
/// token of the side that holds it — a child inherits every block of its parent, so reversing
/// the pair is what leaves the index the child alone holds on the FIRST side.
#[tokio::test]
async fn a_block_the_child_alone_holds_is_reported_in_both_directions() {
    let router = router();
    let case = "a parent and the child that added one block";

    // The parent holds two blocks; the child inherits both, rewrites one with other bytes
    // and adds one of its own.
    let parent_blocks = vec![(0, 31), (5, 32)];
    let child_writes = vec![(5, 33), (9, 34)];
    let child_blocks = vec![(0, 31), (5, 33), (9, 34)];

    let parent = sealed_snapshot(&router, case, 2, None, &parent_blocks).await;
    let child = sealed_snapshot(&router, case, 2, Some(&parent), &child_writes).await;

    let directions: Vec<DirectionRow<'_>> = vec![
        (
            "the child as the second side of the comparison",
            parent.as_str(),
            &parent_blocks,
            child.as_str(),
            &child_blocks,
            vec![5, 9],
        ),
        (
            "the same pair reversed, so the first side holds the added block",
            child.as_str(),
            &child_blocks,
            parent.as_str(),
            &parent_blocks,
            vec![5, 9],
        ),
    ];

    for (case, first, first_blocks, second, second_blocks, expected) in directions {
        let reply = compared(&router, case, first, second, "").await;
        let blocks = reported(&reply);
        let indexes: Vec<i32> = blocks.iter().map(|block| block.block_index).collect();
        assert_eq!(
            indexes, expected,
            "case {case:?}: expected the changed indexes {expected:?}, got {}",
            reply.json()
        );
        assert_blocks_are_the_indexes_the_sides_differ_at(
            &router,
            case,
            first,
            second,
            first_blocks,
            second_blocks,
            &blocks,
        )
        .await;
    }
}
