// SPDX-License-Identifier: CC0-1.0

//! What a WORKGROUP's own settings exclude from a submission into it.
//!
//! THE RULES UNDER TEST, both about a member `StartQueryExecution` models and the workgroup
//! it resolved:
//!
//! * `StartQueryExecutionInput$EngineVersion` is "the engine version to run this query on,
//!   overriding the engine version of the workgroup for this query only", so the override
//!   asks THAT workgroup to run the query on the version it names. A workgroup whose own
//!   engine version belongs to Athena's Spark family runs sessions and the calculations they
//!   take rather than SQL executions, so a submission pinning a version into it is refused
//!   with 400 `InvalidRequestException` and mints no execution; a workgroup on a family that
//!   runs queries takes the override.
//! * `ManagedQueryResultsConfiguration$Enabled` is "If set to true, allows you to store query
//!   results in Athena owned storage … A workgroup cannot have the
//!   `ResultConfiguration$OutputLocation` parameter when you set this field to true", so the
//!   workgroup's Athena-owned storage and a submission's own `ResultConfiguration` name
//!   different storage for one query's results and cannot be set together: carrying the
//!   member at all into a workgroup whose results Athena owns is refused, whatever it sets,
//!   and mints no execution — whether its configuration enables that storage or its engine
//!   serves its results from it.
//!
//! And the two suites below are TABLEs whose rows differ along what the rules generalise
//! over: the engine family and line the workgroup selected, where the workgroup keeps its
//! results, and what the submitted results setting sets. The WORDING of the refusal the
//! excluded Auto option earns is pinned where that value's rule is tested
//! (`tests/all/query_engine_version_override.rs`).
//!
//! Every call goes over the wire this service speaks (`restJson1`) through the same router
//! the emulator boots.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    APACHE_SPARK_ENGINE_VERSION, DEFAULT_EFFECTIVE_ENGINE_VERSION, DUCKDB_ENGINE_VERSION,
    ERROR_CODE_INVALID_INPUT, PYSPARK_ENGINE_VERSION,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refusal, call, history, message, router};

/// The sentence the service refuses a pinned engine version its workgroup runs no query on
/// with, pinned here as the literal text a client logs or matches on rather than through the
/// constant the handler reads it from. Wholly fixed: it names neither the version submitted
/// nor the workgroup.
const ENGINE_VERSION_NOT_SUPPORTED: &str = "EngineVersion is not supported for this workgroup.";

/// The sentence the service refuses a results setting its workgroup's own storage excludes
/// with, pinned as literal text for the same reason: it names the two settings the rule is
/// about and nothing of the request.
const RESULTS_SETTINGS_CONFLICT: &str =
    "ManagedQueryResultsConfiguration and ResultConfiguration cannot be set together.";

/// Where a workgroup that writes its results to a location writes them: a bucket the shared
/// harness holds, so a submission has a location it can verify.
const OUTPUT_LOCATION: &str = "s3://athena-results/workgroup-settings/";

/// The role a Spark enabled workgroup runs its sessions under. Which role decides nothing
/// here; the member is what Athena documents as applying to Spark enabled workgroups alone.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// The statement every row submits: what is under test is whether the submission is ACCEPTED,
/// not what it computes, so one short projection serves every row.
const STATEMENT: &str = "SELECT 3 AS n";

/// Create the workgroup `name` with `configuration`, failing the suite where the setup does.
async fn given_work_group(router: &MultiServiceRouter, name: &str, configuration: Value) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({ "Name": name, "Configuration": configuration }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the workgroup {name} must be created, got {status} with {created}"
    );
}

/// The configuration of a workgroup selecting `selected` and writing its results to
/// [`OUTPUT_LOCATION`], with the execution role a Spark line needs where it is on one.
fn selecting(selected: &str) -> Value {
    let mut configuration = json!({
        "EngineVersion": { "SelectedEngineVersion": selected },
        "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
    });
    if selected.to_ascii_lowercase().contains("spark") {
        configuration["ExecutionRole"] = json!(EXECUTION_ROLE);
    }
    configuration
}

/// Submit [`STATEMENT`] into `work_group`, pinning `engine_version` where the row pins one.
async fn submit(
    router: &MultiServiceRouter,
    work_group: &str,
    engine_version: Option<&str>,
) -> (u16, Value) {
    let mut request = json!({ "QueryString": STATEMENT, "WorkGroup": work_group });
    if let Some(engine_version) = engine_version {
        request["EngineVersion"] = json!(engine_version);
    }
    call(router, "StartQueryExecution", &request).await
}

/// One row of the engine-override table: the engine version the workgroup selected, the one
/// the submission pins, and whether the submission must be taken.
struct OverrideRow {
    case: &'static str,
    /// The workgroup's own `SelectedEngineVersion`.
    work_group_version: &'static str,
    /// `StartQueryExecution$EngineVersion`, or `None` for a submission pinning none.
    submitted: Option<&'static str>,
    /// Whether the submission must be accepted.
    accepted: bool,
}

/// RULE: a per-query engine-version override is refused in a workgroup on Athena's Spark
/// family, which runs sessions rather than SQL executions, and taken in a workgroup on a
/// family that runs queries.
#[tokio::test]
async fn an_engine_version_override_is_refused_where_the_workgroup_runs_no_such_query() {
    let router = router();

    // The rows differ along the engine line the workgroup selected — the calculation line in
    // two of its versions, the other line of the same family, Athena's SQL line, its DuckDB
    // line — and along whether the submission pins a version at all.
    let rows = [
        OverrideRow {
            case: "a calculation workgroup, pinned to Athena's SQL line",
            work_group_version: PYSPARK_ENGINE_VERSION,
            submitted: Some(DEFAULT_EFFECTIVE_ENGINE_VERSION),
            accepted: false,
        },
        OverrideRow {
            case: "a calculation workgroup, pinned to its own version",
            work_group_version: PYSPARK_ENGINE_VERSION,
            submitted: Some(PYSPARK_ENGINE_VERSION),
            accepted: false,
        },
        OverrideRow {
            // A version of the same line beside the one the catalog currently offers: the
            // rule is about the LINE, not about one version of it.
            case: "a calculation workgroup on a later version of that line",
            work_group_version: "PySpark engine version 4",
            submitted: Some(DEFAULT_EFFECTIVE_ENGINE_VERSION),
            accepted: false,
        },
        OverrideRow {
            case: "a calculation workgroup with no version pinned",
            work_group_version: PYSPARK_ENGINE_VERSION,
            submitted: None,
            accepted: true,
        },
        OverrideRow {
            // The family's other line: what the two Spark lines differ in is the work a
            // session takes, and neither runs a query on a version a submission pins.
            case: "the other line of the Spark family",
            work_group_version: APACHE_SPARK_ENGINE_VERSION,
            submitted: Some(DEFAULT_EFFECTIVE_ENGINE_VERSION),
            accepted: false,
        },
        OverrideRow {
            case: "the other line of the Spark family, with no version pinned",
            work_group_version: APACHE_SPARK_ENGINE_VERSION,
            submitted: None,
            accepted: true,
        },
        OverrideRow {
            case: "Athena's SQL line",
            work_group_version: DEFAULT_EFFECTIVE_ENGINE_VERSION,
            submitted: Some(DEFAULT_EFFECTIVE_ENGINE_VERSION),
            accepted: true,
        },
        OverrideRow {
            case: "Athena's DuckDB line",
            work_group_version: DUCKDB_ENGINE_VERSION,
            submitted: Some(DEFAULT_EFFECTIVE_ENGINE_VERSION),
            accepted: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let work_group = format!("engine_override_{index}");
        given_work_group(&router, &work_group, selecting(row.work_group_version)).await;

        let (status, body) = submit(&router, &work_group, row.submitted).await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: the submission must be accepted, got {status} with {body}"
            );
            assert!(
                body["QueryExecutionId"].as_str().is_some(),
                "case {case:?}: expected an execution id, got {body}"
            );
            continue;
        }
        assert_refusal(
            case,
            status,
            &body,
            ERROR_CODE_INVALID_INPUT,
            ENGINE_VERSION_NOT_SUPPORTED,
        );
        // Nothing of the request or of the store is in the sentence.
        let stated = message(&body);
        assert!(
            !stated.contains(&work_group)
                && !stated.contains(row.work_group_version)
                && !stated.contains(row.submitted.unwrap_or_default()),
            "case {case:?}: the sentence must name nothing of the request or of the \
             workgroup, got {stated:?}"
        );
        // A refused submission mints no execution.
        let listed = history(&router, &work_group).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused submission must mint no execution, got {listed:?}"
        );
    }
}

/// One row of the results-setting table: the workgroup's configuration, the
/// `ResultConfiguration` the submission carries, and whether it must be taken.
struct ResultsRow {
    case: &'static str,
    /// The workgroup's `Configuration`.
    configuration: Value,
    /// `StartQueryExecution$ResultConfiguration`, or `None` for a submission carrying none.
    submitted: Option<Value>,
    /// Whether the submission must be accepted.
    accepted: bool,
}

/// The rows, built here because each carries a JSON document of its own.
fn results_rows() -> Vec<ResultsRow> {
    let managed = json!({
        "EngineVersion": { "SelectedEngineVersion": DEFAULT_EFFECTIVE_ENGINE_VERSION },
        "ManagedQueryResultsConfiguration": { "Enabled": true },
    });
    vec![
        ResultsRow {
            case: "Athena-owned storage, a submission setting the encryption of its results",
            configuration: managed.clone(),
            submitted: Some(json!({ "EncryptionConfiguration": { "EncryptionOption": "SSE_S3" } })),
            accepted: false,
        },
        ResultsRow {
            case: "Athena-owned storage, a submission naming a location of its own",
            configuration: managed.clone(),
            submitted: Some(json!({ "OutputLocation": OUTPUT_LOCATION })),
            accepted: false,
        },
        ResultsRow {
            case: "Athena-owned storage, a submission setting both",
            configuration: managed.clone(),
            submitted: Some(json!({
                "OutputLocation": OUTPUT_LOCATION,
                "EncryptionConfiguration": { "EncryptionOption": "SSE_S3" },
            })),
            accepted: false,
        },
        ResultsRow {
            // The member carried with nothing set in it: it is the SETTING that is excluded,
            // so a submission carrying it at all is refused.
            case: "Athena-owned storage, a submission carrying the setting and setting nothing",
            configuration: managed.clone(),
            submitted: Some(json!({})),
            accepted: false,
        },
        ResultsRow {
            case: "Athena-owned storage, a submission carrying no setting of its own",
            configuration: managed,
            submitted: None,
            accepted: true,
        },
        ResultsRow {
            // The workgroup whose ENGINE serves its results from that storage: Athena owns
            // them there too, whatever the configuration says, so the setting is excluded
            // just the same.
            case: "Athena's DuckDB line, a submission setting its own results",
            configuration: json!({
                "EngineVersion": { "SelectedEngineVersion": DUCKDB_ENGINE_VERSION },
            }),
            submitted: Some(json!({ "EncryptionConfiguration": { "EncryptionOption": "SSE_S3" } })),
            accepted: false,
        },
        ResultsRow {
            case: "Athena-owned storage turned off, a submission setting its own results",
            configuration: json!({
                "ManagedQueryResultsConfiguration": { "Enabled": false },
                "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
            }),
            submitted: Some(json!({ "EncryptionConfiguration": { "EncryptionOption": "SSE_S3" } })),
            accepted: true,
        },
        ResultsRow {
            case: "results at a location, a submission setting its own",
            configuration: json!({
                "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
            }),
            submitted: Some(json!({ "OutputLocation": OUTPUT_LOCATION })),
            accepted: true,
        },
    ]
}

/// RULE: a workgroup that keeps its query results in Athena-owned storage and a submission's
/// own `ResultConfiguration` cannot be set together, so such a submission is refused and
/// mints no execution — and a workgroup that keeps its results at a location excludes
/// nothing.
#[tokio::test]
async fn a_results_setting_is_refused_where_the_workgroup_owns_the_storage() {
    let router = router();

    for (index, row) in results_rows().into_iter().enumerate() {
        let case = row.case;
        let work_group = format!("managed_results_{index}");
        given_work_group(&router, &work_group, row.configuration).await;

        let mut request = json!({ "QueryString": STATEMENT, "WorkGroup": work_group });
        if let Some(submitted) = row.submitted {
            request["ResultConfiguration"] = submitted;
        }
        let (status, body) = call(&router, "StartQueryExecution", &request).await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: the submission must be accepted, got {status} with {body}"
            );
            assert!(
                body["QueryExecutionId"].as_str().is_some(),
                "case {case:?}: expected an execution id, got {body}"
            );
            continue;
        }
        assert_refusal(
            case,
            status,
            &body,
            ERROR_CODE_INVALID_INPUT,
            RESULTS_SETTINGS_CONFLICT,
        );
        let stated = message(&body);
        assert!(
            !stated.contains(&work_group) && !stated.contains("SELECT"),
            "case {case:?}: the sentence must name nothing of the request, got {stated:?}"
        );
        let listed = history(&router, &work_group).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused submission must mint no execution, got {listed:?}"
        );
    }
}
