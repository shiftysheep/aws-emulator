// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ENCRYPTION a `CopyDBClusterSnapshot` gives the copy it makes.
//!
//! RULE: a cluster snapshot copy carries the encryption of the snapshot it is copied FROM and
//! adds none — "If you copy an unencrypted cluster snapshot and specify a value for the
//! `KmsKeyId` parameter, an error is returned"
//! (`smithy_query(query="doc",shape="CopyDBClusterSnapshotMessage",member="KmsKeyId")`) — so a
//! copy that names a key for an unencrypted source is refused with HTTP 400
//! `InvalidParameterValue` and mints nothing, while a key named for an ENCRYPTED source
//! re-keys the copy, and a copy that names no key is encrypted exactly as its source is.
//!
//! The refusal is asserted over a TABLE spanning what the rule generalises over: the forms the
//! source identifier takes in the copy's own Region (a plain identifier and the snapshot's ARN)
//! crossed with the forms `KmsKeyId` admits ("the Amazon Resource Name (ARN), KMS key
//! identifier, or the KMS key alias"), since the rule is about encryption being ADDED and not
//! about how either value was spelled. Each row also reads the target back: a refused copy
//! records nothing, so the describe that would report it answers the modelled 404 instead.
//!
//! Every call goes over the real wire protocol (awsQuery form bodies in, XML out) through the
//! shared harness in [`crate::cluster_lifecycle`].

use std::time::{Duration, Instant};

use crate::cluster_lifecycle::{error_code, opt_text, text, Docdb, REGION};

/// The cluster whose final snapshot is UNENCRYPTED, and that snapshot.
const PLAIN_CLUSTER: &str = "copy-enc-plain-cluster";
const PLAIN_SNAPSHOT: &str = "copy-enc-plain-snap";

/// The cluster whose final snapshot is ENCRYPTED, and that snapshot.
const ENCRYPTED_CLUSTER: &str = "copy-enc-keyed-cluster";
const ENCRYPTED_SNAPSHOT: &str = "copy-enc-keyed-snap";

/// The key the encrypted cluster is created under, as a `KmsKeyId` ARN.
const SOURCE_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555";

/// Another key, named by the copies that ask for one — the second key a re-keyed copy is
/// encrypted under.
const OTHER_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/66666666-7777-8888-9999-aaaaaaaaaaaa";

/// The alias form of a key reference, the other spelling `KmsKeyId` admits.
const ALIAS_KEY: &str = "alias/aws/rds";

/// How long the poll loops below keep looking: far longer than the window the service owes a
/// new cluster or snapshot, so a loaded or slow host cannot decide the outcome.
const AVAILABLE_DEADLINE: Duration = Duration::from_secs(30);

/// The ARN form a cluster snapshot carries, as `DbClusterSnapshotRecord::arn` builds it.
fn snapshot_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:000000000000:cluster-snapshot:{identifier}")
}

/// Ask `action` for `identifier` until the record it reports is `available`, and answer that
/// response.
///
/// A new cluster or snapshot is created in a transient status and the clock owes it
/// `available`; the service never sleeps for that, so a test that needs the settled record
/// looks again until the CONDITION holds rather than waiting a fixed time.
async fn poll_until_available(
    docdb: &Docdb,
    case: &str,
    action: &str,
    member: &str,
    identifier: &str,
) -> String {
    let deadline = Instant::now() + AVAILABLE_DEADLINE;
    loop {
        let xml = docdb.ok(case, action, &[(member, identifier)]).await;
        if text(&xml, "Status") == "available" {
            return xml;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {identifier} never reached `available`, last answer {xml}"
        );
        // Inside the poll loop: look again shortly rather than spinning the CPU.
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Create `cluster` — encrypted under `key` when one is given — and take `snapshot` of it as
/// the final snapshot of its delete, which is the one path this view writes a cluster snapshot
/// through. Both records are polled to `available`, the state a copy can be made in.
async fn snapshotted_cluster(docdb: &Docdb, cluster: &str, snapshot: &str, key: Option<&str>) {
    let mut params: Vec<(&str, &str)> = vec![
        ("DBClusterIdentifier", cluster),
        ("Engine", "docdb"),
        ("MasterUsername", "admin"),
        ("MasterUserPassword", "secret99"),
    ];
    if let Some(key) = key {
        params.push(("StorageEncrypted", "true"));
        params.push(("KmsKeyId", key));
    }
    docdb.ok(cluster, "CreateDBCluster", &params).await;
    poll_until_available(docdb, cluster, "DescribeDBClusters", "DBClusterIdentifier", cluster).await;
    docdb
        .ok(
            cluster,
            "DeleteDBCluster",
            &[
                ("DBClusterIdentifier", cluster),
                ("SkipFinalSnapshot", "false"),
                ("FinalDBSnapshotIdentifier", snapshot),
            ],
        )
        .await;
    poll_until_available(
        docdb,
        snapshot,
        "DescribeDBClusterSnapshots",
        "DBClusterSnapshotIdentifier",
        snapshot,
    )
    .await;
}

/// Both sources every table below copies: one unencrypted cluster snapshot and one encrypted
/// under [`SOURCE_KEY`].
async fn fixture() -> Docdb {
    let docdb = Docdb::new();
    snapshotted_cluster(&docdb, PLAIN_CLUSTER, PLAIN_SNAPSHOT, None).await;
    snapshotted_cluster(
        &docdb,
        ENCRYPTED_CLUSTER,
        ENCRYPTED_SNAPSHOT,
        Some(SOURCE_KEY),
    )
    .await;
    docdb
}

#[tokio::test]
async fn a_key_named_for_an_unencrypted_source_is_refused_and_mints_nothing() {
    let docdb = fixture().await;

    // Both forms the source identifier takes for a source in the copy's own Region: "If the
    // source cluster snapshot is in the same Amazon Web Services Region as the copy, specify a
    // valid snapshot identifier" — otherwise its ARN, which names the same snapshot here.
    let sources: [(&str, String); 2] = [
        ("a plain source identifier", PLAIN_SNAPSHOT.to_string()),
        ("the source's ARN", snapshot_arn(PLAIN_SNAPSHOT)),
    ];
    // The forms `KmsKeyId` admits: "the Amazon Resource Name (ARN), KMS key identifier, or the
    // KMS key alias for the KMS encryption key."
    let keys: [(&str, &str); 3] = [
        ("a key ARN", OTHER_KEY),
        ("a bare key id", "66666666-7777-8888-9999-aaaaaaaaaaaa"),
        ("a key alias", ALIAS_KEY),
    ];

    for (source_index, (source_case, source)) in sources.iter().enumerate() {
        for (key_index, (key_case, key)) in keys.iter().enumerate() {
            let case = format!("{source_case} with {key_case}");
            let target = format!("copy-enc-refused-s{source_index}-k{key_index}");
            let reply = docdb
                .call(
                    "CopyDBClusterSnapshot",
                    &[
                        ("SourceDBClusterSnapshotIdentifier", source.as_str()),
                        ("TargetDBClusterSnapshotIdentifier", target.as_str()),
                        ("KmsKeyId", key),
                    ],
                )
                .await;
            assert_eq!(
                reply.status, 400,
                "case {case:?}: expected the copy to be refused with 400, got {} with {}",
                reply.status, reply.xml
            );
            assert_eq!(
                error_code(&reply.xml),
                "InvalidParameterValue",
                "case {case:?}: got {}",
                reply.xml
            );
            let stated = text(&reply.xml, "Message");
            let expected =
                ::service_common::rds_cluster_snapshot_copy_encryption::COPY_ADDS_ENCRYPTION_MESSAGE;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?} in {}",
                reply.xml
            );
            // The sentence states what the API does not do: it carries nothing of the request.
            assert!(
                !stated.contains(key) && !stated.contains(target.as_str()),
                "case {case:?}: the sentence must echo nothing of the request, got {stated:?}"
            );

            // The refusal is terminal: nothing was minted, so the report that would name the
            // copy answers the modelled 404 instead.
            let gone = docdb
                .call(
                    "DescribeDBClusterSnapshots",
                    &[("DBClusterSnapshotIdentifier", target.as_str())],
                )
                .await;
            assert_eq!(
                gone.status, 404,
                "case {case:?}: a refused copy records nothing, so the describe answers 404, \
                 got {} with {}",
                gone.status, gone.xml
            );
            assert_eq!(
                error_code(&gone.xml),
                "DBClusterSnapshotNotFoundFault",
                "case {case:?}: got {}",
                gone.xml
            );
            let not_found = text(&gone.xml, "Message");
            let expected_not_found = format!("DBClusterSnapshot not found: {target}");
            assert_eq!(
                not_found, expected_not_found,
                "case {case:?}: expected {expected_not_found:?}, got {not_found:?} in {}",
                gone.xml
            );
        }
    }
}

/// One accepted copy: the source it is made from, the key the request names (if any), and the
/// encryption the copy must report.
struct AcceptedCopy {
    case: &'static str,
    source: &'static str,
    key: Option<&'static str>,
    /// `StorageEncrypted` the copy must report.
    encrypted: bool,
    /// The `KmsKeyId` the copy must report, or `None` for a copy that reports no key member.
    reported_key: Option<&'static str>,
}

/// The copies the rule ACCEPTS, spanning the source's encryption and whether the request names
/// a key — the legal neighbours of the refusal above.
const ACCEPTED: [AcceptedCopy; 4] = [
    AcceptedCopy {
        case: "an unencrypted source copied without a key",
        source: PLAIN_SNAPSHOT,
        key: None,
        encrypted: false,
        reported_key: None,
    },
    AcceptedCopy {
        case: "an encrypted source copied without a key",
        source: ENCRYPTED_SNAPSHOT,
        key: None,
        encrypted: true,
        reported_key: Some(SOURCE_KEY),
    },
    AcceptedCopy {
        case: "an encrypted source re-keyed by the copy",
        source: ENCRYPTED_SNAPSHOT,
        key: Some(OTHER_KEY),
        encrypted: true,
        reported_key: Some(OTHER_KEY),
    },
    AcceptedCopy {
        case: "an encrypted source re-keyed through an alias",
        source: ENCRYPTED_SNAPSHOT,
        key: Some(ALIAS_KEY),
        encrypted: true,
        reported_key: Some(ALIAS_KEY),
    },
];

#[tokio::test]
async fn an_accepted_copy_reports_the_encryption_of_the_snapshot_it_was_made_from() {
    let docdb = fixture().await;

    for (index, row) in ACCEPTED.iter().enumerate() {
        let target = format!("copy-enc-made-{index}");
        let mut params: Vec<(&str, &str)> = vec![
            ("SourceDBClusterSnapshotIdentifier", row.source),
            ("TargetDBClusterSnapshotIdentifier", target.as_str()),
        ];
        if let Some(key) = row.key {
            params.push(("KmsKeyId", key));
        }
        let copied = docdb.ok(row.case, "CopyDBClusterSnapshot", &params).await;

        // The copy the call answered, and the copy the store holds once the clock has made it
        // available: both report the encryption of the SOURCE, never encryption the request
        // asked to add.
        for (what, xml) in [
            ("the answered copy", copied.clone()),
            (
                "the stored copy",
                poll_until_available(
                    &docdb,
                    row.case,
                    "DescribeDBClusterSnapshots",
                    "DBClusterSnapshotIdentifier",
                    target.as_str(),
                )
                .await,
            ),
        ] {
            let reported = text(&xml, "StorageEncrypted");
            assert_eq!(
                reported,
                row.encrypted.to_string(),
                "case {:?}: {what} reports StorageEncrypted {}, got {reported:?} in {xml}",
                row.case,
                row.encrypted
            );
            let key = opt_text(&xml, "KmsKeyId");
            assert_eq!(
                key.as_deref(),
                row.reported_key,
                "case {:?}: {what} reports the key {:?}, got {key:?} in {xml}",
                row.case,
                row.reported_key
            );
        }
    }
}
