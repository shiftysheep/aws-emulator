// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ALPHABET a server-assigned resource id of this service is written
//! in, on every surface that publishes one and on the ARN that carries one as its resource-id
//! segment.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper this
//! test target has, as a real awsQuery form POST carrying the SigV4 credential scope the router
//! keys on, and every assertion reads the XML the emulator answered with.
//!
//! The rule under test: a resource id Amazon RDS assigns a regional resource — `DbiResourceId`,
//! `DbClusterResourceId`, `DBClusterEndpointResourceIdentifier`, and every other `<kind>-`
//! prefixed id of that family — is a fixed-width rendering of opaque bytes in the base32
//! alphabet of RFC 4648, so its token is [`RESOURCE_ID_TOKEN_LEN`] characters drawn only from
//! [`BASE32_ALPHABET`] (`A`-`Z` and the digits `2`-`7`) and never carries one of the four digits
//! that alphabet leaves out. The width is what 16 opaque bytes render to in that alphabet (26
//! characters carry 130 bits), and the alphabet is the one this service's other published opaque
//! id is already recorded as carrying — the lowercase reading of base32 an automated backup's own
//! `ab-` id is published in (`crate::automated_backup_id_token_form`). The model states no
//! pattern for any of these members (`smithy_query` shape=DBClusterAutomatedBackup, member
//! `DbClusterResourceId`: "The resource ID for the source DB cluster"), so the FORM is recorded
//! behaviour. The `cluster-auto-backup` ARN both DB cluster automated backup operations publish
//! carries an id of its OWN instead (`crate::cluster_automated_backup_arn_resource_id`), which
//! is what the second test below pins it against.
//!
//! The rows span what the rule generalises over: the KIND of resource the id belongs to (a DB
//! cluster, a DB instance, a custom endpoint of a cluster), the engine it runs and the Region it
//! was created in — and the backup suite crosses both envelopes that publish a cluster automated
//! backup, the report's and the delete's.
//!
//! Nothing here waits on the clock: the one condition a call leaves pending is waited for by
//! polling a REPORTING call through the one poll loop this test target has
//! (`crate::lifecycle_poll_loops::poll_until`).

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_automated_backup_arn_resource_id::assert_arn_form;

use crate::db_instances::{
    call_in, emulator, expect_ok, optional_text, subtrees, text, REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// The characters a server-assigned resource id's token is drawn from: the base32 alphabet of
/// RFC 4648, upper case — `A`-`Z` and the digits `2`-`7`.
///
/// Source: the alphabet this service renders an opaque published id in, which
/// `crate::automated_backup_id_token_form` pins in its lowercase reading for the one such id the
/// corpus records in full (an automated backup's own `ab-` id). A rendering in it never carries
/// `0`, `1`, `8` or `9`, which is what the rows below check each published id against.
const BASE32_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// The digits base32 leaves out, asserted on by name so a failure says which one was published.
const DIGITS_OUTSIDE_BASE32: [char; 4] = ['0', '1', '8', '9'];

/// How many characters a server-assigned id of a REGIONAL resource of this service carries after
/// its `<kind>-` prefix: the width 16 opaque bytes render to in [`BASE32_ALPHABET`], and the
/// width AWS writes `DbClusterResourceId` and `DbiResourceId` in.
const RESOURCE_ID_TOKEN_LEN: usize = 26;

/// The prefix each published resource id carries, per the member that publishes it.
const CLUSTER_RESOURCE_ID_PREFIX: &str = "cluster-";
const INSTANCE_RESOURCE_ID_PREFIX: &str = "db-";
const ENDPOINT_RESOURCE_ID_PREFIX: &str = "cluster-endpoint-";

/// The segment a DB cluster automated backup's ARN carries its source cluster's resource id
/// behind (`RestoreDBClusterToPointInTime$TagSpecifications`: "Valid Values: cluster-auto-backup
/// - The DB cluster's automated backup").
const BACKUP_ARN_SEGMENT: &str = ":cluster-auto-backup:";

/// The master user the resources below are created with, and its password: test credentials, and
/// the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-77";

/// One row of the resource-id table: a cluster to create in `region`, with the DB instance and
/// the custom endpoint created on it, so one row publishes an id of all three kinds.
struct Row {
    case: &'static str,
    cluster: &'static str,
    /// The engine the cluster runs, and the engine family its member instance is created with.
    engine: &'static str,
    instance: &'static str,
    instance_class: &'static str,
    endpoint: &'static str,
    region: &'static str,
}

/// The rows differ along what the rule generalises over: the engine family, the Region, and the
/// endpoint type asked for.
const ROWS: &[Row] = &[
    Row {
        case: "an aurora-mysql cluster and its member instance",
        cluster: "emu-minted-mysql",
        engine: "aurora-mysql",
        instance: "emu-minted-mysql-1",
        instance_class: "db.r5.large",
        endpoint: "emu-minted-mysql-reads",
        region: REGION,
    },
    Row {
        case: "an aurora-postgresql cluster in another Region",
        cluster: "emu-minted-pg",
        engine: "aurora-postgresql",
        instance: "emu-minted-pg-1",
        instance_class: "db.r5.large",
        endpoint: "emu-minted-pg-reads",
        region: "eu-central-1",
    },
    Row {
        case: "an aurora-mysql cluster in a third Region",
        cluster: "emu-minted-apac",
        engine: "aurora-mysql",
        instance: "emu-minted-apac-1",
        instance_class: "db.r5.large",
        endpoint: "emu-minted-apac-reads",
        region: "ap-southeast-2",
    },
];

/// Assert that `id` is a resource id of this service's published form: the `prefix` its member
/// carries, then [`RESOURCE_ID_TOKEN_LEN`] characters of [`BASE32_ALPHABET`].
///
/// Answers the token, so a caller can compare the ids two members published.
fn assert_minted_resource_id(case: &str, which: &str, prefix: &str, id: &str) -> String {
    let token = id.strip_prefix(prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected {which} written {prefix}<token>, got {id:?}")
    });
    assert_eq!(
        token.len(),
        RESOURCE_ID_TOKEN_LEN,
        "case {case:?}: expected {which} whose token is {RESOURCE_ID_TOKEN_LEN} characters, got \
         {id:?}"
    );
    let stray: Vec<char> = token
        .chars()
        .filter(|character| !BASE32_ALPHABET.contains(*character))
        .collect();
    assert!(
        stray.is_empty(),
        "case {case:?}: expected {which} drawn from {BASE32_ALPHABET}, got {id:?} carrying \
         {stray:?}"
    );
    let left_out: Vec<char> = token
        .chars()
        .filter(|character| DIGITS_OUTSIDE_BASE32.contains(character))
        .collect();
    assert!(
        left_out.is_empty(),
        "case {case:?}: expected {which} to carry none of {DIGITS_OUTSIDE_BASE32:?}, got {id:?} \
         carrying {left_out:?}",
    );
    token.to_string()
}

/// `DescribeDBClusters` for one cluster of one Region, as the HTTP status and the body.
async fn read_cluster(router: &MultiServiceRouter, region: &str, cluster: &str) -> (u16, String) {
    call_in(
        router,
        region,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", cluster)],
    )
    .await
}

/// `DescribeDBClusterAutomatedBackups` narrowed to one source cluster's resource id, as the HTTP
/// status and the body.
async fn read_backup(
    router: &MultiServiceRouter,
    region: &str,
    resource_id: &str,
) -> (u16, String) {
    call_in(
        router,
        region,
        "DescribeDBClusterAutomatedBackups",
        &[("DbClusterResourceId", resource_id)],
    )
    .await
}

/// Create the row's cluster, answering the `DbClusterResourceId` the create published.
async fn create_cluster(router: &MultiServiceRouter, row: &Row) -> String {
    let created = expect_ok(
        row.case,
        call_in(
            router,
            row.region,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", row.cluster),
                ("Engine", row.engine),
                ("MasterUsername", MASTER_USER),
                ("MasterUserPassword", MASTER_PASSWORD),
                ("BackupRetentionPeriod", "1"),
            ],
        )
        .await,
    );
    text(&created, "DbClusterResourceId")
}

/// The resource-id segment of `arn`: what the ARN carries behind [`BACKUP_ARN_SEGMENT`].
fn arn_resource_id(case: &str, arn: &str) -> String {
    arn.rsplit_once(BACKUP_ARN_SEGMENT)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an ARN carrying {BACKUP_ARN_SEGMENT}, got {arn:?}")
        })
        .1
        .to_string()
}

/// Assert that the resource-id segment of the `cluster-auto-backup` ARN `arn` is NOT an id of
/// the minted resource-id family this suite pins: it is the AUTOMATED BACKUP's own id, whose
/// form `crate::cluster_automated_backup_arn_resource_id` asserts, written in another alphabet
/// and behind another prefix.
fn assert_not_a_minted_resource_id(case: &str, which: &str, arn: &str) {
    let segment = arn_resource_id(case, arn);
    assert!(
        !segment.starts_with(CLUSTER_RESOURCE_ID_PREFIX)
            || segment.strip_prefix(CLUSTER_RESOURCE_ID_PREFIX).is_some_and(|token| {
                token.len() != RESOURCE_ID_TOKEN_LEN
                    || token.chars().any(|character| !BASE32_ALPHABET.contains(character))
            }),
        "case {case:?}: expected {which} to be the backup's own id rather than a minted \
         resource id, got {segment:?}"
    );
}

#[tokio::test]
async fn every_published_resource_id_is_written_in_the_base32_alphabet() {
    let router = emulator();
    // Every token this suite reads: a resource id is "unique to an Amazon Web Services Region",
    // and the mint is partition-unique, so no two of them agree.
    let mut minted: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        // A DB cluster's own id, as the create published it and as a read reports it.
        let cluster_id = create_cluster(&router, row).await;
        minted.insert(assert_minted_resource_id(
            row.case,
            "a DbClusterResourceId",
            CLUSTER_RESOURCE_ID_PREFIX,
            &cluster_id,
        ));
        let reported = expect_ok(row.case, read_cluster(&router, row.region, row.cluster).await);
        assert_eq!(
            text(&reported, "DbClusterResourceId"),
            cluster_id,
            "case {:?}: the id a create published is the id every read reports",
            row.case
        );

        // A DB instance's own id, minted by the same rule for a resource of another kind.
        let instance = expect_ok(
            row.case,
            call_in(
                &router,
                row.region,
                "CreateDBInstance",
                &[
                    ("DBInstanceIdentifier", row.instance),
                    ("DBClusterIdentifier", row.cluster),
                    ("Engine", row.engine),
                    ("DBInstanceClass", row.instance_class),
                ],
            )
            .await,
        );
        minted.insert(assert_minted_resource_id(
            row.case,
            "a DbiResourceId",
            INSTANCE_RESOURCE_ID_PREFIX,
            &text(&instance, "DbiResourceId"),
        ));

        // A custom endpoint's own id — "a unique system-generated identifier for an endpoint".
        let endpoint = expect_ok(
            row.case,
            call_in(
                &router,
                row.region,
                "CreateDBClusterEndpoint",
                &[
                    ("DBClusterEndpointIdentifier", row.endpoint),
                    ("DBClusterIdentifier", row.cluster),
                    ("EndpointType", "READER"),
                ],
            )
            .await,
        );
        minted.insert(assert_minted_resource_id(
            row.case,
            "a DBClusterEndpointResourceIdentifier",
            ENDPOINT_RESOURCE_ID_PREFIX,
            &text(&endpoint, "DBClusterEndpointResourceIdentifier"),
        ));
    }

    assert_eq!(
        minted.len(),
        ROWS.len() * 3,
        "every resource is minted an id of its own, got {minted:?}"
    );
}

#[tokio::test]
async fn a_cluster_automated_backups_arn_carries_the_backups_own_id_on_both_envelopes() {
    let router = emulator();

    for row in ROWS {
        let cluster_id = create_cluster(&router, row).await;

        // The automated backup of a cluster that is still here is named by the same ARN the
        // retained one is, so the report is read on both sides of the delete.
        let live = expect_ok(row.case, read_backup(&router, row.region, &cluster_id).await);
        let live_arn = assert_arn_form(row.case, "the active backup", row.region, &live);
        assert_not_a_minted_resource_id(
            row.case,
            "the id a cluster-auto-backup ARN carries",
            &live_arn,
        );

        expect_ok(
            row.case,
            call_in(
                &router,
                row.region,
                "DeleteDBCluster",
                &[
                    ("DBClusterIdentifier", row.cluster),
                    ("SkipFinalSnapshot", "true"),
                    ("DeleteAutomatedBackups", "false"),
                ],
            )
            .await,
        );
        // The retained backup is what the accepted delete leaves behind: waited for by polling a
        // report, never by sleeping.
        let (retained_body, _polls) = poll_until(
            row.case,
            &format!("the retained backup of {}", row.cluster),
            || read_backup(&router, row.region, &cluster_id),
            |status, body| {
                status == 200 && optional_text(body, "Status").as_deref() == Some("retained")
            },
        )
        .await;
        let retained = subtrees(&retained_body, "DBClusterAutomatedBackup");
        assert_eq!(
            retained.len(),
            1,
            "case {:?}: one source cluster has one automated backup, got {retained_body}",
            row.case
        );

        // Envelope 1: the report's. The ARN's resource-id segment is the BACKUP's own id — not
        // a resource id of the minted form at all, and not the one the same envelope reports.
        let retained_arn =
            assert_arn_form(row.case, "the retained backup", row.region, &retained[0]);
        assert_not_a_minted_resource_id(
            row.case,
            "the id a reported cluster-auto-backup ARN carries",
            &retained_arn,
        );
        assert_ne!(
            arn_resource_id(row.case, &retained_arn),
            text(&retained[0], "DbClusterResourceId"),
            "case {:?}: the ARN names the backup rather than the source cluster, got \
             {retained_arn:?}",
            row.case
        );
        assert_eq!(
            retained_arn, live_arn,
            "case {:?}: the ARN read before the delete still names the backup after it",
            row.case
        );

        // Envelope 2: the delete's, which answers the backup it removed.
        let removed = expect_ok(
            row.case,
            call_in(
                &router,
                row.region,
                "DeleteDBClusterAutomatedBackup",
                &[("DbClusterResourceId", cluster_id.as_str())],
            )
            .await,
        );
        let removed_arn = assert_arn_form(row.case, "the delete envelope", row.region, &removed);
        assert_not_a_minted_resource_id(
            row.case,
            "the id the delete's cluster-auto-backup ARN carries",
            &removed_arn,
        );
        assert_eq!(
            text(&removed, "DbClusterResourceId"),
            cluster_id,
            "case {:?}: the delete answers the source cluster's resource id, got {removed}",
            row.case
        );
        assert_eq!(
            removed_arn, retained_arn,
            "case {:?}: the delete answers the ARN the report named the backup by",
            row.case
        );
    }
}
