// SPDX-License-Identifier: CC0-1.0

//! What a read of a query execution reports FOLLOWS WHERE ITS RESULTS ARE HELD.
//!
//! THE RULE UNDER TEST: an execution whose results Athena keeps in its OWN storage
//! (`ManagedQueryResultsConfiguration$Enabled`: "allows you to store query results in Athena
//! owned storage", which a workgroup on the DuckDB engine line also serves its results through)
//! is reported through the managed-results view: it names the priority the query was scheduled
//! at, and its engine version carries the two modelled members alone — the engine FAMILY is
//! reported of a workgroup's engine-version configuration and of the offers
//! `ListEngineVersions` publishes, not of a run. Result reuse follows the ENGINE instead:
//! Athena's own SQL line reports the reuse policy every query ran under
//! (`QueryExecution$ResultReuseConfiguration`, "the query result reuse behavior that was used
//! for the query") and the reuse verdict beside it
//! (`QueryExecutionStatistics$ResultReuseInformation`), wherever those results are held, while
//! a query on the DuckDB engine line reports neither unless the submission actually asked for
//! reuse, both members being optional with no default. An execution that wrote its results to
//! the location a caller named also reports the engine family of the version it ran on, and
//! names no priority.
//!
//! The rows differ along what the rule generalises over: how the results are held (the DuckDB
//! engine line, a workgroup that enabled Athena-owned storage on Athena's SQL line, and a
//! workgroup that named an output location), and whether the submission asked for result reuse
//! — so what decides the member set is seen to be the storage, the engine and the submission
//! rather than the workgroup's name, the statement or the engine version's spelling.
//!
//! Every call goes over this service's own wire through the same router the emulator boots.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    DEFAULT_EFFECTIVE_ENGINE_VERSION, DUCKDB_ENGINE_VERSION, ENGINE_CATEGORY_PRESTO,
    ENGINE_CATEGORY_SPARK_SQL, QUERY_PRIORITY_RUN_NOW, QUERY_STATE_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, router, settled};

/// The statement every row submits: one whose answer needs no stored data, so what a row turns
/// on is the workgroup it ran in and the reuse its submission asked for.
const STATEMENT: &str = "SELECT CAST(7 AS INTEGER) AS whole";

/// The location the rows that write their results to a caller's bucket name; the bucket is one
/// the harness holds for every suite.
const OUTPUT_LOCATION: &str = "s3://athena-results/managed-member-set/";

/// One row: a workgroup, what its submission asks for, and the member set the read must report.
struct Row {
    /// What the row is.
    case: &'static str,
    /// The workgroup it creates, which is also its name.
    work_group: &'static str,
    /// The `SelectedEngineVersion` that workgroup is created with.
    selected: &'static str,
    /// Whether the workgroup enables Athena-owned storage explicitly.
    managed_results: bool,
    /// The output location the workgroup names, if any.
    output_location: Option<&'static str>,
    /// The `ResultReuseConfiguration` the submission carries, if any.
    reuse: Option<Value>,
    /// The `Priority` the read must report, or `None` where it must report none.
    priority: Option<&'static str>,
    /// The `EngineVersion.Category` the read must report, or `None` where it must report none.
    category: Option<&'static str>,
    /// Whether the read must report the reuse policy and the reuse verdict at all.
    reuse_reported: bool,
}

/// A `ResultReuseConfiguration` asking for reuse inside an hour.
///
/// `ResultReuseByAgeConfiguration` is `Enabled` (required) plus `MaxAgeInMinutes` (`@range`
/// 0..10080); an hour is inside that bound.
fn reuse_for_an_hour() -> Value {
    json!({ "ResultReuseByAgeConfiguration": { "Enabled": true, "MaxAgeInMinutes": 60 } })
}

/// The rows under test.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the DuckDB engine line, asking for no reuse",
            work_group: "managed-duckdb-plain",
            selected: DUCKDB_ENGINE_VERSION,
            managed_results: false,
            output_location: None,
            reuse: None,
            priority: Some(QUERY_PRIORITY_RUN_NOW),
            category: None,
            reuse_reported: false,
        },
        Row {
            case: "Athena-owned storage enabled on Athena's SQL line, asking for no reuse",
            work_group: "managed-enabled-sql",
            selected: DEFAULT_EFFECTIVE_ENGINE_VERSION,
            managed_results: true,
            output_location: None,
            reuse: None,
            priority: Some(QUERY_PRIORITY_RUN_NOW),
            category: None,
            // Athena's own SQL line reports the policy and the verdict wherever it keeps the
            // results, so Athena-owned storage does not take them off this read.
            reuse_reported: true,
        },
        Row {
            case: "the DuckDB engine line, asking for reuse",
            work_group: "managed-duckdb-reuse",
            selected: DUCKDB_ENGINE_VERSION,
            managed_results: false,
            output_location: None,
            reuse: Some(reuse_for_an_hour()),
            priority: Some(QUERY_PRIORITY_RUN_NOW),
            category: None,
            reuse_reported: true,
        },
        Row {
            case: "an output location on Athena's SQL line, asking for no reuse",
            work_group: "located-sql-plain",
            selected: DEFAULT_EFFECTIVE_ENGINE_VERSION,
            managed_results: false,
            output_location: Some(OUTPUT_LOCATION),
            reuse: None,
            priority: None,
            category: Some(ENGINE_CATEGORY_PRESTO),
            reuse_reported: true,
        },
        Row {
            case: "an output location on Athena's SQL line, asking for reuse",
            work_group: "located-sql-reuse",
            selected: DEFAULT_EFFECTIVE_ENGINE_VERSION,
            managed_results: false,
            output_location: Some(OUTPUT_LOCATION),
            reuse: Some(reuse_for_an_hour()),
            priority: None,
            category: Some(ENGINE_CATEGORY_PRESTO),
            reuse_reported: true,
        },
    ]
}

/// The member `name` of `body` when the answer carries one, and `None` when it does not — an
/// absent member and one carrying no value are the same thing to a client.
fn member<'a>(body: &'a Value, name: &str) -> Option<&'a Value> {
    body.get(name).filter(|value| !value.is_null())
}

/// Create the row's workgroup: its engine selection, whether Athena holds its results, and the
/// output location it names, and nothing else.
async fn create(router: &MultiServiceRouter, row: &Row) {
    let mut configuration = json!({
        "EngineVersion": { "SelectedEngineVersion": row.selected },
    });
    if row.managed_results {
        configuration["ManagedQueryResultsConfiguration"] = json!({ "Enabled": true });
    }
    if let Some(location) = row.output_location {
        configuration["ResultConfiguration"] = json!({ "OutputLocation": location });
    }
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({ "Name": row.work_group, "Configuration": configuration }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: the workgroup must be created, got {status} with {created:?}",
        row.case
    );
}

/// Submit [`STATEMENT`] to the row's workgroup, with the reuse its row asks for and no result
/// configuration of its own, and answer with the execution id.
async fn submit(router: &MultiServiceRouter, row: &Row) -> String {
    let mut request = json!({ "QueryString": STATEMENT, "WorkGroup": row.work_group });
    if let Some(reuse) = row.reuse.clone() {
        request["ResultReuseConfiguration"] = reuse;
    }
    let (status, body) = call(router, "StartQueryExecution", &request).await;
    assert_eq!(
        status, 200,
        "case {:?}: the submission must be accepted, got {status} with {body:?}",
        row.case
    );
    body["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: expected an execution id, got {body:?}", row.case))
        .to_string()
}

/// RULE: the priority, the engine family and the result-reuse members a read of an execution
/// reports follow where that execution's results are held and what its submission asked for.
#[tokio::test]
async fn a_managed_results_execution_reports_its_priority_and_no_reuse_it_never_asked_for() {
    let router = router();
    let rows = rows();
    for row in &rows {
        create(&router, row).await;
    }

    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        started.push((row, submit(&router, row).await));
    }

    for (row, id) in &started {
        let case = row.case;
        let execution = settled(&router, id).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {case:?}: the query must succeed before its members are read, got {execution}"
        );

        assert_eq!(
            member(&execution, "Priority").and_then(Value::as_str),
            row.priority,
            "case {case:?}: expected the priority {:?}, got {execution}",
            row.priority
        );

        let version = &execution["EngineVersion"];
        assert_eq!(
            member(version, "Category").and_then(Value::as_str),
            row.category,
            "case {case:?}: expected the engine family {:?}, got {version}",
            row.category
        );
        assert_eq!(
            version["SelectedEngineVersion"].as_str(),
            Some(row.selected),
            "case {case:?}: the version the query ran on is reported either way, got {version}"
        );

        let policy = member(&execution, "ResultReuseConfiguration");
        assert_eq!(
            policy.is_some(),
            row.reuse_reported,
            "case {case:?}: expected the reuse policy {}, got {execution}",
            if row.reuse_reported {
                "reported"
            } else {
                "absent"
            }
        );
        if let (Some(policy), Some(asked)) = (policy, row.reuse.as_ref()) {
            assert_eq!(
                policy["ResultReuseByAgeConfiguration"],
                asked["ResultReuseByAgeConfiguration"],
                "case {case:?}: a reported policy is the one the submission carried, got {policy}"
            );
        }

        let statistics = &execution["Statistics"];
        let verdict = member(statistics, "ResultReuseInformation");
        assert_eq!(
            verdict.is_some(),
            row.reuse_reported,
            "case {case:?}: expected the reuse verdict {}, got {statistics}",
            if row.reuse_reported {
                "reported"
            } else {
                "absent"
            }
        );
        if let Some(verdict) = verdict {
            assert_eq!(
                verdict["ReusedPreviousResult"].as_bool(),
                Some(false),
                "case {case:?}: every row here ran its statement, so no earlier result answered \
                 it, got {verdict}"
            );
        }

        // The flattened view this read reports beside the modelled one carries the reuse
        // verdict of every execution, since the member is that view's own.
        let (status, body) = call(
            &router,
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read must answer 200, got {status} with {body}"
        );
        assert_eq!(
            body["QueryExecutionDetail"]["Stats"]["ResultReuseInformation"],
            json!({ "ReusedPreviousResult": false }),
            "case {case:?}: the flattened view reports the reuse verdict, got {body}"
        );
    }
}

/// RULE (the other side of it): the engine FAMILY is a property of the workgroup's
/// engine-version configuration, so the workgroup whose executions report none still reports it
/// — the family is not dropped from the service, only from the run.
#[tokio::test]
async fn the_workgroup_of_a_managed_results_execution_still_reports_its_engine_family() {
    let router = router();
    let row = Row {
        case: "the workgroup behind a managed-results execution",
        work_group: "managed-family-work-group",
        selected: DUCKDB_ENGINE_VERSION,
        managed_results: false,
        output_location: None,
        reuse: None,
        priority: Some(QUERY_PRIORITY_RUN_NOW),
        category: None,
        reuse_reported: false,
    };
    create(&router, &row).await;
    let id = submit(&router, &row).await;
    let execution = settled(&router, &id).await;

    assert_eq!(
        member(&execution["EngineVersion"], "Category").and_then(Value::as_str),
        None,
        "case {:?}: the run reports no engine family, got {execution}",
        row.case
    );

    let (status, read) = call(
        &router,
        "GetWorkGroup",
        &json!({ "WorkGroup": row.work_group }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: the workgroup must be readable, got {status} with {read}",
        row.case
    );
    assert_eq!(
        read["WorkGroup"]["Configuration"]["EngineVersion"]["Category"].as_str(),
        Some(ENGINE_CATEGORY_SPARK_SQL),
        "case {:?}: the workgroup reports the family of the line it selected, got {read}",
        row.case
    );
}
