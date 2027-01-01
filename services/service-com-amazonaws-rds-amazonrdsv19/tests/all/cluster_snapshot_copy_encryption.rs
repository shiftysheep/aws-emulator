// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ENCRYPTION a `CopyDBClusterSnapshot` gives the copy it makes.
//!
//! RULE: a DB cluster snapshot copy carries the encryption of the snapshot it is copied
//! FROM and adds none — "If you copy an unencrypted DB cluster snapshot and specify a value
//! for the `KmsKeyId` parameter, an error is returned"
//! (`smithy_query(query="doc",shape="CopyDBClusterSnapshotMessage",member="KmsKeyId")`) — so
//! a copy that names a key for an unencrypted source is refused with HTTP 400
//! `InvalidParameterValue` and mints nothing, while a key named for an ENCRYPTED source
//! re-keys the copy, and a copy that names no key is encrypted exactly as its source is.
//!
//! The refusal is asserted over a TABLE spanning what the rule generalises over: each of the
//! four spellings `KmsKeyId` admits ("the key ARN, key ID, alias ARN, or alias name for the
//! Amazon Web Services KMS key") crossed with both forms the source identifier takes in the
//! copy's own Region (a plain identifier and the snapshot's ARN), since the rule is about
//! encryption being ADDED and not about how either value was spelled. Each row also reads the
//! target back: a refused copy records nothing, so the describe that would report it answers
//! the modelled 404 instead.
//!
//! Every call goes over the wire as a real awsQuery form POST through the shared harness, and
//! AWS KMS is mounted beside this service on ONE engine exactly as the assembled router mounts
//! them, so the key each row names is owned by the service that answers for it.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, expect_error, expect_ok, optional_text, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{emulator, kms};

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The cluster whose snapshot is UNENCRYPTED, and that snapshot.
const PLAIN_CLUSTER: &str = "emu-copy-enc-plain-cluster";
const PLAIN_SNAPSHOT: &str = "emu-copy-enc-plain-snap";

/// The cluster whose snapshot is ENCRYPTED under the fixture's key, and that snapshot.
const ENCRYPTED_CLUSTER: &str = "emu-copy-enc-encrypted-cluster";
const ENCRYPTED_SNAPSHOT: &str = "emu-copy-enc-encrypted-snap";

/// The alias the fixture points at its key, which is the third and fourth spelling
/// `KmsKeyId` admits.
const ALIAS: &str = "alias/emu-copy-enc-key";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The ARN a DB cluster snapshot of this account carries
/// (`arn:aws:rds:<region>:<account>:cluster-snapshot:<identifier>`).
fn snapshot_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster-snapshot:{identifier}")
}

/// What the rows below drive: the router, and the one key of this account in every spelling
/// `KmsKeyId` admits.
struct Fixture {
    router: MultiServiceRouter,
    /// The key's ARN, which is also what a resource encrypted under it reports.
    key_arn: String,
    /// Its bare key id.
    key_id: String,
}

impl Fixture {
    /// The ARN form of the alias, the fourth spelling the member admits.
    fn alias_arn(&self) -> String {
        format!("arn:aws:kms:{REGION}:{ACCOUNT}:{ALIAS}")
    }

    /// The one key, named in each of the four spellings `KmsKeyId` admits, with the case text
    /// each contributes.
    fn key_spellings(&self) -> Vec<(String, String)> {
        vec![
            ("the key ARN".to_string(), self.key_arn.clone()),
            ("the bare key id".to_string(), self.key_id.clone()),
            ("the alias name".to_string(), ALIAS.to_string()),
            ("the alias ARN".to_string(), self.alias_arn()),
        ]
    }
}

/// Poll a report until the resource it names reports `Status` `available`.
async fn settled(router: &MultiServiceRouter, case: &str, action: &'static str, parameters: &[(&str, String)]) {
    poll_until(
        case,
        "the resource reaching available",
        || call(router, action, parameters),
        |status, body| status == 200 && optional_text(body, "Status").as_deref() == Some("available"),
    )
    .await;
}

/// Create `cluster` — encrypted under `key` when one is given — and take `snapshot` of it,
/// waiting until both report `available`, which is the state a copy can be made in.
async fn snapshotted_cluster(
    router: &MultiServiceRouter,
    cluster: &str,
    snapshot: &str,
    key: Option<&str>,
) {
    let mut request: Vec<(&str, String)> = params![
        "DBClusterIdentifier" => cluster,
        "Engine" => "aurora-postgresql",
        "MasterUsername" => "emuadmin",
        "MasterUserPassword" => "emu-Secret-99",
    ]
    .to_vec();
    if let Some(key) = key {
        request.push(("StorageEncrypted", "true".to_string()));
        request.push(("KmsKeyId", key.to_string()));
    }
    expect_ok(cluster, call(router, "CreateDBCluster", &request).await);
    let cluster_parameters: Vec<(&str, String)> =
        params!["DBClusterIdentifier" => cluster].to_vec();
    poll_until(
        cluster,
        "the cluster reaching available",
        || call(router, "DescribeDBClusters", &cluster_parameters),
        |status, body| status == 200 && optional_text(body, "Status").as_deref() == Some("available"),
    )
    .await;
    expect_ok(
        snapshot,
        call(
            router,
            "CreateDBClusterSnapshot",
            &params![
                "DBClusterIdentifier" => cluster,
                "DBClusterSnapshotIdentifier" => snapshot,
            ],
        )
        .await,
    );
    settled(
        router,
        snapshot,
        "DescribeDBClusterSnapshots",
        &params!["DBClusterSnapshotIdentifier" => snapshot],
    )
    .await;
}

/// Stand the fixture up: the key with its alias, and the two sources every row copies — one
/// unencrypted cluster snapshot and one encrypted under that key.
async fn fixture() -> Fixture {
    let (router, _engine) = emulator();
    let created = kms(&router)
        .create_key()
        .description("the key the copies below name")
        .send()
        .await
        .expect("the emulated KMS creates the key");
    let metadata = created
        .key_metadata()
        .expect("the created key reports its metadata");
    let key_id = metadata.key_id().to_string();
    let key_arn = metadata
        .arn()
        .expect("the created key reports its ARN")
        .to_string();
    kms(&router)
        .create_alias()
        .alias_name(ALIAS)
        .target_key_id(&key_id)
        .send()
        .await
        .expect("the emulated KMS points the alias at the key");

    snapshotted_cluster(&router, PLAIN_CLUSTER, PLAIN_SNAPSHOT, None).await;
    snapshotted_cluster(
        &router,
        ENCRYPTED_CLUSTER,
        ENCRYPTED_SNAPSHOT,
        Some(&key_arn),
    )
    .await;

    Fixture {
        router,
        key_arn,
        key_id,
    }
}

#[tokio::test]
async fn a_key_named_for_an_unencrypted_source_is_refused_and_mints_nothing() {
    let fixture = fixture().await;

    // Both forms the source identifier takes for a source in the copy's own Region: "If the
    // source snapshot is in the same Amazon Web Services Region as the copy, specify a valid
    // DB snapshot identifier" — otherwise its ARN, which names the same snapshot here.
    let source_forms: [(&str, String); 2] = [
        ("a plain source identifier", PLAIN_SNAPSHOT.to_string()),
        ("the source's ARN", snapshot_arn(PLAIN_SNAPSHOT)),
    ];

    for (source_index, (source_case, source)) in source_forms.iter().enumerate() {
        for (key_index, (key_case, key)) in fixture.key_spellings().into_iter().enumerate() {
            let case = format!("{source_case} with {key_case}");
            let target = format!("emu-copy-enc-refused-s{source_index}-k{key_index}");
            let body = expect_error(
                &case,
                call(
                    &fixture.router,
                    "CopyDBClusterSnapshot",
                    &params![
                        "SourceDBClusterSnapshotIdentifier" => source,
                        "TargetDBClusterSnapshotIdentifier" => target,
                        "KmsKeyId" => key,
                    ],
                )
                .await,
                400,
                "InvalidParameterValue",
            );
            let stated = text(&body, "Message");
            let expected =
                ::service_common::rds_cluster_snapshot_copy_encryption::COPY_ADDS_ENCRYPTION_MESSAGE;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?} in {body}"
            );
            // The sentence states what the API does not do: it carries nothing of the request.
            assert!(
                !stated.contains(&key) && !stated.contains(&target),
                "case {case:?}: the sentence must echo nothing of the request, got {stated:?}"
            );

            // The refusal is terminal: nothing was minted, so the report that would name the
            // copy answers the modelled 404 instead.
            let gone = expect_error(
                &case,
                call(
                    &fixture.router,
                    "DescribeDBClusterSnapshots",
                    &params!["DBClusterSnapshotIdentifier" => target],
                )
                .await,
                404,
                "DBClusterSnapshotNotFoundFault",
            );
            let not_found = text(&gone, "Message");
            let expected_not_found = format!("DBClusterSnapshot not found: {target}");
            assert_eq!(
                not_found, expected_not_found,
                "case {case:?}: expected {expected_not_found:?}, got {not_found:?} in {gone}"
            );
        }
    }
}

/// One accepted copy: the source it is made from, the key it names (if any), and the
/// encryption the copy must report.
struct AcceptedCopy {
    case: &'static str,
    source: &'static str,
    /// Which spelling of the key the request names, or `None` for a copy that names none.
    key: Option<Spelling>,
    /// `StorageEncrypted` the copy must report.
    encrypted: bool,
    /// Whether the copy must report a `KmsKeyId` at all; when it does it is the one key this
    /// fixture holds, whichever spelling named it.
    keyed: bool,
}

/// Which spelling of the fixture's key an accepted row names it by.
#[derive(Clone, Copy)]
enum Spelling {
    KeyArn,
    AliasName,
}

/// The copies the rule ACCEPTS, spanning the source's encryption and whether the request
/// names a key — the legal neighbours of the refusal above.
const ACCEPTED: [AcceptedCopy; 4] = [
    AcceptedCopy {
        case: "an unencrypted source copied without a key",
        source: PLAIN_SNAPSHOT,
        key: None,
        encrypted: false,
        keyed: false,
    },
    AcceptedCopy {
        case: "an encrypted source copied without a key",
        source: ENCRYPTED_SNAPSHOT,
        key: None,
        encrypted: true,
        keyed: true,
    },
    AcceptedCopy {
        case: "an encrypted source re-keyed by the copy",
        source: ENCRYPTED_SNAPSHOT,
        key: Some(Spelling::KeyArn),
        encrypted: true,
        keyed: true,
    },
    AcceptedCopy {
        case: "an encrypted source re-keyed through an alias",
        source: ENCRYPTED_SNAPSHOT,
        key: Some(Spelling::AliasName),
        encrypted: true,
        keyed: true,
    },
];

#[tokio::test]
async fn an_accepted_copy_reports_the_encryption_of_the_snapshot_it_was_made_from() {
    let fixture = fixture().await;

    for (index, row) in ACCEPTED.iter().enumerate() {
        let target = format!("emu-copy-enc-made-{index}");
        let mut request: Vec<(&str, String)> = params![
            "SourceDBClusterSnapshotIdentifier" => row.source,
            "TargetDBClusterSnapshotIdentifier" => target,
        ]
        .to_vec();
        if let Some(spelling) = row.key {
            let named = match spelling {
                Spelling::KeyArn => fixture.key_arn.clone(),
                Spelling::AliasName => ALIAS.to_string(),
            };
            request.push(("KmsKeyId", named));
        }
        let copied = expect_ok(
            row.case,
            call(&fixture.router, "CopyDBClusterSnapshot", &request).await,
        );

        // The copy the call answered, and the copy the store holds once the clock has made it
        // available: both report the encryption of the SOURCE, never of the request.
        let reported = text(&copied, "StorageEncrypted");
        assert_eq!(
            reported,
            row.encrypted.to_string(),
            "case {:?}: expected StorageEncrypted {}, got {reported:?} in {copied}",
            row.case,
            row.encrypted
        );
        let answered_key = optional_text(&copied, "KmsKeyId");
        assert_eq!(
            answered_key.as_deref(),
            row.keyed.then_some(fixture.key_arn.as_str()),
            "case {:?}: expected the copy's key to be {:?}, got {answered_key:?} in {copied}",
            row.case,
            row.keyed.then_some(fixture.key_arn.as_str())
        );

        settled(
            &fixture.router,
            row.case,
            "DescribeDBClusterSnapshots",
            &params!["DBClusterSnapshotIdentifier" => target],
        )
        .await;
        let described = expect_ok(
            row.case,
            call(
                &fixture.router,
                "DescribeDBClusterSnapshots",
                &params!["DBClusterSnapshotIdentifier" => target],
            )
            .await,
        );
        let stored = text(&described, "StorageEncrypted");
        assert_eq!(
            stored,
            row.encrypted.to_string(),
            "case {:?}: the STORED copy reports StorageEncrypted {}, got {stored:?} in \
             {described}",
            row.case,
            row.encrypted
        );
        let stored_key = optional_text(&described, "KmsKeyId");
        assert_eq!(
            stored_key.as_deref(),
            row.keyed.then_some(fixture.key_arn.as_str()),
            "case {:?}: the STORED copy reports the key {:?}, got {stored_key:?} in {described}",
            row.case,
            row.keyed.then_some(fixture.key_arn.as_str())
        );
    }
}
