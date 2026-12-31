// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what `ModifyDBCluster` HOLDS for the next maintenance window, and for the
//! two settings it refuses outright.
//!
//! Three rules, each read from the model and its documentation
//! (`smithy_query(query="operation",operation="ModifyDBCluster")`):
//!
//! * `ApplyImmediately` "specifies whether the modifications in this request are asynchronously
//!   applied as soon as possible, regardless of the `PreferredMaintenanceWindow` setting for the
//!   DB cluster. If this parameter is disabled, changes to the DB cluster are applied during the
//!   next maintenance window. … By default, this parameter is disabled." WHICH settings wait is
//!   the `ClusterPendingModifiedValues` structure itself — "contains changes that will be applied
//!   during the next maintenance window" — so a change to one of its members is HELD, the cluster
//!   goes on running the value it has, and `PendingModifiedValues` reports the requested one until
//!   the change is applied. A later request that applies that same setting leaves nothing pending
//!   for it; one that changes something else leaves the held change exactly where it was.
//! * `ScalingConfiguration` "contains the scaling configuration of an Aurora Serverless v1 DB
//!   cluster", so a request carrying one for a cluster in any other engine mode is refused with
//!   `InvalidParameterCombination` and the cluster keeps no `ScalingConfigurationInfo`.
//! * `NetworkType` is "determined by the `DBSubnetGroup` specified for the DB cluster", and a DB
//!   subnet group "can support only the IPv4 protocol or the IPv4 and the IPv6 protocols (DUAL)" —
//!   so a modification to a type the group does not support is refused with the modelled
//!   `NetworkTypeNotSupported`.
//!
//! The tables span what the rules generalise over: for the deferral, each member of
//! `ClusterPendingModifiedValues` this operation can set (a boolean, an engine version, a day
//! count and a storage type) and both values of `ApplyImmediately` beside a request that omits it;
//! for the two refusals, the engine mode the cluster is in and the network type asked for.
//!
//! Every assertion reads the XML the emulator answered, through the one wire harness this test
//! target shares (`crate::db_instances`).

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_group_membership::published_versions;
use crate::db_clusters::the_cluster;
use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, subtrees, text};
use crate::lifecycle_poll_loops::poll_until;

/// The engine the clusters below run.
const ENGINE: &str = "aurora-postgresql";

/// The Query API common error a request whose members cannot hold together is refused with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The wire error `<Code>` of `NetworkTypeNotSupported`, as its `awsQueryError` trait declares it.
const NETWORK_TYPE_NOT_SUPPORTED: &str = "NetworkTypeNotSupported";

/// `CreateDBCluster` for `identifier`, plus `extra`.
async fn create_cluster(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    extra: &[(&str, String)],
) -> String {
    let mut params: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", identifier.to_string()),
        ("Engine", ENGINE.to_string()),
        ("MasterUsername", "emuadmin".to_string()),
        ("MasterUserPassword", "emu-Secret-99".to_string()),
    ];
    params.extend(extra.iter().cloned());
    let body = expect_ok(case, call(router, "CreateDBCluster", &params).await);
    the_cluster(case, &body)
}

/// `DescribeDBClusters` for one cluster, as the one `<DBCluster>` it reports.
async fn describe_cluster(router: &MultiServiceRouter, case: &str, identifier: &str) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", identifier)],
        )
        .await,
    );
    the_cluster(case, &body)
}

/// Wait until the DB cluster `identifier` reports `available`: the status another modification can
/// be taken in. The poll makes only REPORTING calls.
async fn cluster_available(router: &MultiServiceRouter, case: &str, identifier: &str) {
    let params = [("DBClusterIdentifier", identifier.to_string())];
    poll_until(
        case,
        "the DB cluster to become available",
        || call(router, "DescribeDBClusters", &params),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
}

/// A cluster of this suite, created and up.
async fn available_cluster(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    extra: &[(&str, String)],
) {
    create_cluster(router, case, identifier, extra).await;
    cluster_available(router, case, identifier).await;
}

/// `ModifyDBCluster` for `identifier` with `settings`.
async fn modify(
    router: &MultiServiceRouter,
    identifier: &str,
    settings: &[(&str, String)],
) -> (u16, String) {
    let mut params: Vec<(&str, String)> = vec![("DBClusterIdentifier", identifier.to_string())];
    params.extend(settings.iter().cloned());
    call(router, "ModifyDBCluster", &params).await
}

/// The one `<PendingModifiedValues>` subtree a cluster envelope carries, or `None` for a cluster
/// that reports none — the element is "returned only when there are pending changes".
fn pending(cluster: &str) -> Option<String> {
    subtrees(cluster, "PendingModifiedValues").into_iter().next()
}

/// The same envelope WITHOUT that subtree, so a member the cluster itself reports is read apart
/// from the pending change of the same name.
fn without_pending(cluster: &str) -> String {
    let open = "<PendingModifiedValues>";
    let close = "</PendingModifiedValues>";
    match (cluster.find(open), cluster.find(close)) {
        (Some(start), Some(end)) => {
            let mut kept = cluster[..start].to_string();
            kept.push_str(&cluster[end + close.len()..]);
            kept
        }
        _ => cluster.to_string(),
    }
}

/// One row of the deferral table: a member of `ClusterPendingModifiedValues` this operation can
/// set, the request parameter that sets it, and the value asked for.
struct DeferralCase {
    case: &'static str,
    /// The `ModifyDBCluster` member the request carries.
    parameter: &'static str,
    /// The value it carries, or `None` for the row whose value is read from the engine's
    /// catalogue at run time (an engine version).
    value: Option<&'static str>,
    /// The element the cluster reports the change under, in its own envelope and in
    /// `PendingModifiedValues` alike.
    element: &'static str,
}

/// The rows span the members of `ClusterPendingModifiedValues` `ModifyDBCluster` can set: a
/// boolean, a day count, a storage type and — as the row whose value comes from the engine's own
/// catalogue — the engine version.
const DEFERRAL_CASES: &[DeferralCase] = &[
    DeferralCase {
        case: "IAM database authentication turned on",
        parameter: "EnableIAMDatabaseAuthentication",
        value: Some("true"),
        element: "IAMDatabaseAuthenticationEnabled",
    },
    DeferralCase {
        case: "a longer backup retention period",
        parameter: "BackupRetentionPeriod",
        value: Some("14"),
        element: "BackupRetentionPeriod",
    },
    DeferralCase {
        case: "the other storage type the cluster type publishes",
        parameter: "StorageType",
        value: Some("aurora-iopt1"),
        element: "StorageType",
    },
    DeferralCase {
        case: "an engine-version upgrade",
        parameter: "EngineVersion",
        value: None,
        element: "EngineVersion",
    },
];

/// RULE: a change to a setting `ClusterPendingModifiedValues` carries is HELD for the next
/// maintenance window when `ApplyImmediately` is disabled — the cluster goes on running the value
/// it has and reports the requested one as pending — and it is in force at once when the request
/// asks for it immediately.
#[tokio::test]
async fn a_deferred_modification_is_reported_as_pending_until_it_is_applied() {
    let router = emulator();
    // The release the engine publishes before its current one, for the engine-version row: the
    // cluster is created at it, so the upgrade the row asks for is a change to make.
    let published = published_versions(&router, ENGINE).await;
    let newest = published
        .last()
        .expect("the engine publishes no release at all")
        .clone();
    let older = published[published.len() - 2].clone();

    for (index, row) in DEFERRAL_CASES.iter().enumerate() {
        let asked_for = row.value.map_or_else(|| newest.clone(), str::to_string);
        let cluster = format!("emu-deferral-{index}");
        available_cluster(
            &router,
            row.case,
            &cluster,
            &[("EngineVersion", older.clone())],
        )
        .await;
        // The value the cluster RUNS before the modification, as it reports it: what it must go
        // on reporting while the change is held.
        let before = optional_text(
            &describe_cluster(&router, row.case, &cluster).await,
            row.element,
        );

        // The modification that names no `ApplyImmediately` at all: "by default, this parameter
        // is disabled", so the change waits for the window exactly as a disabled one does.
        let answered = expect_ok(
            row.case,
            modify(&router, &cluster, &[(row.parameter, asked_for.clone())]).await,
        );
        let answered = the_cluster(row.case, &answered);
        let held = pending(&answered).unwrap_or_else(|| {
            panic!(
                "case {:?}: the acknowledgement must report the held change as pending, got \
                 {answered}",
                row.case
            )
        });
        let reported = optional_text(&held, row.element);
        assert_eq!(
            reported.as_deref(),
            Some(asked_for.as_str()),
            "case {:?}: expected <{}> {asked_for:?} under PendingModifiedValues, got \
             {reported:?} in {held}",
            row.case,
            row.element
        );

        // The cluster itself goes on running the value it had, and goes on reporting the held
        // change, however long the clock runs: no maintenance window of this cluster has come
        // round, so no settle applies it.
        let read = describe_cluster(&router, row.case, &cluster).await;
        let running = optional_text(&without_pending(&read), row.element);
        assert_eq!(
            running, before,
            "case {:?}: expected the cluster to go on running <{}> {before:?}, got {running:?}",
            row.case, row.element
        );
        let held = pending(&read).unwrap_or_else(|| {
            panic!(
                "case {:?}: the read must report the held change as pending, got {read}",
                row.case
            )
        });
        assert_eq!(
            optional_text(&held, row.element).as_deref(),
            Some(asked_for.as_str()),
            "case {:?}: the held change must still be pending on the read, got {held}",
            row.case
        );

        // A modification of ANOTHER setting, asked for immediately, leaves the held change
        // exactly where it was: it applies the modifications of THIS request, not what an
        // earlier one left for the window.
        expect_ok(
            row.case,
            modify(
                &router,
                &cluster,
                &[
                    ("CopyTagsToSnapshot", "true".to_string()),
                    ("ApplyImmediately", "true".to_string()),
                ],
            )
            .await,
        );
        let read = describe_cluster(&router, row.case, &cluster).await;
        let held = pending(&read).unwrap_or_else(|| {
            panic!(
                "case {:?}: an unrelated immediate change must leave the held change pending, \
                 got {read}",
                row.case
            )
        });
        assert_eq!(
            optional_text(&held, row.element).as_deref(),
            Some(asked_for.as_str()),
            "case {:?}: an unrelated immediate change must leave the held change pending, got \
             {held}",
            row.case
        );

        // And the same change asked for IMMEDIATELY applies it: the cluster runs the value from
        // then on and reports nothing pending for it.
        expect_ok(
            row.case,
            modify(
                &router,
                &cluster,
                &[
                    (row.parameter, asked_for.clone()),
                    ("ApplyImmediately", "true".to_string()),
                ],
            )
            .await,
        );
        cluster_available(&router, row.case, &cluster).await;
        let read = describe_cluster(&router, row.case, &cluster).await;
        let running = text(&read, row.element);
        assert_eq!(
            running, asked_for,
            "case {:?}: expected the applied <{}> {asked_for:?}, got {running:?} in {read}",
            row.case, row.element
        );
        let still_pending = pending(&read)
            .and_then(|held| optional_text(&held, row.element));
        assert!(
            still_pending.is_none(),
            "case {:?}: an applied change identifies no pending change, got {still_pending:?}",
            row.case
        );
    }
}

/// RULE: `ScalingConfiguration` is the capacity range of an Aurora Serverless v1 cluster, so a
/// request carrying one for a cluster in any other engine mode is refused and the cluster keeps no
/// capacity range; one request may both move a cluster into that mode and set its range.
#[tokio::test]
async fn a_scaling_configuration_is_refused_for_a_cluster_that_is_not_serverless_v1() {
    let router = emulator();
    let cluster = "emu-scaling-provisioned";
    available_cluster(&router, "a provisioned cluster", cluster, &[]).await;

    // The rows span the capacity members a request may carry, each on a cluster in the
    // `provisioned` engine mode — the mode a create that names none provisions.
    let rows: &[(&str, Vec<(&str, String)>)] = &[
        (
            "a capacity floor alone",
            vec![("ScalingConfiguration.MinCapacity", "2".to_string())],
        ),
        (
            "a whole capacity range",
            vec![
                ("ScalingConfiguration.MinCapacity", "2".to_string()),
                ("ScalingConfiguration.MaxCapacity", "8".to_string()),
            ],
        ),
        (
            "a range asked for as soon as possible",
            vec![
                ("ScalingConfiguration.MinCapacity", "2".to_string()),
                ("ScalingConfiguration.MaxCapacity", "8".to_string()),
                ("ApplyImmediately", "true".to_string()),
            ],
        ),
    ];
    for (case, settings) in rows {
        let refused = expect_error(
            case,
            modify(&router, cluster, settings).await,
            400,
            INVALID_PARAMETER_COMBINATION,
        );
        let message = text(&refused, "Message");
        assert_eq!(
            message,
            "You can only specify scaling configuration for an Aurora Serverless v1 cluster.",
            "case {case:?}: unexpected refusal sentence {message:?}"
        );
        // Nothing of the refused range is stored: the cluster reports no capacity range at all.
        let read = describe_cluster(&router, case, cluster).await;
        let stored = subtrees(&read, "ScalingConfigurationInfo");
        assert!(
            stored.is_empty(),
            "case {case:?}: a refused range must leave the cluster with none, got {stored:?}"
        );
    }

    // The same range IS accepted where the request moves the cluster into the serverless engine
    // mode, which is the mode such a range belongs to.
    expect_ok(
        "a range beside the move into the serverless mode",
        modify(
            &router,
            cluster,
            &[
                ("EngineMode", "serverless".to_string()),
                ("ScalingConfiguration.MinCapacity", "2".to_string()),
                ("ScalingConfiguration.MaxCapacity", "8".to_string()),
                ("ApplyImmediately", "true".to_string()),
            ],
        )
        .await,
    );
    cluster_available(&router, "the serverless cluster", cluster).await;
    let read = describe_cluster(&router, "the serverless cluster", cluster).await;
    let stored = subtrees(&read, "ScalingConfigurationInfo");
    assert!(
        !stored.is_empty(),
        "the accepted range must be reported by the cluster, got {read}"
    );
}

/// RULE: a modification to a network type the cluster's DB subnet group does not support is
/// refused with the modelled `NetworkTypeNotSupported`, naming the group, the type asked for and
/// the types the group does support — and the cluster keeps the network type it had.
#[tokio::test]
async fn a_network_type_the_db_subnet_group_does_not_support_is_refused() {
    let router = emulator();
    let cluster = "emu-network-type-cluster";
    available_cluster(&router, "a cluster on IPv4-only subnets", cluster, &[]).await;
    // The group the cluster is placed in, as the cluster itself reports it: the account's
    // default DB subnet group, whose subnets carry no IPv6 CIDR block.
    let read = describe_cluster(&router, "a cluster on IPv4-only subnets", cluster).await;
    let group = text(&read, "DBSubnetGroup");

    // The rows span the network types a request may ask for: the dual-stack type the group does
    // not support, in both spellings a published name is matched in, and the IPv4 type it does.
    for (case, network_type, supported) in [
        ("the dual-stack type", "DUAL", false),
        ("the same type in another case", "dual", false),
        ("the type the group does support", "IPV4", true),
    ] {
        let answered = modify(
            &router,
            cluster,
            &[
                ("NetworkType", network_type.to_string()),
                ("ApplyImmediately", "true".to_string()),
            ],
        )
        .await;
        if supported {
            expect_ok(case, answered);
            continue;
        }
        let refused = expect_error(case, answered, 400, NETWORK_TYPE_NOT_SUPPORTED);
        let message = text(&refused, "Message");
        let expected = format!(
            "The requested DB subnet group {group} isn't compatible with the modification to \
             {network_type} network type. The supported network types for the DB subnet group \
             are: [IPV4]."
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The refused modification wrote nothing: the cluster reports the type it had.
        let read = describe_cluster(&router, case, cluster).await;
        let reported = optional_text(&read, "NetworkType");
        assert_eq!(
            reported.as_deref(),
            Some("IPV4"),
            "case {case:?}: a refused modification must leave the network type where it was, got \
             {reported:?}"
        );
    }
}
