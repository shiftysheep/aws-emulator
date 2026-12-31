// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the engine version a DB CLUSTER's member instances report.
//!
//! The rule under test: a DB instance that belongs to a DB cluster runs the version its CLUSTER
//! runs. `CreateDBInstanceMessage$EngineVersion` is "the version number of the database engine to
//! use. This setting doesn't apply to Amazon Aurora DB instances. The version number of the
//! database engine the DB instance uses is managed by the DB cluster"
//! (`smithy_query(query="doc",shape="CreateDBInstanceMessage",member="EngineVersion")`), so a
//! member's `EngineVersion` is read off its cluster — at create, and after a `ModifyDBCluster`
//! that moves the cluster's version, which moves every member with it. An instance that belongs
//! to no such cluster reports the version of its own record.
//!
//! The rows span what the rule generalises over: the release the cluster was created at (an older
//! build of its line, and the one a create that names no version is provisioned at), and the
//! release an upgrade moves the cluster to. Every release is read from the catalogue
//! `DescribeDBEngineVersions` publishes rather than written here, and each one is asserted on the
//! create's own envelope AND on the read-back, so a value computed for one answer alone could not
//! pass.
//!
//! Every assertion reads the XML the emulator answered, through the one wire harness this test
//! target shares (`crate::db_instances`).

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_group_membership::published_versions;
use crate::db_clusters::the_cluster;
use crate::db_instances::{call, emulator, expect_ok, text, the_instance, wait_for_settle};
use crate::lifecycle_poll_loops::poll_until;

/// The engine the rows below run: an Aurora engine, whose members' settings the cluster manages.
const ENGINE: &str = "aurora-postgresql";

/// The instance class a member of such a cluster is created with.
const MEMBER_CLASS: &str = "db.r5.large";

/// `CreateDBCluster` for `identifier`, at `engine_version` where the row names one.
async fn create_cluster(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    engine_version: Option<&str>,
) -> String {
    let mut params: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", identifier.to_string()),
        ("Engine", ENGINE.to_string()),
        ("MasterUsername", "emuadmin".to_string()),
        ("MasterUserPassword", "emu-Secret-99".to_string()),
    ];
    if let Some(engine_version) = engine_version {
        params.push(("EngineVersion", engine_version.to_string()));
    }
    let body = expect_ok(case, call(router, "CreateDBCluster", &params).await);
    the_cluster(case, &body)
}

/// `CreateDBInstance` joining `cluster`, naming no engine version of its own — the version is the
/// cluster's.
async fn create_member(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    cluster: &str,
) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", identifier),
                ("Engine", ENGINE),
                ("DBInstanceClass", MEMBER_CLASS),
                ("DBClusterIdentifier", cluster),
            ],
        )
        .await,
    );
    the_instance(case, &body)
}

/// `DescribeDBInstances` for one instance, as the one `<DBInstance>` it reports.
async fn describe_instance(router: &MultiServiceRouter, case: &str, identifier: &str) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", identifier)],
        )
        .await,
    );
    the_instance(case, &body)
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

/// Wait until the DB cluster `identifier` reports `available` — only a transition this service's
/// clock owes can end the poll, which makes REPORTING calls alone.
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

/// Assert the engine version a member and its cluster report is ONE answer: the version the
/// cluster runs.
fn assert_one_version(case: &str, label: &str, cluster: &str, member: &str, expected: &str) {
    let case = format!("{case} ({label})");
    let reported = text(cluster, "EngineVersion");
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the cluster's <EngineVersion> {expected:?}, got {reported:?} in \
         {cluster}"
    );
    let reported = text(member, "EngineVersion");
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the member's <EngineVersion> {expected:?} — the version its \
         cluster runs — got {reported:?} in {member}"
    );
}

/// RULE: a member of a DB cluster reports the version its CLUSTER runs, whichever release the
/// cluster was created at, and keeps reporting it after the cluster is upgraded — the member's
/// own create names no version at all.
#[tokio::test]
async fn a_cluster_member_reports_the_engine_version_its_cluster_runs() {
    let router = emulator();
    // The releases the engine publishes, oldest first: the last two are builds of the same
    // major-version line, so the upgrade below moves the cluster inside its own line.
    let published = published_versions(&router, ENGINE).await;
    let newest = published
        .last()
        .expect("the engine publishes no release at all")
        .clone();
    let older = published[published.len() - 2].clone();
    assert_ne!(
        older, newest,
        "the engine must publish more than one release for this rule to be observable, got \
         {published:?}"
    );

    // The rows span the release the cluster was created at: an older build of its line, and the
    // one a create that names no version is provisioned at.
    let rows: &[(&str, Option<&str>, &str)] = &[
        (
            "a cluster created at an older build of its line",
            Some(older.as_str()),
            older.as_str(),
        ),
        (
            "a cluster created without any version at all",
            None,
            newest.as_str(),
        ),
    ];

    for (index, (case, created_at, expected)) in rows.iter().enumerate() {
        let cluster = format!("emu-member-version-cluster-{index}");
        let member = format!("emu-member-version-{index}");
        let created_cluster = create_cluster(&router, case, &cluster, *created_at).await;
        cluster_available(&router, case, &cluster).await;
        let created_member = create_member(&router, case, &member, &cluster).await;
        assert_one_version(case, "the creates", &created_cluster, &created_member, expected);

        // ROUND TRIP: the member's version is read off the stored cluster, so the describes
        // report the same one once the transitions the clock owes have come due.
        wait_for_settle();
        let read_cluster = describe_cluster(&router, case, &cluster).await;
        let read_member = describe_instance(&router, case, &member).await;
        assert_one_version(case, "the describes", &read_cluster, &read_member, expected);
    }
}

/// RULE, on the other half: an engine-version modification of the CLUSTER moves every member with
/// it, because the member reports the cluster's version rather than one of its own.
#[tokio::test]
async fn a_cluster_engine_version_upgrade_moves_every_member() {
    let router = emulator();
    let published = published_versions(&router, ENGINE).await;
    let newest = published
        .last()
        .expect("the engine publishes no release at all")
        .clone();
    let older = published[published.len() - 2].clone();

    let case = "two members of a cluster created at an older build";
    let cluster = "emu-member-upgrade-cluster";
    create_cluster(&router, case, cluster, Some(&older)).await;
    cluster_available(&router, case, cluster).await;
    let members = ["emu-member-upgrade-0", "emu-member-upgrade-1"];
    for member in members {
        create_member(&router, case, member, cluster).await;
    }
    wait_for_settle();
    for member in members {
        let read = describe_instance(&router, case, member).await;
        let reported = text(&read, "EngineVersion");
        assert_eq!(
            reported, older,
            "case {case:?}: expected {member} to start on {older:?}, got {reported:?}"
        );
    }

    // The upgrade, asked for as soon as possible so it is applied rather than held for the
    // cluster's maintenance window.
    expect_ok(
        case,
        call(
            &router,
            "ModifyDBCluster",
            &[
                ("DBClusterIdentifier", cluster),
                ("EngineVersion", newest.as_str()),
                ("ApplyImmediately", "true"),
            ],
        )
        .await,
    );
    wait_for_settle();
    let read_cluster = describe_cluster(&router, case, cluster).await;
    let reported = text(&read_cluster, "EngineVersion");
    assert_eq!(
        reported, newest,
        "case {case:?}: expected the upgraded cluster on {newest:?}, got {reported:?}"
    );
    for member in members {
        let read = describe_instance(&router, case, member).await;
        let reported = text(&read, "EngineVersion");
        assert_eq!(
            reported, newest,
            "case {case:?}: expected {member} to move to {newest:?} with its cluster, got \
             {reported:?}"
        );
    }
}
