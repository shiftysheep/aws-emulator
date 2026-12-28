// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Enhanced Monitoring members of the `DBCluster` envelope.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope
//! the router keys on, so each assertion reads the XML the emulator itself produced.
//!
//! The rule under test: an optional `DBCluster` member the model gives no default is
//! reported only once a request has configured it, so a cluster whose requests never named
//! `MonitoringInterval` reports NO `MonitoringInterval` and no `MonitoringRoleArn` at all —
//! a zero nothing asked for could not be told apart from a collection configured to run
//! every zero seconds — while a cluster whose request DID name the interval reports the
//! value it named, the `0` that turns the collection off included.
//!
//! The table spans what the rule generalises over: both cluster TYPES `CreateDBCluster`
//! documents (Aurora DB clusters and Multi-AZ DB clusters), three engines across two
//! families, a create that names nothing beyond the required members, one that configures
//! Aurora Serverless v2 capacity and no monitoring at all, and creates naming the interval
//! at each end of the list the member publishes plus one in the middle. The second suite
//! drives the same rule through `ModifyDBCluster`: a modification of other settings leaves
//! an unconfigured cluster unconfigured, and one that names the interval makes the member
//! appear from then on.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state::MONITORING_INTERVALS;

use crate::db_clusters::{describe_one, the_cluster};
use crate::db_instances::{call, emulator, expect_ok, optional_text};
use crate::lifecycle_poll_loops::poll_until;

/// One row of the create table.
struct MonitoringCase {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// The parameters this row adds beyond `DBClusterIdentifier` and `Engine`.
    extra: &'static [(&'static str, &'static str)],
    /// The `MonitoringInterval` the envelope must carry, or `None` for a cluster whose
    /// request configured no Enhanced Monitoring interval at all, which reports none.
    interval: Option<&'static str>,
}

/// The settings a Multi-AZ DB cluster is required to carry, so a row of that cluster type
/// is created rather than refused.
const MULTI_AZ_SETTINGS: [(&str, &str); 4] = [
    ("AllocatedStorage", "100"),
    ("DBClusterInstanceClass", "db.m6gd.xlarge"),
    ("StorageType", "io1"),
    ("Iops", "1000"),
];

/// The clusters the reporting rule is asserted over.
const MONITORING_CASES: &[MonitoringCase] = &[
    MonitoringCase {
        case: "aurora-postgresql, nothing beyond the two required members",
        identifier: "emu-monitoring-cluster-pg",
        engine: "aurora-postgresql",
        extra: &[],
        interval: None,
    },
    MonitoringCase {
        case: "aurora-mysql, nothing beyond the two required members",
        identifier: "emu-monitoring-cluster-mysql",
        engine: "aurora-mysql",
        extra: &[],
        interval: None,
    },
    MonitoringCase {
        case: "aurora-postgresql with Serverless v2 capacity and no monitoring setting",
        identifier: "emu-monitoring-cluster-serverless",
        engine: "aurora-postgresql",
        extra: &[
            ("ServerlessV2ScalingConfiguration.MinCapacity", "0.5"),
            ("ServerlessV2ScalingConfiguration.MaxCapacity", "1.0"),
        ],
        interval: None,
    },
    MonitoringCase {
        case: "aurora-postgresql with the collection turned explicitly off",
        identifier: "emu-monitoring-cluster-off",
        engine: "aurora-postgresql",
        // "To turn off collecting Enhanced Monitoring metrics, specify 0": a declared 0 is
        // a setting the request made, so the member carries it.
        extra: &[("MonitoringInterval", "0")],
        interval: Some("0"),
    },
    MonitoringCase {
        case: "aurora-mysql collecting at the longest published interval",
        identifier: "emu-monitoring-cluster-60",
        engine: "aurora-mysql",
        extra: &[("MonitoringInterval", "60")],
        interval: Some("60"),
    },
    MonitoringCase {
        case: "aurora-postgresql collecting at the shortest published interval",
        identifier: "emu-monitoring-cluster-1",
        engine: "aurora-postgresql",
        extra: &[("MonitoringInterval", "1")],
        interval: Some("1"),
    },
    MonitoringCase {
        case: "a Multi-AZ DB cluster with no monitoring setting",
        identifier: "emu-monitoring-cluster-multiaz",
        engine: "postgres",
        extra: &MULTI_AZ_SETTINGS,
        interval: None,
    },
    MonitoringCase {
        case: "a Multi-AZ DB cluster collecting at an interval in the middle of the list",
        identifier: "emu-monitoring-cluster-multiaz-15",
        engine: "postgres",
        extra: &[
            ("AllocatedStorage", "100"),
            ("DBClusterInstanceClass", "db.m6gd.xlarge"),
            ("StorageType", "io1"),
            ("Iops", "1000"),
            ("MonitoringInterval", "15"),
        ],
        interval: Some("15"),
    },
];

/// `CreateDBCluster` for one row of the table.
async fn create_cluster(
    router: &MultiServiceRouter,
    identifier: &str,
    engine: &str,
    extra: &[(&str, &str)],
) -> (u16, String) {
    let mut request: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", identifier.to_string()),
        ("Engine", engine.to_string()),
    ];
    request.extend(
        extra
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    call(router, "CreateDBCluster", &request).await
}

/// Assert the Enhanced Monitoring members of one cluster envelope: the interval the row
/// states, and no monitoring role, which no row in this suite names.
fn assert_reported(case: &str, label: &str, cluster: &str, interval: Option<&str>) {
    let case = format!("{case} ({label})");
    for (member, expected) in [
        ("MonitoringInterval", interval),
        ("MonitoringRoleArn", None),
    ] {
        let actual = optional_text(cluster, member);
        assert_eq!(
            actual.as_deref(),
            expected,
            "case {case:?}: expected <{member}> {expected:?}, got {actual:?} in {cluster}"
        );
    }
}

#[tokio::test]
async fn a_cluster_reports_the_monitoring_interval_its_request_configured() {
    let router = emulator();

    for row in MONITORING_CASES {
        // Every interval a row names is one the member publishes, so no row is refused for
        // the value itself.
        if let Some(interval) = row.interval {
            let seconds: i32 = interval.parse().expect("the row states a whole interval");
            assert!(
                MONITORING_INTERVALS.contains(&seconds),
                "case {:?}: expected the row to name a published interval, got {interval:?}",
                row.case
            );
        }

        let created = the_cluster(
            row.case,
            &expect_ok(
                row.case,
                create_cluster(&router, row.identifier, row.engine, row.extra).await,
            ),
        );
        assert_reported(row.case, "CreateDBCluster", &created, row.interval);

        // One serializer, one envelope: the read reports exactly what the create did.
        let read = describe_one(&router, row.case, row.identifier).await;
        assert_reported(row.case, "DescribeDBClusters", &read, row.interval);
    }
}

/// `ModifyDBCluster` with the parameters of one step, answered as the one `<DBCluster>` it
/// reports. The cluster is polled to `available` first, because a modification "can't be
/// performed while the cluster is in this state" otherwise.
async fn modify(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    settings: &[(&str, &str)],
) -> String {
    poll_until(
        case,
        "the cluster reaching available",
        || async {
            call(
                router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", identifier)],
            )
            .await
        },
        |status, body| {
            status == 200
                && optional_text(&the_cluster(case, body), "Status").as_deref() == Some("available")
        },
    )
    .await;

    let mut request: Vec<(&str, String)> = vec![("DBClusterIdentifier", identifier.to_string())];
    request.extend(
        settings
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    the_cluster(
        case,
        &expect_ok(case, call(router, "ModifyDBCluster", &request).await),
    )
}

#[tokio::test]
async fn a_modification_reports_the_monitoring_interval_only_once_it_names_one() {
    let router = emulator();
    let identifier = "emu-monitoring-cluster-modified";
    let created = the_cluster(
        "modified",
        &expect_ok(
            "modified",
            create_cluster(&router, identifier, "aurora-postgresql", &[]).await,
        ),
    );
    assert_reported("modified", "CreateDBCluster", &created, None);

    // A modification of ANOTHER setting configures no Enhanced Monitoring, so the cluster
    // still reports none.
    let case = "a modification naming another setting";
    let other = modify(
        &router,
        case,
        identifier,
        &[("PreferredBackupWindow", "03:00-03:30")],
    )
    .await;
    assert_reported(case, "ModifyDBCluster", &other, None);
    assert_reported(
        case,
        "DescribeDBClusters",
        &describe_one(&router, case, identifier).await,
        None,
    );

    // Naming the interval makes the member appear where it was absent, and a later
    // modification turning the collection off reports the 0 it now carries rather than
    // removing the member again.
    for (case, named) in [
        ("collection turned on by a modification", "30"),
        ("collection turned off by a modification", "0"),
    ] {
        let modified = modify(&router, case, identifier, &[("MonitoringInterval", named)]).await;
        assert_reported(case, "ModifyDBCluster", &modified, Some(named));
        assert_reported(
            case,
            "DescribeDBClusters",
            &describe_one(&router, case, identifier).await,
            Some(named),
        );
    }
}
