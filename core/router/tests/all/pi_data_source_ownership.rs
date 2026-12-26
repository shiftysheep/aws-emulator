// SPDX-License-Identifier: CC0-1.0

//! Performance Insights and the database control planes that OWN its data sources, across
//! three services on the assembled emulator.
//!
//! RULE: a data source is the resource a database service minted, and what Performance
//! Insights answers about it is the projection of what THAT service persisted.
//!
//! * OWNERSHIP: an identifier a database service recorded as its own data source is served
//!   under that service's `ServiceType` and refused under the other with the modelled
//!   `InvalidArgumentException` (HTTP 400) whose message names the engine the resource runs;
//!   an identifier no database service recorded stays undecided and is served under either;
//!   and once the resource is deleted its owner stops claiming the id, so the refusal stops
//!   too. The identifier FORM decides nothing: both services mint `db-<TOKEN>` instance ids.
//! * FEATURES: each feature `GetResourceMetadata` reports is enabled where the setting it
//!   depends on is on, disabled where that setting is off, UNSUPPORTED where the owning
//!   service's own model has no such setting at all, and undetermined once no configuration
//!   is on record — and it tracks a LATER modification of the setting rather than being fixed
//!   at create time.
//!
//! Only the WHOLE router can see either half: the configuration and the resource id are
//! persisted by one crate and judged by another, and the `pi` crate's own suites can only seed
//! the shared data-source directory by hand, never prove the hand-off.
//!
//! The rows span what the rules generalise over: both OWNERS (Amazon RDS, whose create carries
//! `EnablePerformanceInsights` and `DatabaseInsightsMode`, and Amazon DocumentDB, whose model
//! has no `DatabaseInsightsMode` member at all, so the two features that depend on a setting it
//! cannot have are UNSUPPORTED rather than merely off), every state of the settings each owner
//! HAS (on in advanced mode, on in the default standard mode, off, and left out entirely), and
//! the whole lifecycle of the resource (created, modified, deleted). Both halves run through
//! the one set of call helpers this test target shares
//! ([`crate::rds_cluster_lifecycle_calls`] and
//! [`crate::pi_source_db_instance_reaches_available::pi`]) rather than a copy per suite.
//!
//! Sources: `smithy_query(query="doc", shape="FeatureMetadata", member="Status")` and
//! `smithy_query(query="doc", shape="ListAvailableResourceMetricsRequest",
//! member="MetricTypes")` on the pi model (the per-SQL metric types are documented for "All
//! engines except for Amazon DocumentDB"), and
//! `smithy_query(query="doc", shape="CreateDBInstanceMessage", member="DatabaseInsightsMode")`
//! on the rds model.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pi_performanceinsightsv20180227::state as pi_state;

use crate::pi_source_db_instance_reaches_available::pi;
use crate::query_wire::element;
use crate::rds_cluster_lifecycle_calls::{await_available_instance, build_router, query, served};

/// The awsQuery API version both database control planes below answer.
const API_VERSION: &str = "2014-10-31";

/// One call to the database control plane `signing_name` that must be served, answered with
/// its XML body.
async fn database(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, signing_name, API_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {signing_name} {action} must be served, got {status} with {body}"
    );
    body
}

/// The wire error code of an awsJson answer, without its namespace prefix.
fn error_code(body: &Value) -> String {
    let raw = body.get("__type").and_then(Value::as_str).unwrap_or_default();
    raw.rsplit(['#', ':']).next().unwrap_or(raw).to_string()
}

/// The error message of an awsJson answer.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `Status` of one feature in a `GetResourceMetadata` answer.
fn feature_status(body: &Value, feature: &str) -> String {
    body.get("Features")
        .and_then(|features| features.get(feature))
        .and_then(|metadata| metadata.get("Status"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `GetResourceMetadata` for `identifier` under `service_type`, answered with the HTTP status
/// and the parsed body.
async fn metadata(
    router: &MultiServiceRouter,
    service_type: &str,
    identifier: &str,
) -> (u16, Value) {
    pi(
        router,
        "GetResourceMetadata",
        json!({"ServiceType": service_type, "Identifier": identifier}),
    )
    .await
}

#[tokio::test]
async fn performance_insights_serves_a_data_source_only_under_the_service_that_owns_it() {
    let router = build_router();

    // 1. Amazon RDS mints a DB instance, which records its `DbiResourceId` as an RDS data
    //    source running the engine the create asked for.
    let case = "the RDS MySQL instance";
    let created = database(
        &router,
        case,
        "rds",
        "CreateDBInstance",
        &[
            ("DBInstanceIdentifier", "pi-owner-mysql"),
            ("Engine", "mysql"),
            ("DBInstanceClass", "db.t3.micro"),
            ("AllocatedStorage", "20"),
            ("EnablePerformanceInsights", "true"),
        ],
    )
    .await;
    let rds_instance = element(&created, "DbiResourceId");
    assert!(
        rds_instance.starts_with("db-"),
        "case {case}: expected a minted DbiResourceId, got {created}"
    );

    // 2. Amazon DocumentDB mints a cluster, recording its own resource id.
    let case = "the DocumentDB cluster";
    let created = database(
        &router,
        case,
        "docdb",
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", "pi-owner-docdb"),
            ("Engine", "docdb"),
            ("MasterUsername", "admin"),
            ("MasterUserPassword", "secret99"),
        ],
    )
    .await;
    let docdb_cluster = element(&created, "DbClusterResourceId");
    assert!(
        docdb_cluster.starts_with("cluster-"),
        "case {case}: expected a minted DbClusterResourceId, got {created}"
    );

    // Each row: the data source, the ServiceType that owns it, the engine the refusal must
    // name, and the ServiceType that does NOT own it.
    let owned: [(&str, &str, &str, &str, &str); 2] = [
        (
            "the RDS MySQL instance",
            rds_instance.as_str(),
            "RDS",
            "mysql",
            "DOCDB",
        ),
        (
            "the DocumentDB cluster",
            docdb_cluster.as_str(),
            "DOCDB",
            "docdb",
            "RDS",
        ),
    ];
    for (case, identifier, owner, engine, other) in owned {
        // Each operation that names a `(ServiceType, Identifier)` pair, with the members it
        // needs beyond the pair: the report listing, the metadata read, and the two CAPABILITY
        // catalogs — what a data source can be queried BY and FOR, both properties of the
        // engine behind it. `db.load` is the metric `ListAvailableResourceDimensions`
        // retrieves dimensions for and `os` the metric type documented for "All engines", so
        // no row is refused for its metric list under either service type.
        let operations: [(&str, Value); 4] = [
            ("ListPerformanceAnalysisReports", json!({})),
            ("GetResourceMetadata", json!({})),
            (
                "ListAvailableResourceDimensions",
                json!({"Metrics": ["db.load"]}),
            ),
            ("ListAvailableResourceMetrics", json!({"MetricTypes": ["os"]})),
        ];
        for (operation, extra) in operations {
            let input = |service_type: &str| {
                let mut input = json!({
                    "ServiceType": service_type,
                    "Identifier": identifier,
                });
                for (name, value) in extra.as_object().expect("an object of members") {
                    input[name] = value.clone();
                }
                input
            };
            // The owner serves it.
            let (status, answered) = pi(&router, operation, input(owner)).await;
            assert_eq!(
                status, 200,
                "case {case} under its owner {owner} / {operation}: expected 200, got {status} \
                 with {answered}"
            );

            // The other service type refuses it as the modelled argument error, naming the
            // engine the stored resource runs.
            let (status, refused) = pi(&router, operation, input(other)).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "InvalidArgumentException"),
                "case {case} under {other} / {operation}: expected the modelled 400, got {status} \
                 with {refused}"
            );
            assert!(
                error_message(&refused).contains(engine),
                "case {case} under {other} / {operation}: expected the refusal to name the engine \
                 {engine}, got {refused}"
            );
        }
    }

    // GetResourceMetadata echoes the identifier it was asked about.
    let (_, answered) = metadata(&router, "RDS", &rds_instance).await;
    assert_eq!(
        answered.get("Identifier").and_then(Value::as_str),
        Some(rds_instance.as_str()),
        "case the RDS instance's metadata: expected its identifier echoed, got {answered}"
    );

    // An identifier no database service minted here is UNDECIDED, so both service types still
    // serve it: a missing record is never a refusal.
    for service_type in ["RDS", "DOCDB"] {
        let (status, answered) = pi(
            &router,
            "ListPerformanceAnalysisReports",
            json!({
                "ServiceType": service_type,
                "Identifier": "db-ABCDEFGHIJKLMNOPQRSTU1VW2X",
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case an unrecorded identifier under {service_type}: expected 200, got {status} with \
             {answered}"
        );
    }

    // Deleting the instance ends RDS's claim on the id, so Performance Insights stops refusing
    // it under the other service type: the ownership answer tracks the resource rather than
    // being minted once and kept. The instance is deleted the way a client deletes one, after
    // the status the clock owes it is there.
    let case = "delete the RDS instance";
    await_available_instance(&router, case, "pi-owner-mysql").await;
    database(
        &router,
        case,
        "rds",
        "DeleteDBInstance",
        &[
            ("DBInstanceIdentifier", "pi-owner-mysql"),
            ("SkipFinalSnapshot", "true"),
        ],
    )
    .await;
    let (status, answered) = pi(
        &router,
        "ListPerformanceAnalysisReports",
        json!({"ServiceType": "DOCDB", "Identifier": rds_instance.as_str()}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the deleted instance's id under DOCDB: with no owner on record the pair is \
         undecided again, expected 200, got {status} with {answered}"
    );

    // The DocumentDB cluster is untouched by all of that: still owned, still refused under RDS.
    let (status, refused) = metadata(&router, "RDS", &docdb_cluster).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "InvalidArgumentException"),
        "case the DocumentDB cluster under RDS after the RDS delete: expected the modelled 400, \
         got {status} with {refused}"
    );
}

/// One data source a row provisions, and the feature statuses Performance Insights must then
/// report for it.
struct Row {
    case: &'static str,
    /// The database control plane that owns it, and the `ServiceType` that names it.
    owner: &'static str,
    service_type: &'static str,
    /// The DB cluster the instance belongs to, for an owner whose instances are cluster
    /// members (Amazon DocumentDB), and `None` for a standalone instance.
    cluster: Option<&'static str>,
    instance: &'static str,
    /// The instance class the owner's create takes.
    class: &'static str,
    /// The monitoring members the create carries beyond the identity ones.
    create_params: &'static [(&'static str, &'static str)],
    /// The expected status of `DATABASE_INSIGHTS_ADVANCED_MODE`,
    /// `PERFORMANCE_ANALYSIS_REPORTS` and `SQL_LEVEL_STATISTICS`, in the order
    /// `REPORTED_FEATURES` lists them.
    expected: [&'static str; 3],
    /// The `ServiceType` that does NOT own the row's data source, where the row asserts that
    /// the same id names no data source under it.
    refused_under: Option<&'static str>,
}

/// The rows differ along the OWNER and the monitoring configuration that owner persists:
/// Amazon RDS with Performance Insights on in advanced mode, on in the default standard mode
/// and not enabled at all, and Amazon DocumentDB — which has no `DatabaseInsightsMode` member —
/// with Performance Insights on, off, and left to its own default.
const FEATURE_CASES: &[Row] = &[
    Row {
        case: "an RDS instance in advanced database-insights mode",
        owner: "rds",
        service_type: "RDS",
        cluster: None,
        instance: "pi-features-advanced",
        class: "db.t3.medium",
        create_params: &[
            ("Engine", "mysql"),
            ("AllocatedStorage", "20"),
            ("EnablePerformanceInsights", "true"),
            ("DatabaseInsightsMode", "advanced"),
            ("PerformanceInsightsRetentionPeriod", "465"),
        ],
        expected: [
            pi_state::FEATURE_ENABLED,
            pi_state::FEATURE_ENABLED,
            pi_state::FEATURE_ENABLED,
        ],
        refused_under: None,
    },
    Row {
        case: "an RDS instance with Performance Insights on in the default standard mode",
        owner: "rds",
        service_type: "RDS",
        cluster: None,
        instance: "pi-features-standard",
        class: "db.t3.medium",
        create_params: &[
            ("Engine", "mysql"),
            ("AllocatedStorage", "20"),
            ("EnablePerformanceInsights", "true"),
        ],
        expected: [
            pi_state::FEATURE_DISABLED,
            pi_state::FEATURE_ENABLED,
            pi_state::FEATURE_DISABLED,
        ],
        refused_under: None,
    },
    Row {
        case: "an RDS instance created without Performance Insights",
        owner: "rds",
        service_type: "RDS",
        cluster: None,
        instance: "pi-features-off",
        class: "db.t3.medium",
        create_params: &[("Engine", "mysql"), ("AllocatedStorage", "20")],
        expected: [
            pi_state::FEATURE_DISABLED,
            pi_state::FEATURE_DISABLED,
            pi_state::FEATURE_DISABLED,
        ],
        refused_under: None,
    },
    Row {
        case: "a DocumentDB instance with Performance Insights on",
        owner: "docdb",
        service_type: "DOCDB",
        cluster: Some("pi-docdb-features-on"),
        instance: "pi-docdb-instance-on",
        class: "db.r5.large",
        create_params: &[("Engine", "docdb"), ("EnablePerformanceInsights", "true")],
        expected: [
            pi_state::FEATURE_UNSUPPORTED,
            pi_state::FEATURE_ENABLED,
            pi_state::FEATURE_UNSUPPORTED,
        ],
        refused_under: Some("RDS"),
    },
    Row {
        case: "a DocumentDB instance with Performance Insights off",
        owner: "docdb",
        service_type: "DOCDB",
        cluster: Some("pi-docdb-features-off"),
        instance: "pi-docdb-instance-off",
        class: "db.r5.large",
        create_params: &[("Engine", "docdb"), ("EnablePerformanceInsights", "false")],
        expected: [
            pi_state::FEATURE_UNSUPPORTED,
            pi_state::FEATURE_DISABLED,
            pi_state::FEATURE_UNSUPPORTED,
        ],
        refused_under: Some("RDS"),
    },
    Row {
        case: "a DocumentDB instance leaving Performance Insights to the default",
        owner: "docdb",
        service_type: "DOCDB",
        cluster: Some("pi-docdb-features-default"),
        instance: "pi-docdb-instance-default",
        class: "db.r5.large",
        create_params: &[("Engine", "docdb")],
        expected: [
            pi_state::FEATURE_UNSUPPORTED,
            pi_state::FEATURE_DISABLED,
            pi_state::FEATURE_UNSUPPORTED,
        ],
        refused_under: Some("RDS"),
    },
];

#[tokio::test]
async fn performance_insights_reports_the_features_each_owner_persisted() {
    let router = build_router();
    // The `DbiResourceId` each row's instance was minted with, by row.
    let mut minted: Vec<String> = Vec::new();

    for row in FEATURE_CASES {
        let case = row.case;
        if let Some(cluster) = row.cluster {
            database(
                &router,
                case,
                row.owner,
                "CreateDBCluster",
                &[
                    ("DBClusterIdentifier", cluster),
                    ("Engine", "docdb"),
                    ("MasterUsername", "admin"),
                    ("MasterUserPassword", "secret99"),
                ],
            )
            .await;
        }
        let mut params: Vec<(&str, &str)> = vec![
            ("DBInstanceIdentifier", row.instance),
            ("DBInstanceClass", row.class),
        ];
        if let Some(cluster) = row.cluster {
            params.push(("DBClusterIdentifier", cluster));
        }
        params.extend_from_slice(row.create_params);
        let created = database(&router, case, row.owner, "CreateDBInstance", &params).await;
        let dbi_resource_id = element(&created, "DbiResourceId");
        assert!(
            dbi_resource_id.starts_with("db-"),
            "case {case}: expected a minted DbiResourceId, got {created}"
        );
        minted.push(dbi_resource_id.clone());

        // The data source is served under the ServiceType of the service that owns it, it
        // answers about the id it was asked about, and every feature's status is the
        // projection of what that service recorded.
        let (status, answered) = metadata(&router, row.service_type, &dbi_resource_id).await;
        assert_eq!(
            status, 200,
            "case {case}: expected 200 from GetResourceMetadata, got {status} with {answered}"
        );
        assert_eq!(
            answered.get("Identifier").and_then(Value::as_str),
            Some(dbi_resource_id.as_str()),
            "case {case}: expected the addressed Identifier echoed, got {answered}"
        );
        for (feature, expected) in pi_state::REPORTED_FEATURES.iter().zip(row.expected) {
            let actual = feature_status(&answered, feature);
            assert_eq!(
                actual, expected,
                "case {case} / {feature}: expected {expected}, got {actual:?} in {answered}"
            );
        }

        // The SAME id under a service type that does not own it names no data source at all,
        // so no feature is reported for it.
        if let Some(other) = row.refused_under {
            let (status, refused) = metadata(&router, other, &dbi_resource_id).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "InvalidArgumentException"),
                "case {case} under {other}: expected the modelled argument refusal, got {status} \
                 with {refused}"
            );
        }
    }

    // A later modification of the setting moves the status: the instance created in standard
    // mode is moved to advanced mode, and the SAME read reports per-SQL statistics on. A
    // modification is refused while the instance is still `creating`, so the wait a client
    // performs comes first.
    let case = "the modify to advanced mode";
    await_available_instance(&router, case, "pi-features-standard").await;
    served(
        &router,
        case,
        "ModifyDBInstance",
        &[
            ("DBInstanceIdentifier", "pi-features-standard"),
            ("DatabaseInsightsMode", "advanced"),
            ("EnablePerformanceInsights", "true"),
            ("PerformanceInsightsRetentionPeriod", "465"),
        ],
    )
    .await;
    let (status, answered) = metadata(&router, "RDS", &minted[1]).await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200, got {status} with {answered}"
    );
    assert_eq!(
        feature_status(&answered, pi_state::FEATURE_SQL_LEVEL_STATISTICS),
        pi_state::FEATURE_ENABLED,
        "case {case}: expected the per-SQL statistics feature enabled, got {answered}"
    );

    // Deleting the instance ends the owner's record of it, so the feature statuses become
    // UNDECIDED again rather than staying at the values of a resource that no longer exists.
    let case = "delete the advanced-mode instance";
    await_available_instance(&router, case, "pi-features-advanced").await;
    served(
        &router,
        case,
        "DeleteDBInstance",
        &[
            ("DBInstanceIdentifier", "pi-features-advanced"),
            ("SkipFinalSnapshot", "true"),
        ],
    )
    .await;
    let (status, answered) = metadata(&router, "RDS", &minted[0]).await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200, got {status} with {answered}"
    );
    assert_eq!(
        feature_status(&answered, pi_state::FEATURE_SQL_LEVEL_STATISTICS),
        pi_state::FEATURE_UNKNOWN,
        "case {case}: with no configuration on record the status could not be determined, got \
         {answered}"
    );
}
