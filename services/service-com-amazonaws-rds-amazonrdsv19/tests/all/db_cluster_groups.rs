// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for this service's DB CLUSTER GROUP slice: `CreateDBClusterGroup` and
//! the `DescribeDBClusterGroups` report that reads back what it persisted.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly
//! as the production router mounts it (through `db_instances::emulator`, the one mounting
//! helper this test target has), and each request is a real awsQuery form POST carrying the
//! SigV4 credential scope the router keys on. The assertions read the XML the emulator
//! answers with, so a handler that computed nothing could not pass them.
//!
//! The rule under test: a DB cluster group a create persisted is reported by every later read
//! of the Region it was created in, carrying the settings that create resolved — the ones the
//! request named and, for every member it left out, the default its own documentation states
//! — under an identifier folded to lower case; it is reported `creating` until the transition
//! this service owes it comes due and `available` after it; a second create under one
//! identifier is the modelled already-exists fault; and a lookup answers the modelled
//! not-found fault only for an identifier nothing created in that Region.
//!
//! The tables below span the classes that rule generalises over: each engine the model
//! publishes for the group, each published bound of `BackupRetentionPeriod` plus one value
//! past each, both settings of `CopyTagsToSnapshot` and `DeletionProtection` and their
//! defaults, a named and a defaulted backup and maintenance window, groups with no tags, one
//! tag and two, identifiers at one character and at the longest the model admits, an
//! identifier read back in another case, routing enabled and left off, the Region scope, a
//! page boundary with the marker that resumes it, and each refusal the create answers a
//! request its own parameters settle with.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    admin_user_pair_message, check_backup_retention_period, check_db_cluster_group_engine,
    routing_requires_message, too_few_routing_subnets_message,
    DB_CLUSTER_GROUP_ALREADY_EXISTS_MESSAGE, DB_CLUSTER_GROUP_BACKUP_RETENTION_RANGE,
    DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE, DB_CLUSTER_GROUP_RESOURCE_ID_TOKEN_LEN,
    DEFAULT_DB_CLUSTER_GROUP_BACKUP_RETENTION_PERIOD, DEFAULT_PREFERRED_BACKUP_WINDOW,
    MIN_ROUTING_ENDPOINT_SUBNETS, NETWORK_TYPE_IPV4,
};use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, call_in, emulator, expect_error, expect_ok, optional_text, subtrees, text, texts, REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// The canonical account id every generated emulator presents, which the ARNs below are read
/// against.
const ACCOUNT: &str = "000000000000";

/// A second Region, so the regional scope of a DB cluster group is observable.
const OTHER_REGION: &str = "eu-west-1";

/// The status a DB cluster group reports from an accepted create until the transition this
/// service owes it comes due: "`creating` - Amazon RDS is creating the DB cluster group".
const CREATING: &str = "creating";

/// The status it reports once that transition has settled: "`available` - The DB cluster
/// group is ready to use".
const AVAILABLE: &str = "available";

/// What a group created without a `PreferredMaintenanceWindow` reports: the window this service
/// picks for every resource of this front door, in the `Ddd` form the member publishes its valid
/// days in — which is how a DB cluster group reports every window it carries
/// (`published_maintenance_window`).
const DEFAULTED_MAINTENANCE_WINDOW: &str = "Mon:08:00-Mon:08:30";

/// The longest `DBClusterGroupIdentifier` the model admits: `@length(min: 1, max: 63)`.
const LONGEST_IDENTIFIER: &str = "emu-cluster-group-identifier-of-the-longest-length-admitted-abc";

/// The wire error `<Code>` of `DBClusterGroupAlreadyExistsFault`, as its `awsQueryError`
/// trait declares it.
const ALREADY_EXISTS: &str = "DBClusterGroupAlreadyExists";

/// The wire error `<Code>` of `DBClusterGroupNotFoundFault`, likewise.
const NOT_FOUND: &str = "DBClusterGroupNotFound";

/// The Query API common error a value outside its member's published set is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The Query API common error a request whose members cannot hold together is refused with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// One row of the create/describe round trip.
struct GroupCase {
    case: &'static str,
    /// The `DBClusterGroupIdentifier` the create names, in the case it names it.
    identifier: &'static str,
    engine: &'static str,
    /// The `BackupRetentionPeriod` the create names, if any.
    backup_retention_period: Option<i32>,
    /// What the group reports for it: the value named, or the documented default.
    reported_backup_retention_period: i32,
    /// The `PreferredBackupWindow` the create names, if any.
    preferred_backup_window: Option<&'static str>,
    /// The `PreferredMaintenanceWindow` the create names, if any — reported as it was supplied.
    preferred_maintenance_window: Option<&'static str>,
    /// What the group reports for the maintenance window.
    reported_maintenance_window: &'static str,
    /// The `CopyTagsToSnapshot` the create names, if any, and what the group reports.
    copy_tags_to_snapshot: Option<bool>,
    reported_copy_tags_to_snapshot: bool,
    /// The `DeletionProtection` the create names, if any, and what the group reports.
    deletion_protection: Option<bool>,
    reported_deletion_protection: bool,
    /// The tags the create names.
    tags: &'static [(&'static str, &'static str)],
}

/// The DB cluster groups the round trip creates and reads back.
///
/// The rows differ along what the rule generalises over: both engines the model publishes,
/// each published bound of `BackupRetentionPeriod` and its default, a named and a defaulted
/// window pair, both settings of the two booleans and their defaults, identifiers at one
/// character and at the longest length the model admits, an identifier in mixed case, and
/// groups carrying no tags, one tag and two.
const GROUP_CASES: &[GroupCase] = &[
    GroupCase {
        case: "nothing but the required members",
        identifier: "emu-cluster-group-minimal",
        engine: "aurora-mysql",
        backup_retention_period: None,
        reported_backup_retention_period: DEFAULT_DB_CLUSTER_GROUP_BACKUP_RETENTION_PERIOD,
        preferred_backup_window: None,
        preferred_maintenance_window: None,
        reported_maintenance_window: DEFAULTED_MAINTENANCE_WINDOW,
        copy_tags_to_snapshot: None,
        reported_copy_tags_to_snapshot: false,
        deletion_protection: None,
        reported_deletion_protection: false,
        tags: &[],
    },
    GroupCase {
        case: "the other engine, the retention floor, both booleans on, two tags",
        identifier: "emu-cluster-group-postgres",
        engine: "aurora-postgresql",
        backup_retention_period: Some(1),
        reported_backup_retention_period: 1,
        preferred_backup_window: Some("03:00-03:30"),
        preferred_maintenance_window: Some("Sun:04:00-Sun:04:30"),
        reported_maintenance_window: "Sun:04:00-Sun:04:30",
        copy_tags_to_snapshot: Some(true),
        reported_copy_tags_to_snapshot: true,
        deletion_protection: Some(true),
        reported_deletion_protection: true,
        tags: &[("env", "emu"), ("team", "data")],
    },
    GroupCase {
        case: "the retention ceiling, both booleans off, one tag",
        identifier: "emu-cluster-group-ceiling",
        engine: "aurora-mysql",
        backup_retention_period: Some(35),
        reported_backup_retention_period: 35,
        preferred_backup_window: Some("23:30-00:00"),
        preferred_maintenance_window: Some("wed:01:00-wed:01:30"),
        reported_maintenance_window: "Wed:01:00-Wed:01:30",
        copy_tags_to_snapshot: Some(false),
        reported_copy_tags_to_snapshot: false,
        deletion_protection: Some(false),
        reported_deletion_protection: false,
        tags: &[("only", "one")],
    },
    GroupCase {
        case: "an identifier of one character",
        identifier: "e",
        engine: "aurora-postgresql",
        backup_retention_period: Some(7),
        reported_backup_retention_period: 7,
        preferred_backup_window: None,
        preferred_maintenance_window: None,
        reported_maintenance_window: DEFAULTED_MAINTENANCE_WINDOW,
        copy_tags_to_snapshot: None,
        reported_copy_tags_to_snapshot: false,
        deletion_protection: None,
        reported_deletion_protection: false,
        tags: &[],
    },
    GroupCase {
        case: "the longest identifier the model admits",
        identifier: LONGEST_IDENTIFIER,
        engine: "aurora-mysql",
        backup_retention_period: Some(14),
        reported_backup_retention_period: 14,
        preferred_backup_window: None,
        preferred_maintenance_window: None,
        reported_maintenance_window: DEFAULTED_MAINTENANCE_WINDOW,
        copy_tags_to_snapshot: None,
        reported_copy_tags_to_snapshot: false,
        deletion_protection: None,
        reported_deletion_protection: false,
        tags: &[],
    },
    GroupCase {
        case: "an identifier in mixed case, stored as a lowercase string",
        identifier: "Emu-Cluster-Group-Mixed",
        engine: "aurora-postgresql",
        backup_retention_period: None,
        reported_backup_retention_period: DEFAULT_DB_CLUSTER_GROUP_BACKUP_RETENTION_PERIOD,
        preferred_backup_window: None,
        preferred_maintenance_window: None,
        reported_maintenance_window: DEFAULTED_MAINTENANCE_WINDOW,
        copy_tags_to_snapshot: None,
        reported_copy_tags_to_snapshot: false,
        deletion_protection: None,
        reported_deletion_protection: false,
        tags: &[],
    },
];

/// `CreateDBClusterGroup` for one row.
async fn create_group(router: &MultiServiceRouter, row: &GroupCase) -> (u16, String) {
    let mut request: Vec<(String, String)> = vec![
        (
            "DBClusterGroupIdentifier".to_string(),
            row.identifier.to_string(),
        ),
        ("Engine".to_string(), row.engine.to_string()),
    ];
    if let Some(period) = row.backup_retention_period {
        request.push(("BackupRetentionPeriod".to_string(), period.to_string()));
    }
    if let Some(window) = row.preferred_backup_window {
        request.push(("PreferredBackupWindow".to_string(), window.to_string()));
    }
    if let Some(window) = row.preferred_maintenance_window {
        request.push(("PreferredMaintenanceWindow".to_string(), window.to_string()));
    }
    if let Some(copy) = row.copy_tags_to_snapshot {
        request.push(("CopyTagsToSnapshot".to_string(), copy.to_string()));
    }
    if let Some(protect) = row.deletion_protection {
        request.push(("DeletionProtection".to_string(), protect.to_string()));
    }
    for (index, (key, value)) in row.tags.iter().enumerate() {
        request.push((format!("Tags.Tag.{}.Key", index + 1), (*key).to_string()));
        request.push((format!("Tags.Tag.{}.Value", index + 1), (*value).to_string()));
    }
    call(router, "CreateDBClusterGroup", &request).await
}

/// Read one DB cluster group back by identifier.
async fn describe_group(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterGroups",
        &params!["DBClusterGroupIdentifier" => named],
    )
    .await
}

/// Assert every member of one row against the `DBClusterGroup` element in `body`, whichever
/// call answered it, for the `status` it is expected to report.
fn assert_group_members(case: &str, body: &str, row: &GroupCase, status: &str) {
    let folded = row.identifier.to_ascii_lowercase();
    for (member, expected) in [
        ("DBClusterGroupIdentifier", folded.clone()),
        ("Status", status.to_string()),
        ("Engine", row.engine.to_string()),
        (
            "BackupRetentionPeriod",
            row.reported_backup_retention_period.to_string(),
        ),
        (
            "PreferredBackupWindow",
            row.preferred_backup_window
                .unwrap_or(DEFAULT_PREFERRED_BACKUP_WINDOW)
                .to_string(),
        ),
        (
            "PreferredMaintenanceWindow",
            row.reported_maintenance_window.to_string(),
        ),
        (
            "CopyTagsToSnapshot",
            row.reported_copy_tags_to_snapshot.to_string(),
        ),
        (
            "DeletionProtection",
            row.reported_deletion_protection.to_string(),
        ),
        // A group no routing was asked for publishes no routing endpoint, which is what
        // `RoutingEnabled` reports.
        ("RoutingEnabled", "false".to_string()),
    ] {
        let reported = text(body, member);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {member} {expected:?}, got {reported:?} in {body}"
        );
    }
    // The server-minted, immutable id: a `clustergroup-` token, opaque and never the
    // caller's own identifier.
    let resource_id = text(body, "DBClusterGroupResourceId");
    let token = resource_id
        .strip_prefix("clustergroup-")
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted resource id, got {resource_id:?}"));
    // ... written in the lowercase hexadecimal alphabet, at the one width this service mints
    // it at, so it is opaque and never the caller's own identifier.
    assert!(
        token.len() == DB_CLUSTER_GROUP_RESOURCE_ID_TOKEN_LEN
            && token.chars().all(|character| character.is_ascii_digit()
                || ('a'..='f').contains(&character)),
        "case {case:?}: expected an opaque server-minted token of \
         {DB_CLUSTER_GROUP_RESOURCE_ID_TOKEN_LEN} hexadecimal characters, got {token:?}"
    );
    // The ARN names the group by that immutable id, under the Region the create was signed
    // for and the account this emulator presents.
    let arn = text(body, "DBClusterGroupArn");
    assert_eq!(
        arn,
        format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster-group:{resource_id}"),
        "case {case:?}: expected the ARN to name the group by its resource id, got {arn:?}"
    );
    // "The time when the DB cluster group was created, in Universal Coordinated Time (UTC)."
    let created = text(body, "DBClusterGroupCreateTime");
    assert!(
        created.starts_with("20") && created.ends_with('Z'),
        "case {case:?}: expected a UTC create time, got {created:?}"
    );
    // "After you create a DB cluster group, use AddDBClusterToDBClusterGroup to add DB
    // clusters to it": a group this create has just made holds no member, and reports no
    // engine-version span of members it does not have.
    let members = texts(body, "DBClusterArn");
    assert!(
        members.is_empty(),
        "case {case:?}: expected no member DB cluster, got {members:?}"
    );
    for absent in [
        "MinEngineVersion",
        "MaxEngineVersion",
        "RoutingEndpointConfigurationInfo",
        "AdminUsername",
    ] {
        assert!(
            optional_text(body, absent).is_none(),
            "case {case:?}: expected no {absent}, got {:?}",
            optional_text(body, absent)
        );
    }
    // "The earliest/latest time to which the DB cluster group can be restored with
    // point-in-time restore": a group that is still being created has no backup to restore
    // from yet, and one that is ready to use reports the window its automated backups cover.
    for member in ["EarliestRestorableTime", "LatestRestorableTime"] {
        let reported = optional_text(body, member);
        match status == CREATING {
            true => assert!(
                reported.is_none(),
                "case {case:?}: a group being created has nothing to restore to, got \
                 {reported:?}"
            ),
            false => assert!(
                reported
                    .as_deref()
                    .is_some_and(|value| value.starts_with("20") && value.ends_with('Z')),
                "case {case:?}: expected a UTC {member}, got {reported:?} in {body}"
            ),
        }
    }
    // The tags the create assigned, read back as a set of `<Key>`/`<Value>` pairs.
    let keys = texts(body, "Key");
    let values = texts(body, "Value");
    let expected_keys: Vec<String> = row.tags.iter().map(|(key, _)| (*key).to_string()).collect();
    let expected_values: Vec<String> =
        row.tags.iter().map(|(_, value)| (*value).to_string()).collect();
    assert_eq!(
        keys, expected_keys,
        "case {case:?}: expected tag keys {expected_keys:?}, got {keys:?} in {body}"
    );
    assert_eq!(
        values, expected_values,
        "case {case:?}: expected tag values {expected_values:?}, got {values:?} in {body}"
    );
}

/// RULE: a DB cluster group a create persisted is reported by every later read of its Region
/// with the settings that create resolved, under the folded identifier, and it reaches
/// `available` on its own.
#[tokio::test]
async fn a_created_db_cluster_group_is_reported_by_every_later_read() {
    let router = emulator();

    for row in GROUP_CASES {
        let created = expect_ok(row.case, create_group(&router, row).await);
        // The create answers the transient status the real service reports.
        assert_group_members(row.case, &created, row, CREATING);

        // The read the client makes next: a REPORTING call, polled until the transition this
        // service owes the group has come due — nothing here waits for a span.
        let folded = row.identifier.to_ascii_lowercase();
        let (settled, _polls) = poll_until(
            row.case,
            "the DB cluster group to become available",
            || describe_group(&router, &folded),
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;
        assert_group_members(row.case, &settled, row, AVAILABLE);

        // The identifier "is stored as a lowercase string", so a lookup in any case finds the
        // one record.
        let by_upper = expect_ok(
            row.case,
            describe_group(&router, &row.identifier.to_ascii_uppercase()).await,
        );
        assert_eq!(
            text(&by_upper, "DBClusterGroupIdentifier"),
            folded,
            "case {:?}: expected the upper-case lookup to find the one group, got {by_upper}",
            row.case
        );
    }

    // ... and the unfiltered report carries every group of the Region, once each.
    let all = expect_ok(
        "the whole report",
        call(&router, "DescribeDBClusterGroups", &params!["MaxRecords" => 100]).await,
    );
    let mut reported: Vec<String> = subtrees(&all, "DBClusterGroup")
        .iter()
        .map(|group| text(group, "DBClusterGroupIdentifier"))
        .collect();
    reported.sort();
    let mut expected: Vec<String> = GROUP_CASES
        .iter()
        .map(|row| row.identifier.to_ascii_lowercase())
        .collect();
    expected.sort();
    assert_eq!(
        reported, expected,
        "expected the report to carry every created group, got {reported:?}"
    );
}

/// RULE: one identifier names one DB cluster group per Region — a second create under it is
/// the modelled already-exists fault and changes nothing — and a group created in one Region
/// is invisible from another.
#[tokio::test]
async fn one_identifier_names_one_group_in_one_region() {
    let router = emulator();
    let row = &GROUP_CASES[0];
    let folded = row.identifier.to_ascii_lowercase();
    expect_ok("the first create", create_group(&router, row).await);

    // A second create under the same identifier, and under the same identifier in another
    // case, is refused with the sentence the service words that collision with.
    for (case, named) in [
        ("the identifier as it was created", folded.clone()),
        ("the identifier in another case", folded.to_ascii_uppercase()),
    ] {
        let body = expect_error(
            case,
            call(
                &router,
                "CreateDBClusterGroup",
                &params![
                    "DBClusterGroupIdentifier" => named,
                    "Engine" => row.engine,
                ],
            )
            .await,
            400,
            ALREADY_EXISTS,
        );
        let expected = DB_CLUSTER_GROUP_ALREADY_EXISTS_MESSAGE;
        let message = text(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
    // The first group is still the one the identifier resolves to, with the engine it was
    // created with.
    let reported = expect_ok("the stored group", describe_group(&router, &folded).await);
    assert_eq!(
        text(&reported, "Engine"),
        row.engine,
        "expected the stored group to keep its engine, got {reported}"
    );

    // Another Region holds no group of that identifier at all: the lookup is the modelled
    // not-found fault, and the unfiltered report there is empty.
    let elsewhere = expect_error(
        "the same identifier in another Region",
        call_in(
            &router,
            OTHER_REGION,
            "DescribeDBClusterGroups",
            &params!["DBClusterGroupIdentifier" => folded.clone()],
        )
        .await,
        404,
        NOT_FOUND,
    );
    let expected = DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE;
    let message = text(&elsewhere, "Message");
    assert_eq!(
        message, expected,
        "expected {expected:?}, got {message:?} in another Region"
    );
    let empty = expect_ok(
        "the other Region's report",
        call_in(
            &router,
            OTHER_REGION,
            "DescribeDBClusterGroups",
            &[("MaxRecords", "20")],
        )
        .await,
    );
    assert!(
        subtrees(&empty, "DBClusterGroup").is_empty(),
        "expected no group in {OTHER_REGION}, got {empty}"
    );
    // ... and the same identifier IS free there, which is what makes the collision above a
    // statement about one Region.
    expect_ok(
        "a group of the same identifier in another Region",
        call_in(
            &router,
            OTHER_REGION,
            "CreateDBClusterGroup",
            &params![
                "DBClusterGroupIdentifier" => folded.clone(),
                "Engine" => "aurora-postgresql",
            ],
        )
        .await,
    );
}

/// One refused create: the case it stands for, the parameters it carries beyond the
/// identifier, the Query API code it is answered with, and the sentence that code carries.
type RefusedCase = (
    &'static str,
    Vec<(&'static str, String)>,
    &'static str,
    String,
);

/// One routing-endpoint row: the case, the group's identifier, how many of the subnets below
/// the request names, the `NetworkType` it names (if any) and the routing parameters it sets.
type RoutingCase = (
    &'static str,
    &'static str,
    usize,
    Option<&'static str>,
    &'static [(&'static str, &'static str)],
);

/// RULE: a create whose own parameters settle the refusal is answered with the Query API code
/// for that class and persists nothing — the refused identifier reports no group afterwards.
#[tokio::test]
async fn a_refused_create_answers_its_class_and_persists_nothing() {
    let router = emulator();

    // (the case, the extra parameters, the expected code, the expected sentence)
    let rows: Vec<RefusedCase> = vec![
        (
            "an engine no DB cluster group runs",
            vec![("Engine", "postgres".to_string())],
            INVALID_PARAMETER_VALUE,
            check_db_cluster_group_engine("postgres")
                .expect_err("postgres is no DB cluster group engine"),
        ),
        (
            "an engine in another case",
            vec![("Engine", "Aurora-MySQL".to_string())],
            INVALID_PARAMETER_VALUE,
            check_db_cluster_group_engine("Aurora-MySQL")
                .expect_err("an engine is one of the published values exactly"),
        ),
        (
            "one day below the retention floor",
            vec![
                ("Engine", "aurora-mysql".to_string()),
                ("BackupRetentionPeriod", "0".to_string()),
            ],
            INVALID_PARAMETER_VALUE,
            check_backup_retention_period(0, &DB_CLUSTER_GROUP_BACKUP_RETENTION_RANGE)
                .expect_err("0 is below the floor"),
        ),
        (
            "one day above the retention ceiling",
            vec![
                ("Engine", "aurora-mysql".to_string()),
                ("BackupRetentionPeriod", "36".to_string()),
            ],
            INVALID_PARAMETER_VALUE,
            check_backup_retention_period(36, &DB_CLUSTER_GROUP_BACKUP_RETENTION_RANGE)
                .expect_err("36 is above the ceiling"),
        ),
        (
            "an admin user name without its password",
            vec![
                ("Engine", "aurora-mysql".to_string()),
                ("AdminUsername", "emuadmin".to_string()),
            ],
            INVALID_PARAMETER_COMBINATION,
            admin_user_pair_message("AdminUsername", "AdminUserPassword"),
        ),
        (
            "an admin user password without its name",
            vec![
                ("Engine", "aurora-postgresql".to_string()),
                ("AdminUserPassword", "emu-password-1".to_string()),
            ],
            INVALID_PARAMETER_COMBINATION,
            admin_user_pair_message("AdminUserPassword", "AdminUsername"),
        ),
        (
            "routing asked for with no subnets",
            vec![
                ("Engine", "aurora-mysql".to_string()),
                ("EnableRouting", "true".to_string()),
                ("AdminUsername", "emuadmin".to_string()),
                ("AdminUserPassword", "emu-password-1".to_string()),
            ],
            INVALID_PARAMETER_COMBINATION,
            routing_requires_message("RoutingEndpointConfiguration.VpcSubnetIds"),
        ),
        (
            "routing asked for with no admin user",
            vec![
                ("Engine", "aurora-mysql".to_string()),
                ("EnableRouting", "true".to_string()),
                (
                    "RoutingEndpointConfiguration.VpcSubnetIds.SubnetIdentifier.1",
                    "subnet-0a1b2c3d".to_string(),
                ),
                (
                    "RoutingEndpointConfiguration.VpcSubnetIds.SubnetIdentifier.2",
                    "subnet-0e4f5a6b7c8d9e0f1".to_string(),
                ),
            ],
            INVALID_PARAMETER_COMBINATION,
            routing_requires_message("AdminUsername"),
        ),
        (
            "routing asked for in one subnet only",
            vec![
                ("Engine", "aurora-postgresql".to_string()),
                ("EnableRouting", "true".to_string()),
                ("AdminUsername", "emuadmin".to_string()),
                ("AdminUserPassword", "emu-password-1".to_string()),
                (
                    "RoutingEndpointConfiguration.VpcSubnetIds.SubnetIdentifier.1",
                    "subnet-0a1b2c3d".to_string(),
                ),
            ],
            INVALID_PARAMETER_COMBINATION,
            too_few_routing_subnets_message(1),
        ),
        (
            "a routing configuration without routing",
            vec![
                ("Engine", "aurora-mysql".to_string()),
                (
                    "RoutingEndpointConfiguration.VpcSubnetIds.SubnetIdentifier.1",
                    "subnet-0a1b2c3d".to_string(),
                ),
            ],
            INVALID_PARAMETER_COMBINATION,
            "RoutingEndpointConfiguration can be specified only when EnableRouting is true"
                .to_string(),
        ),
        (
            "a value that is no subnet id at all",
            vec![
                ("Engine", "aurora-mysql".to_string()),
                ("EnableRouting", "true".to_string()),
                ("AdminUsername", "emuadmin".to_string()),
                ("AdminUserPassword", "emu-password-1".to_string()),
                (
                    "RoutingEndpointConfiguration.VpcSubnetIds.SubnetIdentifier.1",
                    "not-a-subnet".to_string(),
                ),
                (
                    "RoutingEndpointConfiguration.VpcSubnetIds.SubnetIdentifier.2",
                    "subnet-0a1b2c3d".to_string(),
                ),
            ],
            "InvalidSubnet",
            service_com_amazonaws_rds_amazonrdsv19::state::check_subnet_id("not-a-subnet")
                .expect_err("that value is no subnet id"),
        ),
    ];

    for (index, (case, extra, code, expected)) in rows.iter().enumerate() {
        let identifier = format!("emu-cluster-group-refused-{index}");
        let mut request: Vec<(&str, String)> =
            vec![("DBClusterGroupIdentifier", identifier.clone())];
        request.extend(extra.iter().cloned());
        let body = expect_error(
            case,
            call(&router, "CreateDBClusterGroup", &request).await,
            400,
            code,
        );
        let message = text(&body, "Message");
        assert_eq!(
            &message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // Nothing was left behind: the refused identifier reports no group at all.
        expect_error(
            case,
            describe_group(&router, &identifier).await,
            404,
            NOT_FOUND,
        );
    }
}

/// RULE: a group routing was enabled for publishes its routing endpoint — the placement and
/// settings the request named, with the defaults its own members document for the ones it did
/// not — and the admin user that endpoint logs in as, while the password it carried is
/// reported nowhere.
#[tokio::test]
async fn a_routing_group_publishes_the_endpoint_it_was_configured_with() {
    let router = emulator();
    let subnets = [
        "subnet-0a1b2c3d",
        "subnet-0e4f5a6b7c8d9e0f1",
        "subnet-1b2c3d4e",
    ];
    // The rows differ along what the rule generalises over: how many subnets past the
    // documented minimum the request names, whether it names the network type, and whether it
    // sets a routing parameter.
    let rows: [RoutingCase; 3] = [
        (
            "the minimum placement, nothing else named",
            "emu-routing-minimum",
            MIN_ROUTING_ENDPOINT_SUBNETS,
            None,
            &[],
        ),
        (
            "one subnet past the minimum, with the IPv4 network named",
            "emu-routing-ipv4",
            3,
            Some(NETWORK_TYPE_IPV4),
            &[],
        ),
        (
            "the minimum placement with routing parameters set",
            "emu-routing-parameters",
            MIN_ROUTING_ENDPOINT_SUBNETS,
            None,
            &[("max_connections", "1000"), ("idle_timeout", "60")],
        ),
    ];

    for (case, identifier, subnet_count, network_type, parameters) in rows {
        let mut request: Vec<(String, String)> = vec![
            (
                "DBClusterGroupIdentifier".to_string(),
                identifier.to_string(),
            ),
            ("Engine".to_string(), "aurora-mysql".to_string()),
            ("EnableRouting".to_string(), "true".to_string()),
            ("AdminUsername".to_string(), "emuadmin".to_string()),
            ("AdminUserPassword".to_string(), "emu-password-1".to_string()),
        ];
        for (index, subnet) in subnets[..subnet_count].iter().enumerate() {
            request.push((
                format!(
                    "RoutingEndpointConfiguration.VpcSubnetIds.SubnetIdentifier.{}",
                    index + 1
                ),
                (*subnet).to_string(),
            ));
        }
        if let Some(network_type) = network_type {
            request.push((
                "RoutingEndpointConfiguration.NetworkType".to_string(),
                network_type.to_string(),
            ));
        }
        for (index, (name, value)) in parameters.iter().enumerate() {
            request.push((
                format!(
                    "RoutingEndpointConfiguration.Parameters.entry.{}.key",
                    index + 1
                ),
                (*name).to_string(),
            ));
            request.push((
                format!(
                    "RoutingEndpointConfiguration.Parameters.entry.{}.value",
                    index + 1
                ),
                (*value).to_string(),
            ));
        }
        let created = expect_ok(case, call(&router, "CreateDBClusterGroup", &request).await);
        for (member, expected) in [
            ("RoutingEnabled", "true".to_string()),
            ("AdminUsername", "emuadmin".to_string()),
        ] {
            let reported = text(&created, member);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {member} {expected:?}, got {reported:?} in {created}"
            );
        }
        // The password is `@sensitive` and no member reports it: it appears nowhere in the
        // response.
        assert!(
            !created.contains("emu-password-1"),
            "case {case:?}: the admin user password must not be reported, got {created}"
        );
        let endpoint = subtrees(&created, "RoutingEndpointConfigurationInfo")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected a routing endpoint in {created}"));
        // The placement the request named, read back subnet for subnet, and the IPv4 network
        // its own member documents as the default. The list's members are the
        // `SubnetIdentifier` elements its own `xmlName` publishes.
        let reported_subnets = subtrees(&endpoint, "VpcSubnetIds")
            .into_iter()
            .next()
            .map(|list| texts(&list, "SubnetIdentifier"))
            .unwrap_or_default();
        assert_eq!(
            reported_subnets,
            subnets[..subnet_count]
                .iter()
                .map(|subnet| (*subnet).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the named subnets, got {reported_subnets:?}"
        );
        let reported_network = text(&endpoint, "NetworkType");
        assert_eq!(
            reported_network, NETWORK_TYPE_IPV4,
            "case {case:?}: expected the IPv4 network, got {reported_network:?}"
        );
        // The endpoint comes up WITH the group, so it reports `creating` beside it ...
        let reported_status = text(&endpoint, "Status");
        assert_eq!(
            reported_status, CREATING,
            "case {case:?}: expected the endpoint to report {CREATING:?}, got \
             {reported_status:?}"
        );
        // ... and publishes the two names a read/write-splitting client dials, which differ
        // only in their role label and carry no port.
        let writer = text(&endpoint, "Endpoint");
        let reader = text(&endpoint, "ReaderEndpoint");
        for (which, name) in [("writer", &writer), ("reader", &reader)] {
            assert!(
                name.starts_with(&format!("{identifier}.cluster-")) && name.ends_with(REGION_SUFFIX)
                    && !name.contains(':'),
                "case {case:?}: expected the {which} endpoint to be a published host name of \
                 the group, got {name:?}"
            );
        }
        assert_ne!(
            writer, reader,
            "case {case:?}: the two endpoint names must differ, got {writer:?} for both"
        );
        // The port the group's engine is dialled on: Aurora MySQL's own default.
        let port = text(&endpoint, "Port");
        assert_eq!(
            port, "3306",
            "case {case:?}: expected the engine's port, got {port:?}"
        );
        // The routing parameters the request set, and nothing invented for the ones it did
        // not.
        let names = texts(&endpoint, "key");
        let values = texts(&endpoint, "value");
        let mut expected_names: Vec<String> =
            parameters.iter().map(|(name, _)| (*name).to_string()).collect();
        expected_names.sort();
        let mut expected_values: Vec<String> = parameters
            .iter()
            .map(|(_, value)| (*value).to_string())
            .collect();
        expected_values.sort();
        let (mut names, mut values) = (names, values);
        names.sort();
        values.sort();
        assert_eq!(
            names, expected_names,
            "case {case:?}: expected the routing parameters {expected_names:?}, got {names:?}"
        );
        assert_eq!(
            values, expected_values,
            "case {case:?}: expected the routing parameter values {expected_values:?}, got \
             {values:?}"
        );

        // The endpoint reaches `available` with the group it belongs to.
        let (settled, _polls) = poll_until(
            case,
            "the DB cluster group to become available",
            || describe_group(&router, identifier),
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;
        let settled_endpoint = subtrees(&settled, "RoutingEndpointConfigurationInfo")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected a routing endpoint in {settled}"));
        let settled_status = text(&settled_endpoint, "Status");
        assert_eq!(
            settled_status, AVAILABLE,
            "case {case:?}: expected the endpoint to settle to {AVAILABLE:?}, got \
             {settled_status:?}"
        );
    }
}

/// The DNS zone the published host names of a group created in [`REGION`] sit in.
const REGION_SUFFIX: &str = ".us-west-2.rds.amazonaws.com";

/// RULE: the report pages in its own order — `MaxRecords` bounds one page and the `Marker` it
/// answers resumes beyond it — and the whole set is reported exactly once across the pages.
#[tokio::test]
async fn the_db_cluster_group_report_pages_in_its_own_order() {
    let router = emulator();
    // The published page-size window is "Minimum 20, maximum 100", so a page boundary is
    // observable only over more than twenty groups.
    let count = 22usize;
    for index in 0..count {
        let identifier = format!("emu-paged-cluster-group-{index:02}");
        expect_ok(
            &identifier,
            call(
                &router,
                "CreateDBClusterGroup",
                &params![
                    "DBClusterGroupIdentifier" => identifier.clone(),
                    "Engine" => "aurora-mysql",
                ],
            )
            .await,
        );
    }

    let first = expect_ok(
        "the first page",
        call(&router, "DescribeDBClusterGroups", &params!["MaxRecords" => 20]).await,
    );
    let first_page: Vec<String> = subtrees(&first, "DBClusterGroup")
        .iter()
        .map(|group| text(group, "DBClusterGroupIdentifier"))
        .collect();
    assert_eq!(
        first_page.len(),
        20,
        "expected a full first page, got {first_page:?}"
    );
    let marker = text(&first, "Marker");
    let second = expect_ok(
        "the page the marker resumes",
        call(
            &router,
            "DescribeDBClusterGroups",
            &params!["MaxRecords" => 20, "Marker" => marker],
        )
        .await,
    );
    let second_page: Vec<String> = subtrees(&second, "DBClusterGroup")
        .iter()
        .map(|group| text(group, "DBClusterGroupIdentifier"))
        .collect();
    assert_eq!(
        second_page.len(),
        count - 20,
        "expected the rest on the second page, got {second_page:?}"
    );
    assert!(
        optional_text(&second, "Marker").is_none(),
        "expected no marker past the last page, got {second}"
    );
    let mut all = first_page.clone();
    all.extend(second_page.clone());
    let mut sorted = all.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        sorted.len(),
        count,
        "expected every group exactly once across the pages, got {all:?}"
    );
    // The pages are in the report's own order, which is the stored key order.
    let mut ordered = all.clone();
    ordered.sort();
    assert_eq!(
        all, ordered,
        "expected the pages in key order, got {all:?}"
    );
}

/// RULE: `Filters` publishes no filter name for this report, so a filter is refused rather
/// than ignored — ignoring one would report groups the caller excluded.
#[tokio::test]
async fn the_report_refuses_a_filter_it_has_no_meaning_for() {
    let router = emulator();
    for name in ["db-cluster-group-id", "engine", ""] {
        let case = format!("the filter {name:?}");
        let body = expect_error(
            &case,
            call(
                &router,
                "DescribeDBClusterGroups",
                &params![
                    "Filters.Filter.1.Name" => name,
                    "Filters.Filter.1.Values.Value.1" => "anything",
                ],
            )
            .await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&body, "Message");
        assert!(
            message.contains(name) || name.is_empty(),
            "case {case:?}: expected the refusal to name the filter, got {message:?}"
        );
    }
}
