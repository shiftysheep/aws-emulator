// SPDX-License-Identifier: CC0-1.0

//! `RDSDBRecommendation$promotionTier` over the account's OWN Amazon RDS inventory, end to end.
//!
//! "The promotion tier for the Aurora instance" is the order a DB CLUSTER promotes its members
//! in, so the rule this suite asserts is that an analysed database reports the promotion tier
//! the Amazon RDS inventory holds for the DB instance behind it — for exactly the instances
//! that order applies to, the members of a DB cluster — and reports none for an instance that
//! belongs to no cluster, whatever that instance's record happens to store.
//!
//! The table below drives that rule over the tiers a create may name
//! (`smithy_query(query="doc", shape="com.amazonaws.rds#CreateDBInstanceMessage",
//! member="PromotionTier")`: "Default: `1`", "Valid Values: `0 - 15`") plus an instance that
//! joins no cluster, and reads the result on BOTH surfaces that serve an analysed database's
//! configuration: the recommendation reader and the exported `PromotionTier` column.
//!
//! Every call goes through the front door a client uses — the Compute Optimizer calls as
//! awsJson `POST /`, the Amazon RDS calls as the `awsQuery` form posts an SDK sends, the export
//! downloaded over Amazon S3's own `GetObject` — so a value that is not computed from the
//! persisted inventory fails here.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_rds_amazonrdsv19::state::DEFAULT_PROMOTION_TIER;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, call_rds, cell, create_bucket, element, emulator_with_analysed_databases,
    exported_recommendation_rows, make_analysis_due, opt_in, seed_cloudwatch_series, ACCOUNT,
    REGION,
};

/// The Aurora DB cluster every member below joins, and the engine it and its members run.
const CLUSTER: &str = "orders-cluster";
/// See [`CLUSTER`].
const CLUSTER_ENGINE: &str = "aurora-mysql";

/// The master credential an Aurora `CreateDBCluster` carries; the members inherit it, so no
/// member create names one of its own.
const MASTER_USER: &str = "emuadmin";
/// See [`MASTER_USER`].
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// The class every database below runs on — a class the Amazon RDS option report publishes for
/// a cluster member and for a provisioned instance alike, so each of them reaches a finding.
const DB_INSTANCE_CLASS: &str = "db.r6g.2xlarge";

/// The CloudWatch namespace Amazon RDS publishes a DB instance's utilization in, and the
/// dimension one instance's series is identified by.
const RDS_NAMESPACE: &str = "AWS/RDS";
/// See [`RDS_NAMESPACE`].
const DB_INSTANCE_DIMENSION: &str = "DBInstanceIdentifier";

/// The peak `CPUUtilization` published for every database here: the analysis needs an observed
/// CPU series to reach a finding at all, and which finding it reaches is not what this suite is
/// about.
const CPU_PEAK: f64 = 17.5;

/// How long each poll below waits before looking again, and how many times it looks: the
/// condition is the status Amazon RDS reports, never a span of the clock, and the deadline is
/// generous enough that a loaded host still reaches it.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLLS: usize = 400;

/// One DB instance ARN as Amazon RDS mints it:
/// `arn:aws:rds:{region}:{accountId}:db:{resourceName}`.
fn db_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{identifier}")
}

/// One row of the table: a DB instance of the account's inventory and the promotion tier the
/// analysis must report for it.
struct Case {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// The DB instance's identifier.
    identifier: &'static str,
    /// The engine it runs, which decides whether it belongs to a cluster at all.
    engine: &'static str,
    /// The DB cluster it joins, or `None` for an instance that joins none.
    cluster: Option<&'static str>,
    /// The `PromotionTier` its create names, or `None` to leave it to the documented default.
    requested_tier: Option<i32>,
    /// The `promotionTier` the recommendation must report, or `None` where it must report
    /// none.
    expected_tier: Option<i32>,
}

/// The table: the tiers a cluster member's create may name — the documented default, both
/// published bounds and a tier between them — and an instance that joins no cluster, whose
/// create names a tier all the same.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a cluster member created without a tier reports the documented default",
            identifier: "orders-writer",
            engine: CLUSTER_ENGINE,
            cluster: Some(CLUSTER),
            requested_tier: None,
            expected_tier: Some(DEFAULT_PROMOTION_TIER),
        },
        Case {
            case: "a cluster member in the first published tier",
            identifier: "orders-reader-first",
            engine: CLUSTER_ENGINE,
            cluster: Some(CLUSTER),
            requested_tier: Some(0),
            expected_tier: Some(0),
        },
        Case {
            case: "a cluster member in a tier between the published bounds",
            identifier: "orders-reader-middle",
            engine: CLUSTER_ENGINE,
            cluster: Some(CLUSTER),
            requested_tier: Some(7),
            expected_tier: Some(7),
        },
        Case {
            case: "a cluster member in the last published tier",
            identifier: "orders-reader-last",
            engine: CLUSTER_ENGINE,
            cluster: Some(CLUSTER),
            requested_tier: Some(15),
            expected_tier: Some(15),
        },
        Case {
            case: "an instance that joins no cluster has no tier to be promoted within, \
                   whatever its create named",
            identifier: "reports-standalone",
            engine: "postgres",
            cluster: None,
            requested_tier: Some(9),
            expected_tier: None,
        },
    ]
}

/// Create the Aurora DB cluster the members below join.
async fn create_cluster(router: &MultiServiceRouter) {
    let (status, body) = call_rds(
        router,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", CLUSTER.to_string()),
            ("Engine", CLUSTER_ENGINE.to_string()),
            ("MasterUsername", MASTER_USER.to_string()),
            ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "creating {CLUSTER}: expected 200, got {status}: {body}"
    );
}

/// Create one row's DB instance over Amazon RDS's own wire.
async fn create_db_instance(router: &MultiServiceRouter, case: &Case) {
    let mut params = vec![
        ("DBInstanceIdentifier", case.identifier.to_string()),
        ("Engine", case.engine.to_string()),
        ("DBInstanceClass", DB_INSTANCE_CLASS.to_string()),
    ];
    if let Some(cluster) = case.cluster {
        params.push(("DBClusterIdentifier", cluster.to_string()));
    } else {
        // An instance that owns its storage is created with some: a cluster member's storage
        // is the cluster's, so its create names none.
        params.push(("AllocatedStorage", "100".to_string()));
    }
    if let Some(tier) = case.requested_tier {
        params.push(("PromotionTier", tier.to_string()));
    }
    let (status, body) = call_rds(router, "CreateDBInstance", &params).await;
    assert_eq!(
        status, 200,
        "case {:?}: creating {}: expected 200, got {status}: {body}",
        case.case, case.identifier
    );
}

/// Poll Amazon RDS's own `DescribeDBInstances` until it reports the instance `available` — the
/// status the Compute Optimizer analysis reads, settled by Amazon RDS's clock on its own next
/// call. Answers the `PromotionTier` that service reports for it.
async fn await_available(router: &MultiServiceRouter, case: &Case) -> String {
    let params = [("DBInstanceIdentifier", case.identifier.to_string())];
    let mut last = String::new();
    for _ in 0..POLLS {
        let (status, body) = call_rds(router, "DescribeDBInstances", &params).await;
        assert_eq!(
            status, 200,
            "case {:?}: describing {}: expected 200, got {status}: {body}",
            case.case, case.identifier
        );
        if element(&body, "DBInstanceStatus") == "available" {
            return element(&body, "PromotionTier");
        }
        last = body;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {:?}: {} never reached available, last report {last}",
        case.case, case.identifier
    )
}

/// Publish the CPU series the analysis needs for one database, one hour ago — inside the
/// look-back window every read below analyses.
fn publish_cpu(engine: &Arc<engine::InMemoryEngine>, identifier: &str) {
    let at = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs()
        - 3_600.0;
    seed_cloudwatch_series(
        engine,
        RDS_NAMESPACE,
        "CPUUtilization",
        &[(DB_INSTANCE_DIMENSION, identifier)],
        Some("Percent"),
        at,
        &[CPU_PEAK / 2.0, CPU_PEAK],
    );
}

/// Every reported recommendation by the `resourceArn` it names.
fn reported_by_arn(body: &Value) -> BTreeMap<String, Value> {
    body["rdsDBRecommendations"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a list of rdsDBRecommendations, got {body}"))
        .iter()
        .map(|recommendation| {
            (
                recommendation["resourceArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                recommendation.clone(),
            )
        })
        .collect()
}

/// The promotion tier an analysed database reports is the one the Amazon RDS inventory holds
/// for the DB instance behind it: the tier its create named or the documented default for a
/// member of a DB cluster, and none at all for an instance that belongs to no cluster — on the
/// recommendation reader and in the exported column alike.
#[tokio::test]
async fn an_analysed_database_reports_the_promotion_tier_its_db_instance_holds() {
    let bucket = "compute-optimizer-promotion-tier";
    let (router, engine) = emulator_with_analysed_databases();
    create_bucket(&router, bucket).await;
    create_cluster(&router).await;
    let cases = cases();
    for case in &cases {
        create_db_instance(&router, case).await;
        publish_cpu(&engine, case.identifier);
    }
    opt_in(&router).await;
    make_analysis_due(&engine);
    // A member joins a cluster that is already there, so each of them is up one span after its
    // cluster: the poll waits for the status rather than for the spans.
    let mut reported_by_rds: BTreeMap<&str, String> = BTreeMap::new();
    for case in &cases {
        reported_by_rds.insert(case.identifier, await_available(&router, case).await);
    }

    let (status, body) = call(&router, "GetRDSDatabaseRecommendations", json!({})).await;
    assert_eq!(
        status, 200,
        "reading the analysed databases: expected 200, got {status}: {body}"
    );
    let reported = reported_by_arn(&body);

    let rows = exported_recommendation_rows(
        &router,
        "the exported promotion tier",
        "ExportRDSDatabaseRecommendations",
        bucket,
        &["ResourceArn", "DBClusterIdentifier", "PromotionTier"],
    )
    .await;
    let header = rows.first().cloned().unwrap_or_default();
    let exported: BTreeMap<String, Vec<String>> = rows
        .get(1..)
        .unwrap_or_default()
        .iter()
        .map(|row| (cell(&header, row, "ResourceArn").to_string(), row.clone()))
        .collect();

    for case in &cases {
        let arn = db_arn(case.identifier);
        let recommendation = reported.get(&arn).unwrap_or_else(|| {
            panic!(
                "case {:?}: a recommendation for {arn}, got {body}",
                case.case
            )
        });
        // What Amazon RDS itself reports for the instance, which is what the analysis has to
        // agree with: that service reports no `PromotionTier` element for an instance no
        // cluster promotes.
        let rds_tier = reported_by_rds
            .get(case.identifier)
            .cloned()
            .unwrap_or_default();
        let expected_rds_tier = case
            .expected_tier
            .map(|tier| tier.to_string())
            .unwrap_or_default();
        assert_eq!(
            rds_tier, expected_rds_tier,
            "case {:?}: Amazon RDS holds the tier the analysis must report, got {rds_tier:?}",
            case.case
        );
        assert_eq!(
            recommendation["promotionTier"].as_i64(),
            case.expected_tier.map(i64::from),
            "case {:?}: the promotion tier the inventory holds for {}, got {recommendation}",
            case.case,
            case.identifier
        );
        assert_eq!(
            recommendation["dbClusterIdentifier"].as_str(),
            case.cluster,
            "case {:?}: the cluster the instance belongs to, got {recommendation}",
            case.case
        );

        let row = exported.get(&arn).unwrap_or_else(|| {
            panic!(
                "case {:?}: an exported row for {arn}, got {:?}",
                case.case, exported
            )
        });
        assert_eq!(
            cell(&header, row, "PromotionTier"),
            expected_rds_tier,
            "case {:?}: the exported column carries the tier the reader reports, got {row:?}",
            case.case
        );
        assert_eq!(
            cell(&header, row, "DBClusterIdentifier"),
            case.cluster.unwrap_or_default(),
            "case {:?}: the exported cluster is the one the reader reports, got {row:?}",
            case.case
        );
    }
}
