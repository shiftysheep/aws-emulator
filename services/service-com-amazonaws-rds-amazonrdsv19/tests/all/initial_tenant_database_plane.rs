// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the tenant-database plane of a MULTI-TENANT DB instance: the
//! INITIAL tenant database such an instance is provisioned with, the character sets every
//! tenant database runs, the `PendingModifiedValues` every tenant-database envelope carries,
//! the `MultiTenant` configuration a DB instance reports, and the refusal of the delete of
//! the last tenant database an instance holds.
//!
//! Every call goes over the wire as a real awsQuery form POST carrying the SigV4 credential
//! scope the router keys on, and the assertions read the XML the emulator answered with, so
//! a handler that computed nothing could not pass them.
//!
//! The RULES under test:
//!
//! * a DB instance in the multi-tenant configuration keeps its databases IN tenant
//!   databases, so the database its create named (`DBName`) exists as a tenant database of
//!   that instance from the moment the instance does — with the instance's own
//!   `DbiResourceId`, its master user and its deletion protection, reaching `available` when
//!   the instance does;
//! * a tenant database RUNS a character set and an `NCHAR` character set: the ones the
//!   request named, else the ones its member — or the engine behind it — publishes
//!   (`CreateTenantDatabase$CharacterSetName` "defaults to AL32UTF8"), so every surface that
//!   reports a tenant database reports them;
//! * `TenantDatabasePendingModifiedValues` is reported on EVERY tenant-database envelope —
//!   "specific changes are identified by subelements", so an element with no subelement
//!   identifies no change — carrying the master credential the create supplied while the
//!   tenant database is still coming up, masked;
//! * `DBInstance$MultiTenant` reports "whether the DB instance is in the multi-tenant
//!   configuration (TRUE) or the single-tenant configuration (FALSE)", which the engine
//!   decides;
//! * the LAST tenant database on a DB instance can't be deleted.
//!
//! The tables span what the rules generalise over: both container-database engines and a
//! single-tenant one, database names of different shapes, a create that names both character
//! sets, one that names one of them, one that names neither and one that names a non-default
//! set, and a tenant database that is the last one its instance holds beside one that is not.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, element_is_empty, emulator, expect_error, expect_ok, optional_text, subtrees, text,
    texts, REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// The instance class every DB instance below is created with; which class an instance runs
/// on is nothing the tenant-database plane reads.
const INSTANCE_CLASS: &str = "db.m5.large";

/// The master user every DB instance below is created with, which is the master user of the
/// initial tenant database it is provisioned with.
const INSTANCE_MASTER_USERNAME: &str = "oracleadmin";

/// A password the Oracle engine's own `MasterUserPassword` rule accepts.
const SUPPLIED_PASSWORD: &str = "a-strong-password";

/// What a pending master credential is reported as: the member is `@sensitive`, so the
/// masked form is reported and never the value.
const MASKED_PASSWORD: &str = "****";

/// The character set a tenant database runs when the request named none, as
/// `CreateTenantDatabase$CharacterSetName` publishes it ("If you don't specify a value, the
/// character set name defaults to AL32UTF8") — written out here rather than read from the
/// implementation, because the value is part of what this suite pins.
const DEFAULT_CHARACTER_SET: &str = "AL32UTF8";

/// The `NCHAR` character set a tenant database runs when the request named none: the default
/// national character set of an Oracle database whose own character set is a Unicode one.
const DEFAULT_NCHAR_CHARACTER_SET: &str = "AL16UTF16";

/// The System ID an Oracle DB instance created with no `DBName` takes, as
/// `CreateDBInstance$DBName` publishes it for the RDS for Oracle line ("The Oracle System ID
/// (SID) of the created DB instance. If you don't specify a value, the default value is
/// ORCL") — which is the name of the initial tenant database such an instance holds.
const DEFAULT_ORACLE_SYSTEM_ID: &str = "ORCL";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The query parameters of one call, OWNED, so a row can hold them and a caller can add to
/// them.
macro_rules! owned_params {
    ($($name:expr => $value:expr),* $(,)?) => {
        params![$($name => $value),*].to_vec()
    };
}

/// One row of the initial-tenant table: the instance a row creates, the engine it runs, the
/// database its create names and the character sets that create asks for.
struct InitialTenantCase {
    case: &'static str,
    instance: &'static str,
    engine: &'static str,
    /// `DBName`, absent for a create that names no database.
    db_name: Option<&'static str>,
    /// `CharacterSetName`, absent for a create that names none.
    character_set: Option<&'static str>,
    /// `NcharCharacterSetName`, absent for the same reason.
    nchar_character_set: Option<&'static str>,
}

impl InitialTenantCase {
    /// The tenant database this row's instance must hold once it is up: its name and the two
    /// character sets it runs, or none at all for an instance that holds none.
    fn expected_initial_tenant(&self) -> Option<(&'static str, &'static str, &'static str)> {
        if !self.engine.ends_with("-cdb") {
            return None;
        }
        Some((
            // The database the create named, else the System ID its engine's own line
            // publishes as the default.
            self.db_name.unwrap_or(DEFAULT_ORACLE_SYSTEM_ID),
            self.character_set.unwrap_or(DEFAULT_CHARACTER_SET),
            self.nchar_character_set
                .unwrap_or(DEFAULT_NCHAR_CHARACTER_SET),
        ))
    }
}

/// `CreateDBInstance` with the members a row names, answering the response body.
async fn create_instance(router: &MultiServiceRouter, row: &InitialTenantCase) -> String {
    let mut parameters = owned_params![
        "DBInstanceIdentifier" => row.instance,
        "Engine" => row.engine,
        "DBInstanceClass" => INSTANCE_CLASS,
        "MasterUsername" => INSTANCE_MASTER_USERNAME,
        "MasterUserPassword" => SUPPLIED_PASSWORD,
    ];
    if let Some(db_name) = row.db_name {
        parameters.push(("DBName", db_name.to_string()));
    }
    if let Some(character_set) = row.character_set {
        parameters.push(("CharacterSetName", character_set.to_string()));
    }
    if let Some(nchar) = row.nchar_character_set {
        parameters.push(("NcharCharacterSetName", nchar.to_string()));
    }
    expect_ok(row.case, call(router, "CreateDBInstance", &parameters).await)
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

/// Poll `DescribeDBInstances` until the instance reports `available`, answering the body.
async fn available_instance(router: &MultiServiceRouter, case: &str, identifier: &str) -> String {
    poll_until(
        case,
        "the DB instance reaching available",
        || read_instance(router, identifier),
        |status, body| {
            status == 200 && optional_text(body, "DBInstanceStatus").as_deref() == Some("available")
        },
    )
    .await
    .0
}

/// `DescribeTenantDatabases` narrowed to one DB instance.
async fn read_tenants(router: &MultiServiceRouter, instance: &str) -> (u16, String) {
    call(
        router,
        "DescribeTenantDatabases",
        &params!["DBInstanceIdentifier" => instance],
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

/// The `PendingModifiedValues` a tenant-database envelope carries, as
/// `(the element is present, TenantDBName, MasterUserPassword)`.
fn pending_values(case: &str, envelope: &str) -> (bool, Option<String>, Option<String>) {
    let found = subtrees(envelope, "PendingModifiedValues");
    assert!(
        found.len() <= 1,
        "case {case:?}: expected at most one PendingModifiedValues, got {} in {envelope}",
        found.len()
    );
    match found.into_iter().next() {
        Some(subtree) => (
            true,
            optional_text(&subtree, "TenantDBName"),
            optional_text(&subtree, "MasterUserPassword"),
        ),
        None => (false, None, None),
    }
}

/// `CreateTenantDatabase` for one tenant database of `instance`, with `extra` on top of the
/// required members.
async fn create_tenant(
    router: &MultiServiceRouter,
    case: &str,
    instance: &str,
    tenant_db_name: &str,
    extra: &[(&'static str, String)],
) -> String {
    let mut parameters = owned_params![
        "DBInstanceIdentifier" => instance,
        "TenantDBName" => tenant_db_name,
        "MasterUsername" => "tenantadmin",
        "MasterUserPassword" => SUPPLIED_PASSWORD,
    ];
    parameters.extend(extra.iter().cloned());
    expect_ok(
        &format!("{case}: create tenant database {tenant_db_name}"),
        call(router, "CreateTenantDatabase", &parameters).await,
    )
}

#[tokio::test]
async fn a_multi_tenant_instance_reports_the_initial_tenant_database_it_was_created_with() {
    // The rows differ along what the rule generalises over: both container-database engines
    // (`CreateDBInstance$MultiTenant` "only applies to RDS for Oracle container database
    // (CDB) engines", whose engine names end in `-cdb`) and a single-tenant one, a create
    // that names both character sets, one that names only the NCHAR set, one that names
    // neither, and a create that names no database at all.
    let table: &[InitialTenantCase] = &[
        InitialTenantCase {
            case: "an Oracle Enterprise Edition CDB instance with both character sets named",
            instance: "emu-init-ee",
            engine: "oracle-ee-cdb",
            db_name: Some("ORCL"),
            character_set: Some("AL32UTF8"),
            nchar_character_set: Some("AL16UTF16"),
        },
        InitialTenantCase {
            case: "an Oracle Standard Edition 2 CDB instance with only the NCHAR set named",
            instance: "emu-init-se2",
            engine: "oracle-se2-cdb",
            db_name: Some("tenant1"),
            character_set: None,
            nchar_character_set: Some("UTF8"),
        },
        InitialTenantCase {
            case: "a CDB instance with a non-default character set and no NCHAR set",
            instance: "emu-init-ws",
            engine: "oracle-ee-cdb",
            db_name: Some("WE8DB"),
            character_set: Some("WE8ISO8859P15"),
            nchar_character_set: None,
        },
        InitialTenantCase {
            case: "a CDB instance created with no database name, which holds the database its \
                   engine's own line defaults to",
            instance: "emu-init-none",
            engine: "oracle-se2-cdb",
            db_name: None,
            character_set: None,
            nchar_character_set: None,
        },
        InitialTenantCase {
            case: "a single-tenant engine, which has no tenant databases at all",
            instance: "emu-init-pg",
            engine: "postgres",
            db_name: Some("appdb"),
            character_set: None,
            nchar_character_set: None,
        },
    ];

    let router = emulator();
    for row in table {
        let case = row.case;
        let created = create_instance(&router, row).await;
        let dbi_resource_id = text(&created, "DbiResourceId");

        // `MultiTenant` is reported on every DB instance envelope, as the configuration its
        // engine puts it in.
        let multi_tenant = row.engine.ends_with("-cdb").to_string();
        assert_eq!(
            text(&created, "MultiTenant"),
            multi_tenant,
            "case {case:?}: the create must report the instance's configuration: {created}"
        );

        let Some((tenant_db_name, character_set, nchar_character_set)) =
            row.expected_initial_tenant()
        else {
            // Nothing to hold: an instance that is not in the multi-tenant configuration at
            // all has no tenant databases.
            let (status, body) = read_tenants(&router, row.instance).await;
            assert_eq!(
                (status, subtrees(&body, "TenantDatabase").len()),
                (200, 0),
                "case {case:?}: expected no tenant database at all, got {body}"
            );
            continue;
        };

        // While the instance is still coming up, so is the tenant database it is being
        // provisioned with: the create supplied the master credential, so the tenant
        // database reports it as pending, masked.
        let coming_up = expect_ok(case, read_tenants(&router, row.instance).await);
        let reported = the_tenant(case, &coming_up, tenant_db_name);
        if text(&reported, "Status") == "creating" {
            assert_eq!(
                pending_values(case, &reported),
                (true, None, Some(MASKED_PASSWORD.to_string())),
                "case {case:?}: a credential the create is still applying must be reported as \
                 pending: {reported}"
            );
        }

        // The tenant database reaches available with the instance that holds it.
        let settled = available_instance(&router, case, row.instance).await;
        assert_eq!(
            text(&settled, "DBInstanceStatus"),
            "available",
            "case {case:?}: the instance must reach available: {settled}"
        );
        let (body, _polls) = poll_until(
            case,
            "the initial tenant database reaching available",
            || read_tenants(&router, row.instance),
            |status, body| {
                status == 200 && optional_text(body, "Status").as_deref() == Some("available")
            },
        )
        .await;
        assert_eq!(
            texts(&body, "TenantDBName"),
            vec![tenant_db_name.to_string()],
            "case {case:?}: the instance must hold the database its create named: {body}"
        );
        let tenant = the_tenant(case, &body, tenant_db_name);
        for (member, expected) in [
            ("DBInstanceIdentifier", row.instance.to_string()),
            // The id of the DB instance the tenant database lives in, which is what joins
            // the two: "the Region-unique, immutable identifier for the DB instance".
            ("DbiResourceId", dbi_resource_id.clone()),
            // The initial tenant database's master user is the instance's own.
            ("MasterUsername", INSTANCE_MASTER_USERNAME.to_string()),
            ("CharacterSetName", character_set.to_string()),
            ("NcharCharacterSetName", nchar_character_set.to_string()),
            // "Specifies whether deletion protection is enabled for the DB INSTANCE", which
            // none of these creates asked for.
            ("DeletionProtection", "false".to_string()),
        ] {
            let actual = text(&tenant, member);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {member} {expected:?}, got {actual:?} in {tenant}"
            );
        }
        let resource_id = text(&tenant, "TenantDatabaseResourceId");
        assert!(
            resource_id.starts_with("tdb-"),
            "case {case:?}: expected a minted tenant database resource id, got \
             {resource_id:?} in {tenant}"
        );
        assert_eq!(
            text(&tenant, "TenantDatabaseARN"),
            format!(
                "arn:aws:rds:{REGION}:000000000000:tenant-database:{}",
                resource_id.to_ascii_lowercase()
            ),
            "case {case:?}: the ARN names the tenant database by its own resource id, \
             case-folded as Amazon RDS writes the segment: {tenant}"
        );
        assert!(
            optional_text(&tenant, "TenantDatabaseCreateTime").is_some(),
            "case {case:?}: the tenant database reports when it was created: {tenant}"
        );
        // Everything the create asked for has been applied by now, so the element that
        // identifies pending changes is reported and carries no subelement.
        let (present, name, password) = pending_values(case, &tenant);
        assert!(
            present && name.is_none() && password.is_none(),
            "case {case:?}: an initial tenant database that is up reports an empty \
             PendingModifiedValues, got {tenant}"
        );

        // And the DB instance reports the same resource id the tenant database joins to, so
        // the two reports agree.
        assert_eq!(
            text(&settled, "DbiResourceId"),
            dbi_resource_id,
            "case {case:?}: the instance's own resource id must not move: {settled}"
        );
    }
}

/// One row of the character-set table: what a `CreateTenantDatabase` names, and what the
/// tenant database then runs.
struct CharacterSetCase {
    case: &'static str,
    tenant: &'static str,
    requested: Option<&'static str>,
    requested_nchar: Option<&'static str>,
    expected: &'static str,
    expected_nchar: &'static str,
}

#[tokio::test]
async fn every_tenant_database_runs_the_character_sets_its_create_resolved() {
    // The rows differ along what the rule generalises over: both members named, each one
    // named alone, neither named, and a character set outside the default.
    let table: &[CharacterSetCase] = &[
        CharacterSetCase {
            case: "both named",
            tenant: "tboth",
            requested: Some("WE8ISO8859P15"),
            requested_nchar: Some("UTF8"),
            expected: "WE8ISO8859P15",
            expected_nchar: "UTF8",
        },
        CharacterSetCase {
            case: "only the character set named",
            tenant: "tchar",
            requested: Some("JA16SJIS"),
            requested_nchar: None,
            expected: "JA16SJIS",
            expected_nchar: DEFAULT_NCHAR_CHARACTER_SET,
        },
        CharacterSetCase {
            case: "only the NCHAR set named",
            tenant: "tnchar",
            requested: None,
            requested_nchar: Some("UTF8"),
            expected: DEFAULT_CHARACTER_SET,
            expected_nchar: "UTF8",
        },
        CharacterSetCase {
            case: "neither named, so both default",
            tenant: "tnone",
            requested: None,
            requested_nchar: None,
            expected: DEFAULT_CHARACTER_SET,
            expected_nchar: DEFAULT_NCHAR_CHARACTER_SET,
        },
    ];

    let router = emulator();
    let instance = "emu-charset-cdb";
    create_instance(
        &router,
        &InitialTenantCase {
            case: "the container DB instance the rows create their tenants in",
            instance,
            engine: "oracle-ee-cdb",
            db_name: Some("ORCL"),
            character_set: None,
            nchar_character_set: None,
        },
    )
    .await;
    available_instance(&router, "the container DB instance", instance).await;

    for row in table {
        let case = row.case;
        let mut extra: Vec<(&'static str, String)> = Vec::new();
        if let Some(requested) = row.requested {
            extra.push(("CharacterSetName", requested.to_string()));
        }
        if let Some(requested) = row.requested_nchar {
            extra.push(("NcharCharacterSetName", requested.to_string()));
        }
        let created = create_tenant(&router, case, instance, row.tenant, &extra).await;

        // Every surface that answers with the tenant database reports the same two values:
        // the create's own answer, the report, and the answer of the modification that
        // renames it.
        let renamed = format!("{}x", &row.tenant[1..]);
        let modified = expect_ok(
            case,
            call(
                &router,
                "ModifyTenantDatabase",
                &params![
                    "DBInstanceIdentifier" => instance,
                    "TenantDBName" => row.tenant,
                    "NewTenantDBName" => renamed.as_str(),
                ],
            )
            .await,
        );
        let reported = expect_ok(case, read_tenants(&router, instance).await);
        for (which, envelope) in [
            ("the create", the_tenant(case, &created, row.tenant)),
            ("the modification", the_tenant(case, &modified, row.tenant)),
            ("the report", the_tenant(case, &reported, &renamed)),
        ] {
            for (member, expected) in [
                ("CharacterSetName", row.expected),
                ("NcharCharacterSetName", row.expected_nchar),
            ] {
                let actual = text(&envelope, member);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: {which} must report {member} {expected:?}, got {actual:?} \
                     in {envelope}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_last_tenant_database_on_an_instance_cannot_be_deleted() {
    let router = emulator();
    let case = "an instance whose initial tenant database is the last one it holds";
    let instance = "emu-last-tenant";
    create_instance(
        &router,
        &InitialTenantCase {
            case,
            instance,
            engine: "oracle-ee-cdb",
            db_name: Some("ORCL"),
            character_set: None,
            nchar_character_set: None,
        },
    )
    .await;
    available_instance(&router, case, instance).await;

    // A second tenant database beside the initial one: deleting it leaves the instance with
    // a tenant database, so it is deleted.
    create_tenant(&router, case, instance, "extra", &[]).await;
    let read_extra = params![
        "DBInstanceIdentifier" => instance,
        "TenantDBName" => "extra",
    ];
    poll_until(
        case,
        "the added tenant database reaching available",
        || call(&router, "DescribeTenantDatabases", &read_extra),
        |status, body| status == 200 && optional_text(body, "Status").as_deref() == Some("available"),
    )
    .await;
    let deleted = expect_ok(
        case,
        call(
            &router,
            "DeleteTenantDatabase",
            &params![
                "DBInstanceIdentifier" => instance,
                "TenantDBName" => "extra",
                "SkipFinalSnapshot" => "true",
            ],
        )
        .await,
    );
    assert_eq!(
        text(&the_tenant(case, &deleted, "extra"), "Status"),
        "deleting",
        "case {case:?}: the accepted delete reports the tenant database deleting: {deleted}"
    );
    // The final view of the deleted tenant database is the whole structure, character sets
    // and pending values included.
    let final_view = the_tenant(case, &deleted, "extra");
    assert_eq!(
        (
            text(&final_view, "CharacterSetName"),
            text(&final_view, "NcharCharacterSetName"),
            element_is_empty(
                &subtrees(&final_view, "PendingModifiedValues")
                    .into_iter()
                    .next()
                    .unwrap_or_default(),
                "PendingModifiedValues"
            )
        ),
        (
            DEFAULT_CHARACTER_SET.to_string(),
            DEFAULT_NCHAR_CHARACTER_SET.to_string(),
            true
        ),
        "case {case:?}: the delete answers the whole tenant database: {final_view}"
    );
    // A tenant database whose delete has been ACCEPTED is no longer one the instance has:
    // while `extra` is still reporting `deleting`, the initial tenant database is already
    // the last one the instance holds, so deleting it is refused straight away rather than
    // leaving the instance with none.
    let refused_at_once = expect_error(
        &format!("{case}: while the other tenant database is still deleting"),
        call(
            &router,
            "DeleteTenantDatabase",
            &params![
                "DBInstanceIdentifier" => instance,
                "TenantDBName" => "ORCL",
                "SkipFinalSnapshot" => "true",
            ],
        )
        .await,
        400,
        "InvalidParameterCombination",
    );
    assert_eq!(
        text(&refused_at_once, "Message"),
        "The last tenant database on a DB instance can't be deleted.",
        "case {case:?}: expected the fixed last-tenant sentence, got {refused_at_once}"
    );
    let (left, _polls) = poll_until(
        case,
        "the deleted tenant database leaving the instance",
        || read_tenants(&router, instance),
        |status, body| status == 200 && subtrees(body, "TenantDatabase").len() == 1,
    )
    .await;
    assert_eq!(
        texts(&left, "TenantDBName"),
        vec!["ORCL".to_string()],
        "case {case:?}: only the initial tenant database is left: {left}"
    );

    // And THAT one cannot be deleted: it is the last tenant database the instance holds, so
    // the request is a combination the service cannot serve rather than anything missing —
    // with or without a final snapshot asked for, and whichever tenant database of that
    // instance the request names: the condition is about the instance, so a name it holds no
    // tenant database under is answered the same way.
    for (which, named, extra) in [
        (
            "skipping the final snapshot",
            "ORCL",
            vec![("SkipFinalSnapshot", "true".to_string())],
        ),
        (
            "taking a final snapshot",
            "ORCL",
            vec![(
                "FinalDBSnapshotIdentifier",
                "emu-last-tenant-final".to_string(),
            )],
        ),
        (
            "naming a tenant database the instance does not hold",
            "extra",
            vec![("SkipFinalSnapshot", "true".to_string())],
        ),
    ] {
        let mut parameters = owned_params![
            "DBInstanceIdentifier" => instance,
            "TenantDBName" => named,
        ];
        parameters.extend(extra);
        let refused = expect_error(
            &format!("{case}: {which}"),
            call(&router, "DeleteTenantDatabase", &parameters).await,
            400,
            "InvalidParameterCombination",
        );
        assert_eq!(
            text(&refused, "Message"),
            "The last tenant database on a DB instance can't be deleted.",
            "case {case:?}: {which}: expected the fixed last-tenant sentence, got {refused}"
        );
    }
    // The refusal left the tenant database where it was, and took no final snapshot.
    let kept = expect_ok(case, read_tenants(&router, instance).await);
    assert_eq!(
        (
            texts(&kept, "TenantDBName"),
            text(&the_tenant(case, &kept, "ORCL"), "Status")
        ),
        (vec!["ORCL".to_string()], "available".to_string()),
        "case {case:?}: a refused delete changes nothing: {kept}"
    );
    let (status, snapshots) = call(
        &router,
        "DescribeDBSnapshots",
        &params!["DBSnapshotIdentifier" => "emu-last-tenant-final"],
    )
    .await;
    assert_eq!(
        (status, text(&snapshots, "Code")),
        (404, "DBSnapshotNotFound".to_string()),
        "case {case:?}: a refused delete takes no final snapshot: {snapshots}"
    );
}
