// SPDX-License-Identifier: CC0-1.0

//! What a destination a write's rules do NOT name holds for that write's key — nothing, from
//! the write onwards — and what REPEATED looks at a replication change: nothing at all.
//!
//! The rule under test:
//!
//! > Every copy a bucket's replication configuration calls for is made by the write that
//! > records the version, so where a key is copied is settled by that write: the destination of
//! > each covering rule holds the copy on the FIRST read after the write, and a destination no
//! > covering rule names holds nothing for that key on that read and on every later one,
//! > whenever it falls relative to the span the source version's `ReplicationStatus` settles on
//! > (`GetObjectOutput$ReplicationStatus`). A read reports that outcome and changes none of it,
//! > so looking again never produces a copy, never removes one and never moves the status back.
//!
//! Why the rule is stated this way: a rule applies to "the subset of objects" its filter selects
//! (`smithy_query(query="shape",shape="ReplicationRuleFilter")`) and `Priority` orders rules only
//! "whenever two or more replication rules conflict"
//! (`smithy_query(query="doc",shape="ReplicationRule",member="Priority")`), so with disjoint
//! filters each key has exactly one covering rule and exactly one destination. A client that
//! wants to establish that routing watches the OTHER destination for a while after the copy it
//! expected arrived; this suite states what that watching can ever find, as a CONDITION rather
//! than as a span: the looks are taken while the source version is still settling, at the look
//! that first reports the settled outcome, and after it, and every one of them must find the
//! other destination empty of the key.
//!
//! The rows differ along what the rule generalises over: WHICH of the two disjoint prefixes
//! covers the key (so each rule is in turn the one that must not receive the other's object),
//! how deep the key is, the bytes the write carries, and a key outside BOTH filters, which is
//! copied nowhere and so must stay absent from both destinations.
//!
//! What a fan-out of rules covering ONE key owes is [`super::replication_fan_out`]'s rule, and
//! the routing and read-back of the priorities themselves is
//! [`super::replication_prefix_routing`]'s; this suite states the ABSENCE at the destination a
//! key's rule does not name, held across the whole settling of the write, and the inertness of
//! the reads that establish it.

use std::time::Instant;

use service_com_amazonaws_s3_amazons3::state::{
    REPLICATION_STATUS_COMPLETED, REPLICATION_STATUS_REPLICA,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes};
use super::bucket_replication::versioned_bucket;
use super::object_and_tagging_roundtrip::text;
use super::replication_prefix_routing::{get_object, head_object, listed_keys, prefix_rule};
use super::replication_settling::{POLL_INTERVAL, SETTLED_STATUSES, SETTLE_DEADLINE};

/// "The Amazon Resource Name (ARN) of the Identity and Access Management (IAM) role that Amazon
/// S3 assumes when replicating objects" (`ReplicationConfiguration$Role`). This suite mounts S3
/// alone, so no IAM answers about the role and nothing is withheld.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/s3-stray-absence-role";

/// The `x-amz-replication-status` header both halves of a replication are read through.
const STATUS_HEADER: &str = "x-amz-replication-status";

/// The source bucket every row writes into, and the two destinations its two rules name.
const SOURCE: &str = "stray-absence-source";
/// See [`SOURCE`].
const EAST: &str = "stray-absence-east";
/// See [`SOURCE`].
const WEST: &str = "stray-absence-west";

/// The prefix each of the two rules filters on — disjoint, so no key is selected by both.
const EAST_PREFIX: &str = "east/";
/// See [`EAST_PREFIX`].
const WEST_PREFIX: &str = "west/";

/// How many looks at the other destination a row takes at the least, so the absence is
/// established by more than the one read the write is answered with — some of them before the
/// source version's status has settled and at least one after.
///
/// A COUNT of looks, never a span: nothing here waits a fixed time, and the loop that takes them
/// ends on the settled CONDITION.
const LEAST_LOOKS: usize = 4;

/// `PUT /<source>?replication` with the two disjoint-prefix rules, written through the rule
/// builder the routing suite owns ([`super::replication_prefix_routing::prefix_rule`]).
async fn configure(router: &MultiServiceRouter) {
    let body = format!(
        "<ReplicationConfiguration><Role>{ROLE_ARN}</Role>{}{}</ReplicationConfiguration>",
        prefix_rule("east-feed", 1, EAST_PREFIX, EAST),
        prefix_rule("west-feed", 2, WEST_PREFIX, WEST),
    );
    let configured = send(router, "PUT", &format!("/{SOURCE}?replication"), &[], &body).await;
    assert_eq!(
        configured.status,
        200,
        "setup: the two-rule configuration must be accepted, got {} with {:?}",
        configured.status,
        text(&configured)
    );
}

/// Every key `ListObjectVersions` reports for `bucket`, one entry per stored VERSION — which is
/// how a row establishes that repeated reads neither copied a second version in nor took one
/// away.
async fn listed_versions(router: &MultiServiceRouter, bucket: &str) -> Vec<String> {
    let listing = send(router, "GET", &format!("/{bucket}?versions"), &[], "").await;
    assert_eq!(
        listing.status,
        200,
        "the version listing of {bucket:?} must be served, got {} with {:?}",
        listing.status,
        text(&listing)
    );
    listing.elements("Key")
}

/// Assert, for ONE look, that the bucket named `bucket` holds nothing at all for `key`: the read
/// is refused, so is the head of it, and no listing of that bucket names it.
async fn holds_nothing(router: &MultiServiceRouter, case: &str, bucket: &str, key: &str) {
    let absent = get_object(router, bucket, key).await;
    assert_eq!(
        absent.status,
        404,
        "case {case:?}: expected {key:?} to be absent from {bucket:?}, got {} with {:?}",
        absent.status,
        text(&absent)
    );
    let headed = head_object(router, bucket, key).await;
    assert_eq!(
        headed.status, 404,
        "case {case:?}: expected {key:?} not to be headable in {bucket:?}, got {}",
        headed.status
    );
    let listed = listed_keys(router, bucket).await;
    assert!(
        !listed.contains(&key.to_string()),
        "case {case:?}: expected {bucket:?} not to list {key:?}, got {listed:?}"
    );
}

/// The `x-amz-replication-status` the source version at `key` reports right now, or `None` when
/// the answer carries none.
async fn source_status(router: &MultiServiceRouter, case: &str, key: &str) -> Option<String> {
    let source = head_object(router, SOURCE, key).await;
    assert_eq!(
        source.status,
        200,
        "case {case:?}: the source version {key:?} must read back, got {} with {:?}",
        source.status,
        text(&source)
    );
    source.header(STATUS_HEADER)
}

/// Watch the destination named `other` for `key` until the SOURCE version has settled and at
/// least [`LEAST_LOOKS`] looks have been taken, answering the status it settled on.
///
/// Every look asserts the absence, so the window a client would hold over the other destination
/// is held here as a condition: the loop ends when the replication is no longer in flight, not
/// after a span, and a row that needed a fixed wait could not be written.
async fn absence_until_settled(
    router: &MultiServiceRouter,
    case: &str,
    key: &str,
    other: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut looks = 0usize;
    loop {
        holds_nothing(router, case, other, key).await;
        let status = source_status(router, case, key).await.unwrap_or_else(|| {
            panic!("case {case:?}: a version a rule covers must report {STATUS_HEADER}")
        });
        looks += 1;
        if SETTLED_STATUSES.contains(&status.as_str()) && looks >= LEAST_LOOKS {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the replication of {key:?} to settle, the last status read \
             was {status:?} after {looks} look(s)"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the key written, the destination the rule covering it names (`None` for a key no
/// rule selects), and the bytes the write carries.
struct Row {
    case: &'static str,
    key: &'static str,
    /// `Some(destination)` is the ONE bucket the key is copied into; `None` is a key outside both
    /// filters, which is copied nowhere — so BOTH destinations have to stay empty of it.
    into: Option<&'static str>,
    body: &'static [u8],
}

/// The rows: one key under each of the two disjoint prefixes (so each destination is in turn the
/// one that must receive nothing), a deeper key under one of them, and a key under neither.
const ROWS: [Row; 4] = [
    Row {
        case: "a key the east rule covers",
        key: "east/first.txt",
        into: Some(EAST),
        body: b"the bytes the east feed's rule routes",
    },
    Row {
        case: "a key the west rule covers",
        key: "west/first.bin",
        into: Some(WEST),
        body: &[0u8, 255, 7, 7, 255, 0],
    },
    Row {
        case: "a deeper key the east rule covers",
        key: "east/nested/second.txt",
        into: Some(EAST),
        body: b"",
    },
    Row {
        case: "a key no rule covers",
        key: "north/first.txt",
        into: None,
        body: b"outside both filters",
    },
];

/// RULE: the destination a key's own rule does not name holds nothing for that key — on the first
/// read after the write and on every later one, across the whole settling of the source version —
/// while the destination its rule does name holds the copy already on that first read; and none of
/// those reads changes anything, so the copy stays one version and the settled status stays
/// settled.
#[tokio::test]
async fn a_destination_no_covering_rule_names_never_holds_the_key() {
    let router = router();
    for bucket in [SOURCE, EAST, WEST] {
        versioned_bucket(&router, bucket).await;
    }
    configure(&router).await;

    for row in ROWS {
        let case = row.case;
        let written = send_bytes(
            &router,
            "PUT",
            &format!("/{SOURCE}/{}", row.key),
            &[("content-type", "application/octet-stream")],
            row.body,
        )
        .await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: the write of {:?} must be accepted, got {} with {:?}",
            row.key,
            written.status,
            text(&written)
        );
        let version = written.header("x-amz-version-id").unwrap_or_else(|| {
            panic!(
                "case {case:?}: a versioned write of {:?} must report a version id, got headers \
                 {:?}",
                row.key, written.headers
            )
        });

        let Some(destination) = row.into else {
            // A key no rule selects is copied nowhere, so BOTH destinations stay empty of it
            // however often they are looked at, and the source version reports no replication at
            // all rather than one that is still in flight.
            for _ in 0..LEAST_LOOKS {
                for elsewhere in [EAST, WEST] {
                    holds_nothing(&router, case, elsewhere, row.key).await;
                }
                assert_eq!(
                    source_status(&router, case, row.key).await,
                    None,
                    "case {case:?}: expected {:?} to report no replication status",
                    row.key
                );
            }
            continue;
        };
        let other = if destination == EAST { WEST } else { EAST };

        // The copy is there on the FIRST read after the write — taken before anything is waited
        // for, so while the source version may still report its in-flight status — byte-identical,
        // under the source's own version id, and reading back as the replica it is.
        let replica = get_object(&router, destination, row.key).await;
        assert_eq!(
            replica.status,
            200,
            "case {case:?}: expected {:?} in {destination:?} on the first read after the write, \
             got {} with {:?}",
            row.key,
            replica.status,
            text(&replica)
        );
        assert_eq!(
            replica.body.as_ref(),
            row.body,
            "case {case:?}: expected the copy in {destination:?} to carry the source's bytes, got \
             {:?}",
            replica.body
        );
        assert_eq!(
            replica.header(STATUS_HEADER).as_deref(),
            Some(REPLICATION_STATUS_REPLICA),
            "case {case:?}: expected the copy in {destination:?} to report \
             {REPLICATION_STATUS_REPLICA:?}, got {:?}",
            replica.header(STATUS_HEADER)
        );
        assert_eq!(
            replica.header("x-amz-version-id").as_deref(),
            Some(version.as_str()),
            "case {case:?}: expected the copy in {destination:?} under the source's version id \
             {version:?}, got {:?}",
            replica.header("x-amz-version-id")
        );

        // And the other rule's destination holds nothing for the key at every look taken while the
        // source version is still settling, at the look that first reports the settled outcome,
        // and after it.
        let settled = absence_until_settled(&router, case, row.key, other).await;
        assert_eq!(
            settled, REPLICATION_STATUS_COMPLETED,
            "case {case:?}: expected the source version of {:?} to settle on \
             {REPLICATION_STATUS_COMPLETED:?}, got {settled:?}",
            row.key
        );

        // None of those reads changed anything: the destination still holds exactly one version of
        // the key, and the status it settled on is still the one reported.
        let versions: Vec<String> = listed_versions(&router, destination)
            .await
            .into_iter()
            .filter(|held| held == row.key)
            .collect();
        assert_eq!(
            versions.len(),
            1,
            "case {case:?}: expected {destination:?} to hold exactly one version of {:?} after the \
             looks, got {versions:?}",
            row.key
        );
        assert_eq!(
            source_status(&router, case, row.key).await.as_deref(),
            Some(REPLICATION_STATUS_COMPLETED),
            "case {case:?}: expected the settled status to stay reported for {:?}",
            row.key
        );
    }
}
