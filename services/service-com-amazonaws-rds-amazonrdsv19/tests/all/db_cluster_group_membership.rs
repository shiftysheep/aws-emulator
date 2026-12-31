// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the MEMBERSHIP of a DB cluster in a DB cluster group:
//! `AddDBClusterToDBClusterGroup` and `RemoveDBClusterFromDBClusterGroup`, read back through
//! `DescribeDBClusterGroups` and `DescribeDBClusters`, with the `DeleteDBCluster` that a
//! membership blocks and the `ModifyDBCluster` that moves a member's upgrade wave.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly as
//! the production router mounts it (through `db_instances::emulator`, the one mounting helper
//! this test target has), and each request is a real awsQuery form POST carrying the SigV4
//! credential scope the router keys on. The assertions read the XML the emulator answers with,
//! so a handler that computed nothing could not pass them.
//!
//! The rule under test: the membership of a DB cluster in a DB cluster group is state the
//! GROUP's member list holds — an add writes it and a remove ends it — and every operation
//! that reports or depends on it answers from that one list: the group reports each member as a
//! `DBClusterGroupMember$DBClusterArn`, the member cluster reports the group as its
//! `DBClusterGroupIdentifier` with the wave the add assigned and `ModifyDBCluster` moved, a
//! cluster that is still a member cannot be deleted, and a cluster that is no member of the
//! named group cannot be removed from it.
//!
//! The tables below span what that rule generalises over: both engines the model publishes for
//! a DB cluster group, an upgrade wave named at each published bound of its range and one left
//! to the documented default, a cluster named by its identifier, in another case and by its
//! ARN, a group named as created and in another case, and each precondition the add holds the
//! two resources to (the group's status, the cluster's status, a second membership, the shared
//! engine, the retention floor and the window overlap).

use service_com_amazonaws_rds_amazonrdsv19::state::{
    cluster_below_cluster_group_minimum_version_message,
    db_cluster_group_not_available_for_modification_message, db_cluster_not_found_message,
    db_cluster_not_available_for_modification_message,
    CLUSTER_ALREADY_IN_A_CLUSTER_GROUP_MESSAGE,
    CLUSTER_BACKUP_RETENTION_BELOW_CLUSTER_GROUP_MESSAGE,
    CLUSTER_ENGINE_DIFFERS_FROM_CLUSTER_GROUP_MESSAGE, CLUSTER_NOT_IN_A_CLUSTER_GROUP_MESSAGE,
    CLUSTER_WINDOW_OVERLAPS_CLUSTER_GROUP_BACKUP_WINDOW_MESSAGE,
    cluster_is_a_cluster_group_member_message,
    DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE, DB_CLUSTER_GROUP_UPGRADE_WAVE_RANGE,
    DEFAULT_DB_CLUSTER_GROUP_UPGRADE_WAVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, emulator, expect_error, expect_ok, optional_text, subtrees, text, texts, REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the member ARNs are read against.
const ACCOUNT: &str = "000000000000";

/// The wire error `<Code>` of `InvalidDBClusterStateFault`, as its `awsQueryError` trait
/// declares it.
const INVALID_CLUSTER_STATE: &str = "InvalidDBClusterStateFault";

/// The wire error `<Code>` of `InvalidDBClusterGroupStateFault`, likewise.
const INVALID_GROUP_STATE: &str = "InvalidDBClusterGroupState";

/// The wire error `<Code>` of `DBClusterGroupNotFoundFault`, likewise.
const GROUP_NOT_FOUND: &str = "DBClusterGroupNotFound";

/// The wire error `<Code>` of `DBClusterNotFoundFault`, likewise.
const CLUSTER_NOT_FOUND: &str = "DBClusterNotFoundFault";

/// The Query API common error a request whose members cannot hold together is refused with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The Query API common error a value the parameter does not accept is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// How the request NAMES the DB cluster it adds or removes.
#[derive(Debug, Clone, Copy)]
enum NamedBy {
    /// The identifier exactly as the create spelled it.
    AsCreated,
    /// The identifier in another case: the members that name a DB cluster are not
    /// case-sensitive.
    OtherCase,
    /// The cluster's ARN, the other form those members accept.
    Arn,
}

/// One row of the membership round trip.
struct MembershipCase {
    case: &'static str,
    /// The `DBClusterGroupIdentifier` the create names.
    group: &'static str,
    /// The `DBClusterIdentifier` the create names.
    cluster: &'static str,
    /// The engine both of them run — "all member DB clusters must use this engine".
    engine: &'static str,
    /// The `DBClusterGroupUpgradeWave` the add names, or `None` to leave it to the default.
    wave: Option<i32>,
    /// What the member reports for its wave: the value named, or the documented default.
    reported_wave: i32,
    /// The wave `ModifyDBCluster` moves the member to afterwards.
    moved_wave: i32,
    named_by: NamedBy,
    /// Whether the group is named in another case than the create spelled it.
    group_in_other_case: bool,
}

/// `CreateDBClusterGroup` with its two required members plus `extra`.
async fn create_group(
    router: &MultiServiceRouter,
    identifier: &str,
    engine: &str,
    extra: &[(&str, String)],
) -> (u16, String) {
    let mut request: Vec<(&str, String)> = params![
        "DBClusterGroupIdentifier" => identifier,
        "Engine" => engine,
    ]
    .to_vec();
    request.extend(extra.iter().cloned());
    call(router, "CreateDBClusterGroup", &request).await
}

/// `CreateDBCluster` with its two required members plus `extra`.
async fn create_cluster(
    router: &MultiServiceRouter,
    identifier: &str,
    engine: &str,
    extra: &[(&str, String)],
) -> (u16, String) {
    let mut request: Vec<(&str, String)> = params![
        "DBClusterIdentifier" => identifier,
        "Engine" => engine,
    ]
    .to_vec();
    request.extend(extra.iter().cloned());
    call(router, "CreateDBCluster", &request).await
}

/// `DescribeDBClusterGroups` for one group.
async fn read_group(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterGroups",
        &params!["DBClusterGroupIdentifier" => named],
    )
    .await
}

/// `DescribeDBClusters` for one cluster.
async fn read_cluster(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusters",
        &params!["DBClusterIdentifier" => named],
    )
    .await
}

/// `AddDBClusterToDBClusterGroup`, with the upgrade wave where the row names one.
async fn add_member(
    router: &MultiServiceRouter,
    group: &str,
    cluster: &str,
    wave: Option<i32>,
) -> (u16, String) {
    let mut request: Vec<(&str, String)> = params![
        "DBClusterGroupIdentifier" => group,
        "DBClusterIdentifier" => cluster,
    ]
    .to_vec();
    if let Some(wave) = wave {
        request.push(("DBClusterGroupUpgradeWave", wave.to_string()));
    }
    call(router, "AddDBClusterToDBClusterGroup", &request).await
}

/// `RemoveDBClusterFromDBClusterGroup`.
async fn remove_member(
    router: &MultiServiceRouter,
    group: &str,
    cluster: &str,
) -> (u16, String) {
    call(
        router,
        "RemoveDBClusterFromDBClusterGroup",
        &params![
            "DBClusterGroupIdentifier" => group,
            "DBClusterIdentifier" => cluster,
        ],
    )
    .await
}

/// Wait until the DB cluster group `named` reports `available`, the one status another call can
/// be taken in. The poll makes only REPORTING calls, so only a transition this service's clock
/// owes can end it.
async fn group_available(router: &MultiServiceRouter, case: &str, named: &str) {
    poll_until(
        case,
        "the DB cluster group to become available",
        || read_group(router, named),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
}

/// Wait until the DB cluster `named` reports `available`, likewise.
async fn cluster_available(router: &MultiServiceRouter, case: &str, named: &str) {
    poll_until(
        case,
        "the DB cluster to become available",
        || read_cluster(router, named),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
}

/// The member ARNs the group `named` reports.
async fn reported_members(router: &MultiServiceRouter, case: &str, named: &str) -> Vec<String> {
    let body = expect_ok(case, read_group(router, named).await);
    texts(&body, "DBClusterArn")
}

/// `arn:aws:rds:<region>:<account>:cluster:<identifier>` — the form a member is reported by.
fn cluster_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{identifier}")
}

/// Assert the message a refusal carries.
fn assert_message(case: &str, body: &str, expected: &str) {
    let message = text(body, "Message");
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?} in {body}"
    );
}

/// RULE: a DB cluster group stands on an ENGINE-VERSION FLOOR — the lowest release among its
/// member DB clusters, and the release the group itself runs while it holds none, which is the
/// LATEST release its engine publishes — and a cluster running a release BELOW that floor cannot
/// join it: the add is refused with `InvalidParameterValue` naming the candidate's release and
/// the one it has to reach, and the group's member list is unchanged. A cluster AT the floor
/// joins.
///
/// The rows span both engines a DB cluster group publishes, and for each of them the two sides of
/// the floor: the OLDEST release the engine publishes (below it) and the release the group runs
/// (at it). Every release is read from `DescribeDBEngineVersions` — the catalogue the floor is
/// ordered by — rather than written here, and the refusal is asserted again once a member stands
/// on the floor, so both readings of the floor (the group's own release and its members' lowest)
/// are covered.
#[tokio::test]
async fn an_add_is_refused_for_a_cluster_below_the_cluster_groups_engine_version_floor() {
    let router = emulator();
    for (index, engine) in ["aurora-mysql", "aurora-postgresql"].iter().enumerate() {
        let case = format!("{engine}: a cluster below the group's engine-version floor");
        // The releases the engine publishes, oldest first: the first is below every floor the
        // group can stand on, and the last is the release the group itself runs.
        let published = published_versions(&router, engine).await;
        let oldest = published
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the engine publishes no release at all"))
            .clone();
        let floor = published
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: the engine publishes no release at all"))
            .clone();
        assert_ne!(
            oldest, floor,
            "case {case:?}: the engine must publish more than one release for this rule to be \
             observable, got {published:?}"
        );

        let group = format!("emu-cgm-floor-group-{index}");
        expect_ok(&case, create_group(&router, &group, engine, &[]).await);
        group_available(&router, &case, &group).await;

        // A cluster at the OLDEST release the engine publishes is below the floor the group
        // stands on, so the add is refused and nothing is recorded.
        let below = format!("emu-cgm-floor-below-{index}");
        expect_ok(
            &case,
            create_cluster(
                &router,
                &below,
                engine,
                &params!["EngineVersion" => oldest.clone()],
            )
            .await,
        );
        cluster_available(&router, &case, &below).await;
        let refused = expect_error(
            &case,
            add_member(&router, &group, &below, None).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        assert_message(
            &case,
            &refused,
            &cluster_below_cluster_group_minimum_version_message(engine, &oldest, &floor),
        );
        let members = reported_members(&router, &case, &group).await;
        assert!(
            members.is_empty(),
            "case {case:?}: a refused add must record no membership, got {members:?}"
        );

        // A cluster AT the floor joins, and from then on the floor is read off that member.
        let at_the_floor = format!("emu-cgm-floor-at-{index}");
        expect_ok(
            &case,
            create_cluster(
                &router,
                &at_the_floor,
                engine,
                &params!["EngineVersion" => floor.clone()],
            )
            .await,
        );
        cluster_available(&router, &case, &at_the_floor).await;
        expect_ok(&case, add_member(&router, &group, &at_the_floor, None).await);
        let members = reported_members(&router, &case, &group).await;
        assert_eq!(
            members,
            vec![cluster_arn(&at_the_floor)],
            "case {case:?}: the cluster at the floor must be the group's one member"
        );

        // The older cluster is still refused, now against the floor its MEMBER stands on.
        let again = expect_error(
            &case,
            add_member(&router, &group, &below, None).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        assert_message(
            &case,
            &again,
            &cluster_below_cluster_group_minimum_version_message(engine, &oldest, &floor),
        );
    }
}

/// The releases `DescribeDBEngineVersions` publishes for `engine`, in the order it reports them —
/// an engine's releases ascending, which is the order a DB cluster group's engine-version floor is
/// read in. Each row's OWN `EngineVersion` is read from that row's subtree, so the versions its
/// upgrade targets name are not among them.
///
/// `pub(crate)` so the sibling suite that drives the version a cluster's MEMBERS report
/// (`cluster_member_engine_version.rs`) reads the catalogue through this one helper.
pub(crate) async fn published_versions(
    router: &MultiServiceRouter,
    engine: &str,
) -> Vec<String> {
    let body = expect_ok(
        engine,
        call(
            router,
            "DescribeDBEngineVersions",
            &params![
                "Engine" => engine,
                // The largest page this front door serves, so one call carries every release of
                // one engine.
                "MaxRecords" => 100,
            ],
        )
        .await,
    );
    subtrees(&body, "DBEngineVersion")
        .iter()
        .map(|row| text(row, "EngineVersion"))
        .collect()
}

/// The release a DB cluster group of `engine` RUNS, which is the engine-version floor a
/// candidate DB cluster has to reach to join it: the LATEST release `DescribeDBEngineVersions`
/// publishes for that engine.
async fn group_floor_version(router: &MultiServiceRouter, engine: &str) -> String {
    published_versions(router, engine)
        .await
        .pop()
        .unwrap_or_else(|| panic!("{engine}: the engine publishes no release at all"))
}

/// RULE: an add writes the membership onto the DB cluster group, so the group reports the
/// member's ARN and the member reports the group and its upgrade wave; a remove ends it, after
/// which the cluster runs standalone — and while the membership stands, the cluster cannot be
/// deleted and a repeated remove has no membership to end.
#[tokio::test]
async fn a_db_cluster_joins_a_cluster_group_reports_it_and_leaves_it_standalone() {
    let table: &[MembershipCase] = &[
        MembershipCase {
            case: "aurora-mysql, the wave at the top of its published range, named as created",
            group: "emu-cgm-mysql-group",
            cluster: "emu-cgm-mysql-cluster",
            engine: "aurora-mysql",
            // The published ceiling of `DBClusterGroupUpgradeWave`: "Must be a value from 1 to
            // 10".
            wave: Some(*DB_CLUSTER_GROUP_UPGRADE_WAVE_RANGE.end()),
            reported_wave: *DB_CLUSTER_GROUP_UPGRADE_WAVE_RANGE.end(),
            moved_wave: 4,
            named_by: NamedBy::AsCreated,
            group_in_other_case: false,
        },
        MembershipCase {
            case: "aurora-postgresql, the defaulted wave, the cluster named by its ARN and the \
                   group in another case",
            group: "emu-cgm-pg-group",
            cluster: "emu-cgm-pg-cluster",
            engine: "aurora-postgresql",
            wave: None,
            // "Default: 1".
            reported_wave: DEFAULT_DB_CLUSTER_GROUP_UPGRADE_WAVE,
            // The published floor of the range, which is also the default: a move TO the floor
            // from above is covered by the row before this one.
            moved_wave: *DB_CLUSTER_GROUP_UPGRADE_WAVE_RANGE.start(),
            named_by: NamedBy::Arn,
            group_in_other_case: true,
        },
        MembershipCase {
            case: "aurora-mysql, a wave inside the range, the cluster named in another case",
            group: "emu-cgm-second-group",
            cluster: "emu-cgm-second-cluster",
            engine: "aurora-mysql",
            wave: Some(3),
            reported_wave: 3,
            moved_wave: 9,
            named_by: NamedBy::OtherCase,
            group_in_other_case: false,
        },
    ];

    for row in table {
        // Each row gets its own emulator, so one row's records cannot answer another's reads.
        let router = emulator();
        expect_ok(row.case, create_group(&router, row.group, row.engine, &[]).await);
        // The cluster is created ON the group's engine-version floor — the latest release the
        // engine publishes, which is the release a DB cluster group runs — so the membership is
        // what this suite observes rather than the floor the add holds a candidate to
        // (`an_add_is_refused_for_a_cluster_below_the_cluster_groups_engine_version_floor`).
        let floor = group_floor_version(&router, row.engine).await;
        expect_ok(
            row.case,
            create_cluster(
                &router,
                row.cluster,
                row.engine,
                &params!["EngineVersion" => floor],
            )
            .await,
        );
        group_available(&router, row.case, row.group).await;
        cluster_available(&router, row.case, row.cluster).await;

        // A group nobody has added to holds no member, and a standalone cluster reports no
        // group — which is what makes the add observable at all.
        let before = reported_members(&router, row.case, row.group).await;
        assert!(
            before.is_empty(),
            "case {:?}: a group nobody added to must report no member, got {before:?}",
            row.case
        );
        let standalone = expect_ok(row.case, read_cluster(&router, row.cluster).await);
        for member in ["DBClusterGroupIdentifier", "DBClusterGroupUpgradeWave"] {
            let reported = optional_text(&standalone, member);
            assert!(
                reported.is_none(),
                "case {:?}: a standalone cluster must report no {member}, got {reported:?}",
                row.case
            );
        }

        let named_cluster = match row.named_by {
            NamedBy::AsCreated => row.cluster.to_string(),
            NamedBy::OtherCase => row.cluster.to_ascii_uppercase(),
            NamedBy::Arn => cluster_arn(row.cluster),
        };
        let named_group = match row.group_in_other_case {
            true => row.group.to_ascii_uppercase(),
            false => row.group.to_string(),
        };
        expect_ok(
            row.case,
            add_member(&router, &named_group, &named_cluster, row.wave).await,
        );

        // The group reports the member it gained, by the ARN of the cluster that joined.
        let members = reported_members(&router, row.case, row.group).await;
        assert_eq!(
            members,
            vec![cluster_arn(row.cluster)],
            "case {:?}: expected the member's ARN, got {members:?}",
            row.case
        );
        // ... and the member reports the group it joined and the wave it holds in it.
        let member = expect_ok(row.case, read_cluster(&router, row.cluster).await);
        assert_eq!(
            text(&member, "DBClusterGroupIdentifier"),
            row.group,
            "case {:?}: expected the group identifier on the member, got {member}",
            row.case
        );
        assert_eq!(
            text(&member, "DBClusterGroupUpgradeWave"),
            row.reported_wave.to_string(),
            "case {:?}: expected the upgrade wave {}, got {member}",
            row.case,
            row.reported_wave
        );

        // "To change the wave later, use ModifyDBCluster": the wave moves on the membership, and
        // every later read of the member reports the wave it moved to.
        expect_ok(
            row.case,
            call(
                &router,
                "ModifyDBCluster",
                &params![
                    "DBClusterIdentifier" => row.cluster,
                    "DBClusterGroupUpgradeWave" => row.moved_wave,
                ],
            )
            .await,
        );
        let moved = expect_ok(row.case, read_cluster(&router, row.cluster).await);
        assert_eq!(
            text(&moved, "DBClusterGroupUpgradeWave"),
            row.moved_wave.to_string(),
            "case {:?}: expected the moved upgrade wave {}, got {moved}",
            row.case,
            row.moved_wave
        );

        // A cluster that is still a member cannot be deleted: the delete is refused and writes
        // nothing, so the cluster is still reported with its membership.
        let refused = expect_error(
            row.case,
            call(
                &router,
                "DeleteDBCluster",
                &params![
                    "DBClusterIdentifier" => row.cluster,
                    "SkipFinalSnapshot" => true,
                ],
            )
            .await,
            400,
            INVALID_CLUSTER_STATE,
        );
        assert_message(
            row.case,
            &refused,
            &cluster_is_a_cluster_group_member_message(
                &text(&moved, "DbClusterResourceId"),
                &text(&moved, "DBClusterGroupIdentifier"),
            ),
        );
        let survived = expect_ok(row.case, read_cluster(&router, row.cluster).await);
        assert_eq!(
            text(&survived, "DBClusterGroupIdentifier"),
            row.group,
            "case {:?}: the refused delete must leave the membership, got {survived}",
            row.case
        );

        // The remove ends the membership: "the DB cluster continues to run as a standalone DB
        // cluster", so the group reports no member and the cluster reports no group or wave.
        expect_ok(
            row.case,
            remove_member(&router, &named_group, &named_cluster).await,
        );
        let after = reported_members(&router, row.case, row.group).await;
        assert!(
            after.is_empty(),
            "case {:?}: a group the remove emptied must report no member, got {after:?}",
            row.case
        );
        let standalone_again = expect_ok(row.case, read_cluster(&router, row.cluster).await);
        for member in ["DBClusterGroupIdentifier", "DBClusterGroupUpgradeWave"] {
            let reported = optional_text(&standalone_again, member);
            assert!(
                reported.is_none(),
                "case {:?}: the cluster must report no {member} once removed, got {reported:?}",
                row.case
            );
        }
        // A second remove has no membership to end, whichever form named the cluster: the
        // cluster is in no state the removal can be performed from.
        let again = expect_error(
            row.case,
            remove_member(&router, &named_group, &named_cluster).await,
            400,
            INVALID_CLUSTER_STATE,
        );
        assert_message(row.case, &again, CLUSTER_NOT_IN_A_CLUSTER_GROUP_MESSAGE);
        // ... and the delete the membership blocked is now taken.
        expect_ok(
            row.case,
            call(
                &router,
                "DeleteDBCluster",
                &params![
                    "DBClusterIdentifier" => row.cluster,
                    "SkipFinalSnapshot" => true,
                ],
            )
            .await,
        );
    }
}

/// RULE: every precondition the add holds the two resources to is read off the STORED records —
/// the group must exist and be available, the cluster must exist, be available and belong to no
/// group yet, run the group's engine, retain at least as many days of automated backups as the
/// group and be maintained outside the group's backup window — and a refused add records no
/// membership.
#[tokio::test]
async fn an_add_is_refused_for_every_precondition_the_two_resources_fail() {
    let router = emulator();

    // The group the admitted rows below are added to, and one of another engine, so an engine
    // mismatch is observable in both directions.
    let group = "emu-cgm-refusals-group";
    let other_engine_group = "emu-cgm-refusals-pg-group";
    // A group whose backup window covers the hour the clusters below are maintained in
    // (`mon:08:00-mon:08:30`, this service's default), so the documented overlap is reachable.
    let overlapping_group = "emu-cgm-refusals-overlap-group";
    // A group that retains more days of automated backups than a cluster created without a
    // retention period, so the documented retention floor is reachable.
    let long_retention_group = "emu-cgm-refusals-retention-group";
    let cluster = "emu-cgm-refusals-cluster";
    let second_cluster = "emu-cgm-refusals-second-cluster";

    // The add that arrives while the group is still `creating` is refused for the state the
    // group is in: the status this service's clock has yet to settle is real.
    expect_ok(
        "a group still creating",
        create_group(&router, group, "aurora-mysql", &[]).await,
    );
    expect_ok(
        "a cluster still creating",
        create_cluster(
            &router,
            cluster,
            "aurora-mysql",
            // ON the group's engine-version floor, so the preconditions this suite is about are
            // what the adds below are refused for
            // (`an_add_is_refused_for_a_cluster_below_the_cluster_groups_engine_version_floor`
            // covers the floor itself).
            &params!["EngineVersion" => group_floor_version(&router, "aurora-mysql").await],
        )
        .await,
    );
    let creating = expect_error(
        "a group still creating",
        add_member(&router, group, cluster, None).await,
        400,
        INVALID_GROUP_STATE,
    );
    assert_message(
        "a group still creating",
        &creating,
        &db_cluster_group_not_available_for_modification_message("creating"),
    );

    group_available(&router, "the group", group).await;
    cluster_available(&router, "the cluster", cluster).await;

    // The remaining groups and the second cluster, created now that the two above are up.
    expect_ok(
        "the other-engine group",
        create_group(&router, other_engine_group, "aurora-postgresql", &[]).await,
    );
    expect_ok(
        "the overlapping-window group",
        create_group(
            &router,
            overlapping_group,
            "aurora-mysql",
            &params!["PreferredBackupWindow" => "08:00-08:30"],
        )
        .await,
    );
    expect_ok(
        "the long-retention group",
        create_group(
            &router,
            long_retention_group,
            "aurora-mysql",
            &params!["BackupRetentionPeriod" => 14],
        )
        .await,
    );
    expect_ok(
        "the second cluster",
        create_cluster(
            &router,
            second_cluster,
            "aurora-mysql",
            &params!["EngineVersion" => group_floor_version(&router, "aurora-mysql").await],
        )
        .await,
    );
    // That second cluster is still coming up, and the group is available by now, so the add that
    // arrives for it is refused for the CLUSTER's state rather than the group's: the status this
    // service's clock has yet to settle is real.
    let cluster_creating = expect_error(
        "a cluster still creating",
        add_member(&router, group, second_cluster, None).await,
        400,
        INVALID_CLUSTER_STATE,
    );
    assert_message(
        "a cluster still creating",
        &cluster_creating,
        &db_cluster_not_available_for_modification_message("creating"),
    );
    for named in [other_engine_group, overlapping_group, long_retention_group] {
        group_available(&router, named, named).await;
    }
    cluster_available(&router, second_cluster, second_cluster).await;

    // (case, the group the add names, the cluster it names, the status, the wire code, the
    // sentence the refusal carries)
    let rows: Vec<(&str, String, String, u16, &str, String)> = vec![
        (
            "a DB cluster group nothing created",
            "emu-cgm-no-such-group".to_string(),
            cluster.to_string(),
            404,
            GROUP_NOT_FOUND,
            DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE.to_string(),
        ),
        (
            "a DB cluster nothing created",
            group.to_string(),
            "emu-cgm-no-such-cluster".to_string(),
            404,
            CLUSTER_NOT_FOUND,
            db_cluster_not_found_message("emu-cgm-no-such-cluster"),
        ),
        (
            "a cluster of another engine than the group",
            other_engine_group.to_string(),
            cluster.to_string(),
            400,
            INVALID_PARAMETER_COMBINATION,
            CLUSTER_ENGINE_DIFFERS_FROM_CLUSTER_GROUP_MESSAGE.to_string(),
        ),
        (
            "a cluster maintained inside the group's backup window",
            overlapping_group.to_string(),
            cluster.to_string(),
            400,
            INVALID_PARAMETER_COMBINATION,
            CLUSTER_WINDOW_OVERLAPS_CLUSTER_GROUP_BACKUP_WINDOW_MESSAGE.to_string(),
        ),
        (
            "a cluster retaining fewer days of backups than the group",
            long_retention_group.to_string(),
            cluster.to_string(),
            400,
            INVALID_PARAMETER_COMBINATION,
            CLUSTER_BACKUP_RETENTION_BELOW_CLUSTER_GROUP_MESSAGE.to_string(),
        ),
        (
            "a remove naming a cluster the group never held",
            group.to_string(),
            second_cluster.to_string(),
            400,
            INVALID_CLUSTER_STATE,
            CLUSTER_NOT_IN_A_CLUSTER_GROUP_MESSAGE.to_string(),
        ),
    ];

    for (case, named_group, named_cluster, status, code, message) in &rows {
        // The last row is a REMOVE; every other row is an add.
        let response = match message == CLUSTER_NOT_IN_A_CLUSTER_GROUP_MESSAGE {
            true => remove_member(&router, named_group, named_cluster).await,
            false => add_member(&router, named_group, named_cluster, None).await,
        };
        let refused = expect_error(case, response, *status, code);
        assert_message(case, &refused, message);
        // Nothing was written for any of them: the group the row named still holds no member.
        if named_group != "emu-cgm-no-such-group" {
            let members = reported_members(&router, case, named_group).await;
            assert!(
                members.is_empty(),
                "case {case:?}: a refused call must record no membership, got {members:?}"
            );
        }
    }

    // A cluster that IS a member belongs to no second group: the add is refused for the state
    // the cluster is in, and the group that would have gained it stays empty.
    expect_ok(
        "the admitted add",
        add_member(&router, group, cluster, None).await,
    );
    let second_group = "emu-cgm-refusals-spare-group";
    expect_ok(
        "the spare group",
        create_group(&router, second_group, "aurora-mysql", &[]).await,
    );
    group_available(&router, "the spare group", second_group).await;
    let already = expect_error(
        "a cluster that is already a member",
        add_member(&router, second_group, cluster, None).await,
        400,
        INVALID_CLUSTER_STATE,
    );
    assert_message(
        "a cluster that is already a member",
        &already,
        CLUSTER_ALREADY_IN_A_CLUSTER_GROUP_MESSAGE,
    );
    let spare_members = reported_members(&router, "the spare group", second_group).await;
    assert!(
        spare_members.is_empty(),
        "the refused add must leave the spare group empty, got {spare_members:?}"
    );
    let holding = reported_members(&router, "the holding group", group).await;
    assert_eq!(
        holding,
        vec![cluster_arn(cluster)],
        "the holding group must still report its one member, got {holding:?}"
    );
}
