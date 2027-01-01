// SPDX-License-Identifier: CC0-1.0

//! What a QUERY SUBMISSION's `EngineConfiguration` is held to, and how a clause about one of
//! its maps is worded.
//!
//! The rules under test:
//!
//! * a constraint-violation path that descends into a COLLECTION names the element level
//!   explicitly — the element's 1-based position and the collection step — before the member
//!   inside the element, so the properties of a submission's second classification are named
//!   `engineConfiguration.classifications.2.member.properties`;
//! * a constraint one of a map's KEYS or VALUES broke is stated at the MAP MEMBER, over the
//!   whole requirement set that shape declares, with the map the member held quoted where a
//!   response document can carry its rendering;
//! * the CEILING of the single-point `@range` on the notebook DPU-size members is not applied
//!   to a query submission — that configuration sizes provisioned capacity for the query — so a
//!   submission carrying a larger size is served and the query it started runs, while the floor
//!   of the same range, and every other modelled requirement, still refuse the submission.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: which map the
//! request carried the offending entry under, the position of the element it sat in, the member
//! the engine configuration itself was sent as, the size submitted and the operation that took
//! it.
//!
//! Driven over the wire through the same router the emulator boots, so every assertion is
//! about what a client observes.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    ERROR_CODE_INVALID_INPUT, MAX_MAP_KEY_LENGTH, MAX_MAP_VALUE_LENGTH, MIN_MAP_KEY_LENGTH,
    MIN_MAP_VALUE_LENGTH, QUERY_STATE_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, router, settled};

/// Where the queries of this suite write their results.
const OUTPUT_LOCATION: &str = "s3://athena-results/engine-configuration/";

/// The engine version a Spark workgroup selects, which is what makes a session startable in it.
const PYSPARK_ENGINE_VERSION: &str = "PySpark engine version 3";

/// The only size the modelled `@range` on `CoordinatorDpuSize` and `DefaultExecutorDpuSize`
/// admits (`smithy_query(query="shape",shape="CoordinatorDpuSize")` reports `@range 1..1`).
const NOTEBOOK_DPU_SIZE: i64 = 1;

/// The sentence a request refused over `member` is answered with, as this service words a
/// validation failure: the envelope, the member path, the value half where one is quoted, and
/// the whole requirement set the offending shape declares.
fn set_clause(member: &str, quoted: Option<&str>, requirements: &str) -> String {
    let value = match quoted {
        Some(held) => format!("Value '{held}' at"),
        None => "Value at".to_string(),
    };
    format!(
        "1 validation error detected: {value} '{member}' failed to satisfy constraint: \
         {requirements}"
    )
}

/// The requirement set a KEY of every `ParametersMap` of this model has to satisfy, as a clause
/// nests it.
fn key_requirements() -> String {
    format!(
        "Map keys must satisfy constraint: [Member must have length less than or equal to \
         {MAX_MAP_KEY_LENGTH}, Member must have length greater than or equal to \
         {MIN_MAP_KEY_LENGTH}, Member must satisfy regular expression pattern: \
         [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*]"
    )
}

/// The requirement set a VALUE of such a map has to satisfy, as a clause nests it.
fn value_requirements() -> String {
    format!(
        "Map value must satisfy constraint: [Member must have length less than or equal to \
         {MAX_MAP_VALUE_LENGTH}, Member must have length greater than or equal to \
         {MIN_MAP_VALUE_LENGTH}]"
    )
}

/// The `Message` a refusal carried.
fn message(body: &Value) -> String {
    body["Message"].as_str().unwrap_or_default().to_string()
}

/// Assert that `body` is this service's bad-request refusal carrying `expected`.
fn assert_refusal(case: &str, status: u16, body: &Value, expected: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected the request to be refused, got {status} with {body:?}"
    );
    assert_eq!(
        body["AthenaErrorCode"].as_str(),
        Some(ERROR_CODE_INVALID_INPUT),
        "case {case:?}: expected the input refusal class, got {body:?}"
    );
    assert_eq!(
        message(body),
        expected,
        "case {case:?}: expected the clause {expected:?}, got {body:?}"
    );
}

/// A query submission carrying `configuration` as its engine configuration.
fn submission(configuration: Value) -> Value {
    json!({
        "QueryString": "SELECT 1 AS n",
        "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        "EngineConfiguration": configuration,
    })
}

/// A classification of `properties`, as the engine configuration carries one.
fn classification(properties: Value) -> Value {
    json!({ "Name": "athena-query-engine-properties", "Properties": properties })
}

/// RULE: a constraint one of an engine configuration's map KEYS broke is stated at the map
/// member — the element level of a collection named explicitly on the way in — over the key
/// shape's whole declared set, quoting the map that member held.
#[tokio::test]
async fn a_map_key_is_refused_at_the_map_member_the_request_spelled() {
    let router = router();
    // A key the character class excludes — it admits the tab and `U+0020` upwards, so a
    // NEWLINE is outside it — and which a response document carries, so the clause quotes the
    // map it sat in.
    let key = "spark.sql\noff";
    let entry = json!({ key: "a value" });
    let quoted = format!("{{{key}=a value}}");

    // (case, the operation, the request, the member a clause names)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a submission's additional configs",
            "StartQueryExecution",
            submission(json!({ "AdditionalConfigs": entry })),
            "engineConfiguration.additionalConfigs".to_string(),
        ),
        (
            "a submission's Spark properties",
            "StartQueryExecution",
            submission(json!({ "SparkProperties": entry })),
            "engineConfiguration.sparkProperties".to_string(),
        ),
        (
            "the properties of the FIRST classification of a submission",
            "StartQueryExecution",
            submission(json!({ "Classifications": [classification(entry.clone())] })),
            "engineConfiguration.classifications.1.member.properties".to_string(),
        ),
        (
            "the properties of the THIRD classification of a submission",
            "StartQueryExecution",
            submission(json!({
                "Classifications": [
                    classification(json!({ "max-dpu-count": "8" })),
                    classification(json!({})),
                    classification(entry.clone()),
                ],
            })),
            "engineConfiguration.classifications.3.member.properties".to_string(),
        ),
        (
            "the properties of a classification a WORKGROUP CREATE carries",
            "CreateWorkGroup",
            json!({
                "Name": "engine-configuration-create",
                "Configuration": {
                    "EngineConfiguration": {
                        "Classifications": [classification(entry.clone())],
                    },
                },
            }),
            "configuration.engineConfiguration.classifications.1.member.properties".to_string(),
        ),
        (
            "the properties of a classification a WORKGROUP UPDATE carries",
            "UpdateWorkGroup",
            json!({
                "WorkGroup": "primary",
                "ConfigurationUpdates": {
                    "EngineConfiguration": {
                        "Classifications": [classification(entry.clone())],
                    },
                },
            }),
            "configurationUpdates.engineConfiguration.classifications.1.member.properties"
                .to_string(),
        ),
        (
            "the properties of a classification a SESSION START carries",
            "StartSession",
            json!({
                "WorkGroup": "primary",
                "EngineConfiguration": {
                    "CoordinatorDpuSize": NOTEBOOK_DPU_SIZE,
                    "Classifications": [classification(entry.clone())],
                },
            }),
            "engineConfiguration.classifications.1.member.properties".to_string(),
        ),
    ];

    for (case, operation, request, member) in &rows {
        let (status, refused) = call(&router, operation, request).await;
        assert_refusal(
            case,
            status,
            &refused,
            &set_clause(member, Some(&quoted), &key_requirements()),
        );
    }
}

/// RULE: a constraint one of those maps' VALUES broke is stated at the same map member, over
/// the value shape's whole declared set — one offending map is one validation error, however
/// many of its entries broke it.
#[tokio::test]
async fn a_map_value_is_refused_at_the_map_member_over_the_whole_declared_set() {
    let router = router();
    let past = "v".repeat(usize::try_from(MAX_MAP_VALUE_LENGTH).unwrap_or_default() + 1);

    // (case, the request, the member a clause names)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "one over-long additional config",
            submission(json!({ "AdditionalConfigs": { "NotebookId": past.clone() } })),
            "engineConfiguration.additionalConfigs".to_string(),
        ),
        (
            "two over-long Spark properties, which are one validation error",
            submission(json!({
                "SparkProperties": { "spark.jars": past.clone(), "spark.ui": past.clone() },
            })),
            "engineConfiguration.sparkProperties".to_string(),
        ),
        (
            "an over-long property of the second classification",
            submission(json!({
                "Classifications": [
                    classification(json!({ "max-dpu-count": "8" })),
                    classification(json!({ "min-dpu-count": past.clone() })),
                ],
            })),
            "engineConfiguration.classifications.2.member.properties".to_string(),
        ),
        (
            "an over-long parameter of a data-catalog create",
            json!({
                "Name": "engine-configuration-catalog",
                "Type": "LAMBDA",
                "Parameters": { "function": past.clone() },
            }),
            "parameters".to_string(),
        ),
    ];

    for (case, request, member) in &rows {
        let operation = if member == "parameters" {
            "CreateDataCatalog"
        } else {
            "StartQueryExecution"
        };
        let (status, refused) = call(&router, operation, request).await;
        assert_refusal(
            case,
            status,
            &refused,
            &set_clause(member, None, &value_requirements()),
        );
    }

    // A value the shape ADMITS is not refused at the map member at all: the longest it takes,
    // and the shortest.
    for (case, value) in [
        ("the longest value the shape admits", past[1..].to_string()),
        ("a value of no characters at all", String::new()),
    ] {
        let (status, answered) = call(
            &router,
            "StartQueryExecution",
            &submission(json!({ "SparkProperties": { "spark.jars": value } })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a value the shape admits must be accepted, got {status} with \
             {answered:?}"
        );
    }
}

/// RULE: the ceiling of the notebook DPU-size range is not applied to a query submission — the
/// query is started and runs — while its floor, and the range on the concurrency the same
/// configuration states, refuse the submission.
#[tokio::test]
async fn a_query_submission_is_not_held_to_the_notebook_dpu_size_ceiling() {
    let router = router();

    // The sizes a submission states above the modelled point: the next one up, the documented
    // provisioned-capacity minimum ("Default value for min is 4"), its documented maximum
    // ("Minimum of 124 and allocated DPUs") and a size far past both.
    for case in [NOTEBOOK_DPU_SIZE, 2, 4, 124, 5_000] {
        for member in ["CoordinatorDpuSize", "DefaultExecutorDpuSize"] {
            let request = submission(json!({ member: case }));
            let (status, answered) = call(&router, "StartQueryExecution", &request).await;
            assert_eq!(
                status, 200,
                "case {member} {case}: the submission must be served, got {status} with \
                 {answered:?}"
            );
            let id = answered["QueryExecutionId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {member} {case}: expected a minted id, got {answered:?}")
                })
                .to_string();

            // Backed by a real execution: the id resolves, and the query it started RAN.
            let execution = settled(&router, &id).await;
            assert_eq!(
                execution["Status"]["State"].as_str(),
                Some(QUERY_STATE_SUCCEEDED),
                "case {member} {case}: the started query must run, got {execution:?}"
            );
            assert_eq!(
                execution["Query"].as_str(),
                Some("SELECT 1 AS n"),
                "case {member} {case}: the execution must hold the statement submitted, got \
                 {execution:?}"
            );
        }
    }

    // Everything else the same configuration is held to.
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a coordinator size below the floor of the range",
            submission(json!({ "CoordinatorDpuSize": 0 })),
            "1 validation error detected: Value at 'engineConfiguration.coordinatorDpuSize' \
             failed to satisfy constraint: Member must have value greater than or equal to 1"
                .to_string(),
        ),
        (
            "an executor size below it",
            submission(json!({ "DefaultExecutorDpuSize": -1 })),
            "1 validation error detected: Value at \
             'engineConfiguration.defaultExecutorDpuSize' failed to satisfy constraint: \
             Member must have value greater than or equal to 1"
                .to_string(),
        ),
        (
            "a concurrency above the range of its own shape",
            submission(json!({ "MaxConcurrentDpus": 5_001 })),
            "1 validation error detected: Value at 'engineConfiguration.maxConcurrentDpus' \
             failed to satisfy constraint: Member must have value less than or equal to 5000"
                .to_string(),
        ),
        (
            "a concurrency below it",
            submission(json!({ "MaxConcurrentDpus": 1 })),
            "1 validation error detected: Value at 'engineConfiguration.maxConcurrentDpus' \
             failed to satisfy constraint: Member must have value greater than or equal to 2"
                .to_string(),
        ),
    ];
    for (case, request, expected) in &rows {
        let (status, refused) = call(&router, "StartQueryExecution", request).await;
        assert_refusal(case, status, &refused, expected);
    }
}

/// RULE: a SESSION START is still held to the whole range: those members size the units of
/// compute a notebook session asks for, which is the call they belong to.
#[tokio::test]
async fn a_session_start_is_still_held_to_the_notebook_dpu_size_range() {
    let router = router();
    given_spark_work_group(&router, "engine-configuration-sessions").await;

    for member in ["CoordinatorDpuSize", "DefaultExecutorDpuSize"] {
        for case in [NOTEBOOK_DPU_SIZE + 1, 4, 124] {
            let (status, refused) = call(
                &router,
                "StartSession",
                &json!({
                    "WorkGroup": "engine-configuration-sessions",
                    "EngineConfiguration": { member: case },
                }),
            )
            .await;
            assert_refusal(
                &format!("{member} {case}"),
                status,
                &refused,
                &format!(
                    "1 validation error detected: Value at 'engineConfiguration.{}' failed to \
                     satisfy constraint: Member must have value less than or equal to 1",
                    lower_camel(member)
                ),
            );
        }
    }

    // The size the range admits still starts a session.
    let (status, started) = call(
        &router,
        "StartSession",
        &json!({
            "WorkGroup": "engine-configuration-sessions",
            "EngineConfiguration": {
                "CoordinatorDpuSize": NOTEBOOK_DPU_SIZE,
                "DefaultExecutorDpuSize": NOTEBOOK_DPU_SIZE,
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the size the range admits must start a session, got {status} with {started:?}"
    );
}

/// `member` as a violation's path spells it: the lowerCamel of the Smithy member name
/// (`aws_smithy_schema_server::constraints::path::member`).
fn lower_camel(member: &str) -> String {
    let mut characters = member.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// Create the Spark-enabled workgroup a session runs in.
async fn given_spark_work_group(router: &MultiServiceRouter, name: &str) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": name,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": "arn:aws:iam::000000000000:role/AthenaSparkExecution",
                "ResultConfiguration": { "OutputLocation": "s3://athena-results/sessions/" },
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Spark workgroup {name} must be created, got {status} with {created:?}"
    );
}
