// SPDX-License-Identifier: CC0-1.0

//! The IDENTIFIERS a tenant database publishes: `TenantDatabaseResourceId` and the
//! `TenantDatabaseARN` built over it.
//!
//! The RULE under test: **a tenant database is identified by one immutable, server-minted
//! resource id — `tdb-` plus the fixed-width token of the upper-case base32 alphabet every
//! server-assigned resource id of this service is written in — which `TenantDatabaseResourceId`
//! reports as minted and which `TenantDatabaseARN` names the resource by, written in the
//! LOWER-CASE spelling Amazon RDS gives that ARN's resource-id segment. Both are minted once,
//! when the tenant database is created, so every envelope that carries the shape reports the
//! same pair, a rename of the tenant database changes neither, and the ARN the service hands
//! out is the ARN it resolves a request addressed by it.**
//!
//! Case-folding names no other resource: the segment is the very id reported beside it, so a
//! client that reads an id out of the ARN recovers that member, and the tag operations — which
//! address their resource by `ResourceName`, "an Amazon Resource Name (ARN)" — accept the
//! published value back and reach the tenant database's own stored tag list.
//!
//! The rows span what the rule generalises over: the INITIAL tenant database a multi-tenant DB
//! instance is provisioned with and one a `CreateTenantDatabase` adds (two separate mintings),
//! every envelope the plane answers with a `TenantDatabase` (create, describe, modify, delete),
//! a tenant database before and after a rename, and the ARN taken back through a tag
//! round-trip.
//!
//! Every call goes over the wire as an awsQuery form POST through `db_instances::emulator`, so
//! a handler that computed nothing could not pass these assertions.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, subtrees, text, texts, REGION};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the ARNs below are read against.
const ACCOUNT: &str = "000000000000";

/// The ARN resource type Amazon RDS publishes for a tenant database under "Constructing an
/// ARN for Amazon RDS", written out here rather than read from the implementation.
const ARN_RESOURCE_TYPE: &str = "tenant-database";

/// The prefix a tenant database's resource id carries.
const RESOURCE_ID_PREFIX: &str = "tdb-";

/// How many characters that id carries behind its prefix: the width every server-assigned
/// resource id of this service is minted in.
const RESOURCE_ID_TOKEN_LEN: usize = 26;

/// The instance class the DB instance below runs on, which no identifier is read from.
const INSTANCE_CLASS: &str = "db.m5.large";

/// The master user of the DB instance and of the tenant databases created in it.
const MASTER_USERNAME: &str = "oracleadmin";

/// A master password the Oracle engine's own rule accepts; it is never reported back.
const MASTER_PASSWORD: &str = "a-strong-password";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// Whether `token` is written in the alphabet a server-assigned resource id of this service is
/// minted in: RFC 4648 base32's UPPERCASE alphabet, `A`-`Z` and the digits `2`-`7`.
fn is_a_minted_resource_id_token(token: &str) -> bool {
    token.len() == RESOURCE_ID_TOKEN_LEN
        && token
            .chars()
            .all(|character| character.is_ascii_uppercase() || ('2'..='7').contains(&character))
}

/// The identifiers one `<TenantDatabase>` envelope publishes.
fn identifiers(case: &str, envelope: &str) -> (String, String) {
    (
        text(envelope, "TenantDatabaseResourceId"),
        {
            let arn = text(envelope, "TenantDatabaseARN");
            assert!(
                !arn.is_empty(),
                "case {case:?}: every tenant database envelope carries its ARN, got {envelope}"
            );
            arn
        },
    )
}

/// Assert RULE: the pair `envelope` publishes is the minted id and the ARN built over its
/// lower-case spelling, and it is the pair `expected` (the one minted for this tenant
/// database) wherever one is already known.
fn assert_published_identifiers(
    case: &str,
    envelope: &str,
    expected: Option<&(String, String)>,
) -> (String, String) {
    let (resource_id, arn) = identifiers(case, envelope);
    let token = resource_id
        .strip_prefix(RESOURCE_ID_PREFIX)
        .unwrap_or_default();
    assert!(
        is_a_minted_resource_id_token(token),
        "case {case:?}: expected a minted `{RESOURCE_ID_PREFIX}` resource id of \
         {RESOURCE_ID_TOKEN_LEN} upper-case base32 characters, got {resource_id:?}"
    );
    let expected_arn = format!(
        "arn:aws:rds:{REGION}:{ACCOUNT}:{ARN_RESOURCE_TYPE}:{}",
        resource_id.to_ascii_lowercase()
    );
    assert_eq!(
        arn, expected_arn,
        "case {case:?}: expected the ARN {expected_arn:?} over the reported resource id \
         {resource_id:?}, got {arn:?}"
    );
    if let Some(expected) = expected {
        assert_eq!(
            (resource_id.as_str(), arn.as_str()),
            (expected.0.as_str(), expected.1.as_str()),
            "case {case:?}: a tenant database's identifiers are minted once and never change, \
             got {resource_id:?} / {arn:?}"
        );
    }
    (resource_id, arn)
}

/// `DescribeDBInstances` narrowed to one DB instance.
async fn read_instance(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBInstances",
        &params!["DBInstanceIdentifier" => identifier],
    )
    .await
}

/// The one `<TenantDatabase>` subtree a body carries for `tenant_db_name`.
fn the_tenant(case: &str, body: &str, tenant_db_name: &str) -> String {
    let found: Vec<String> = subtrees(body, "TenantDatabase")
        .into_iter()
        .filter(|subtree| text(subtree, "TenantDBName") == tenant_db_name)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one reported {tenant_db_name}, got {} in {body}",
        found.len()
    );
    found.into_iter().next().expect("checked just above")
}

/// RULE: see the module docs — every envelope of the tenant-database plane publishes the one
/// minted resource id and the ARN built over its lower-case spelling, for the tenant database
/// an instance was provisioned with and for one a create added, across a rename and back
/// through the tag operations that address a resource by that ARN.
#[tokio::test]
async fn every_tenant_database_envelope_publishes_the_minted_id_and_the_arn_over_it() {
    let router = emulator();
    let instance = "emu-tdbid-cdb";
    let case = "an Oracle container-database instance and its tenant databases";
    expect_ok(
        case,
        call(
            &router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => instance,
                "Engine" => "oracle-ee-cdb",
                "DBInstanceClass" => INSTANCE_CLASS,
                "AllocatedStorage" => 100,
                "DBName" => "ORCL",
                "MasterUsername" => MASTER_USERNAME,
                "MasterUserPassword" => MASTER_PASSWORD,
            ],
        )
        .await,
    );
    // The initial tenant database is provisioned WITH the instance, so the read waits for the
    // instance to be up rather than for a span to pass.
    let _ = poll_until(
        case,
        "the DB instance reaching available",
        || read_instance(&router, instance),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;

    // The INITIAL tenant database, as the describe reports it: the first of the two mintings.
    let described = expect_ok(
        case,
        call(
            &router,
            "DescribeTenantDatabases",
            &params!["DBInstanceIdentifier" => instance],
        )
        .await,
    );
    let initial = assert_published_identifiers(
        "the initial tenant database, described",
        &the_tenant(case, &described, "ORCL"),
        None,
    );

    // The tenant database a CREATE adds: a second, independent minting, first published by
    // the create's own answer.
    let created = expect_ok(
        case,
        call(
            &router,
            "CreateTenantDatabase",
            &params![
                "DBInstanceIdentifier" => instance,
                "TenantDBName" => "tenant1",
                "MasterUsername" => "tenantadmin",
                "MasterUserPassword" => MASTER_PASSWORD,
            ],
        )
        .await,
    );
    let added = assert_published_identifiers("the created tenant database", &created, None);
    assert_ne!(
        added.0, initial.0,
        "case {case:?}: two tenant databases are never minted the same resource id, got \
         {:?} twice",
        added.0
    );

    // Both of them, read back through the report that lists an instance's tenant databases.
    let both = expect_ok(
        case,
        call(
            &router,
            "DescribeTenantDatabases",
            &params!["DBInstanceIdentifier" => instance],
        )
        .await,
    );
    assert_published_identifiers(
        "the initial tenant database, re-read",
        &the_tenant(case, &both, "ORCL"),
        Some(&initial),
    );
    assert_published_identifiers(
        "the created tenant database, re-read",
        &the_tenant(case, &both, "tenant1"),
        Some(&added),
    );

    // The tag operations address a resource by the ARN this plane published for it, so the
    // published value resolves to that tenant database's own stored tag list.
    expect_ok(
        case,
        call(
            &router,
            "AddTagsToResource",
            &params![
                "ResourceName" => added.1,
                "Tags.Tag.1.Key" => "owner",
                "Tags.Tag.1.Value" => "emu",
            ],
        )
        .await,
    );
    let listed = expect_ok(
        case,
        call(
            &router,
            "ListTagsForResource",
            &params!["ResourceName" => added.1],
        )
        .await,
    );
    assert_eq!(
        (texts(&listed, "Key"), texts(&listed, "Value")),
        (vec!["owner".to_string()], vec!["emu".to_string()]),
        "case {case:?}: the published ARN addresses the tenant database it names, got {listed}"
    );

    // A RENAME changes the tenant database's name and neither of its identifiers: the ARN is
    // built over the id, which is why the id and not the name is what it carries.
    let renamed = expect_ok(
        case,
        call(
            &router,
            "ModifyTenantDatabase",
            &params![
                "DBInstanceIdentifier" => instance,
                "TenantDBName" => "tenant1",
                "NewTenantDBName" => "tenant2",
            ],
        )
        .await,
    );
    assert_published_identifiers("the renamed tenant database", &renamed, Some(&added));
    let after_rename = expect_ok(
        case,
        call(
            &router,
            "DescribeTenantDatabases",
            &params!["DBInstanceIdentifier" => instance],
        )
        .await,
    );
    assert_published_identifiers(
        "the renamed tenant database, re-read",
        &the_tenant(case, &after_rename, "tenant2"),
        Some(&added),
    );

    // And the DELETE's own envelope, the last view of the resource, reports the same pair.
    let deleted = expect_ok(
        case,
        call(
            &router,
            "DeleteTenantDatabase",
            &params![
                "DBInstanceIdentifier" => instance,
                "TenantDBName" => "tenant2",
                // The delete of a tenant database takes a final snapshot unless the request
                // skips it, exactly as a DB instance's does.
                "SkipFinalSnapshot" => true,
            ],
        )
        .await,
    );
    assert_published_identifiers("the deleted tenant database", &deleted, Some(&added));
}
