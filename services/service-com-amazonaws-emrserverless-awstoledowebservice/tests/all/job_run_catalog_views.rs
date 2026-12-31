// SPDX-License-Identifier: CC0-1.0

//! The SQL a job run's Spark session submits is PLANNED AND RUN against the AWS Glue Data
//! Catalog, end to end over HTTP.
//!
//! RULE: a job run's driver does not interpret the statements its `spark.sql` submits — it
//! resolves the names they carry in the session's catalog, which for an EMR Serverless Spark
//! application is the Glue Data Catalog acting as the Hive metastore, and runs each statement
//! against what that catalog holds. So a statement either takes effect there or is refused by
//! the catalog's own error: a `CREATE VIEW` REGISTERS the view it defines, a query over a
//! relation is COMPUTED from that relation's own rows, and a statement naming a relation the
//! catalog holds nothing under raises the driver's analysis failure. None of them is answered
//! with a Spark-level "no engine" failure, and nothing is reported as defined that the catalog
//! does not hold.
//!
//! The rows differ along what the rule generalises over: the kind of view a statement defines
//! (the metastore's own Hive view and the Data Catalog's `MULTI DIALECT` view, the second with
//! the security its readers read it with), whether the definition replaces one already held,
//! whether it is PROTECTED, how the name is qualified, whether the statement reads a table or
//! a view, and the two classes of statement the catalog refuses (a multi dialect view that is
//! not protected, and a body over a relation the catalog does not hold).
//!
//! Every call drives the real HTTP path through the router's `dispatch`, against one emulator
//! carrying EMR Serverless, AWS Glue and Amazon S3 over one shared engine: the program that
//! runs is the object Amazon S3 holds, the rows a query reads are the objects the table's own
//! location holds, and every view is read back through Glue's own `GetTable` rather than out of
//! any service's state. Every wait is a POLL for the condition, never a sleep of a fixed
//! length, and nothing here asserts on elapsed time.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    emulator_with_engine, given_spark_bucket, put_object, settled_job_run, start_job_run,
    started_application, EXECUTION_ROLE, SPARK_BUCKET,
};

/// The database the catalog holds this suite's relations in.
const DATABASE: &str = "emr_serverless_views";

/// The table its views are defined over, and the prefix its data lives under.
const BASE_TABLE: &str = "orders";
const BASE_PREFIX: &str = "catalog/orders";

/// The rows that table's own data holds: three orders, one per line, laid out the way the
/// table's SerDe declares them.
const BASE_ROWS: &str = "1,west,10.5\n2,east,4.25\n3,west,1.25\n";

/// A name the catalog holds nothing under.
const ABSENT_TABLE: &str = "orders_absent";

/// Where the program this suite submits lives, and where it writes its report.
const PROGRAM_KEY: &str = "programs/views.py";
const REPORT_KEY: &str = "programs/out/views.json";

/// The program every row of this suite is one statement of: it submits each statement its
/// command line carries, records what the session answered for it, and writes the whole report
/// through the Hadoop filesystem — so what this suite reads back is an object the store really
/// holds.
const PROGRAM: &str = r#"
import json
import sys

from pyspark.sql import SparkSession

spark = SparkSession.builder.enableHiveSupport().getOrCreate()
report = []
for statement in json.loads(sys.argv[1]):
    try:
        answered = spark.sql(statement).collect()
        report.append(
            {
                "statement": statement,
                "outcome": "ok",
                "rows": [[row[index] for index in range(len(row))] for row in answered],
            }
        )
    except Exception as raised:
        report.append(
            {
                "statement": statement,
                "outcome": "error",
                "error_type": type(raised).__name__,
                "error": str(raised),
            }
        )
path = spark._jvm.org.apache.hadoop.fs.Path(sys.argv[2])
out = path.getFileSystem(spark._jsc.hadoopConfiguration()).create(path, True)
out.write(bytearray(json.dumps(report).encode("utf-8")))
out.close()
spark.stop()
"#;

/// What one statement of the program must come to.
enum Answered {
    /// It was planned and run, and answered these rows — each value as the text the report
    /// renders it as.
    Rows(Vec<Vec<Value>>),
    /// The session refused it: the failure class the driver raised, and the fragments its
    /// message carries.
    Refused(&'static str, Vec<String>),
}

/// One row: the statement the session submits and what it must come to.
struct Row {
    case: &'static str,
    statement: String,
    answered: Answered,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a query over the table the catalog holds",
            statement: format!("SELECT count(*) FROM {DATABASE}.{BASE_TABLE}"),
            answered: Answered::Rows(vec![vec![json!(3)]]),
        },
        Row {
            case: "a Hive view of the metastore",
            statement: format!(
                "CREATE VIEW {DATABASE}.west_orders AS SELECT id, amount FROM \
                 {DATABASE}.{BASE_TABLE} WHERE region = 'west'"
            ),
            answered: Answered::Rows(Vec::new()),
        },
        Row {
            case: "a query over the view that definition registered",
            statement: format!(
                "SELECT count(*), sum(amount) FROM {DATABASE}.west_orders"
            ),
            answered: Answered::Rows(vec![vec![json!(2), json!(11.75)]]),
        },
        Row {
            case: "a PROTECTED multi dialect view read with its definer's permissions",
            statement: format!(
                "CREATE PROTECTED MULTI DIALECT VIEW {DATABASE}.all_orders SECURITY DEFINER \
                 AS SELECT id, region FROM {DATABASE}.{BASE_TABLE}"
            ),
            answered: Answered::Rows(Vec::new()),
        },
        Row {
            case: "a query over the Data Catalog view",
            statement: format!("SELECT count(*) FROM {DATABASE}.all_orders"),
            answered: Answered::Rows(vec![vec![json!(3)]]),
        },
        Row {
            case: "a definition that replaces a view already held",
            statement: format!(
                "CREATE OR REPLACE VIEW {DATABASE}.west_orders AS SELECT id FROM \
                 {DATABASE}.{BASE_TABLE}"
            ),
            answered: Answered::Rows(Vec::new()),
        },
        Row {
            case: "a definition of a name already held, without saying to replace it",
            statement: format!(
                "CREATE VIEW {DATABASE}.west_orders AS SELECT id FROM {DATABASE}.{BASE_TABLE}"
            ),
            answered: Answered::Refused(
                "AnalysisException",
                vec![format!("{DATABASE}.west_orders")],
            ),
        },
        Row {
            case: "a multi dialect view that is not protected",
            statement: format!(
                "CREATE MULTI DIALECT VIEW {DATABASE}.unprotected AS SELECT id FROM \
                 {DATABASE}.{BASE_TABLE}"
            ),
            answered: Answered::Refused(
                "AnalysisException",
                vec!["PROTECTED".to_string(), format!("{DATABASE}.unprotected")],
            ),
        },
        Row {
            case: "a view over a relation the catalog holds nothing under",
            statement: format!(
                "CREATE VIEW {DATABASE}.over_absent AS SELECT id FROM {DATABASE}.{ABSENT_TABLE}"
            ),
            answered: Answered::Refused(
                "AnalysisException",
                vec![format!("Table or view not found: {DATABASE}.{ABSENT_TABLE}")],
            ),
        },
    ]
}

/// RULE: see the module docs — every statement a job run's session submits is planned and run
/// against the Glue Data Catalog, and what it came to is the catalog's own answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_runs_session_runs_its_statements_against_the_data_catalog() {
    let (mut router, engine) = emulator_with_engine();
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    given_spark_bucket(&router).await;
    put_object(&router, PROGRAM_KEY, Bytes::from_static(PROGRAM.as_bytes())).await;
    put_object(
        &router,
        &format!("{BASE_PREFIX}/rows.csv"),
        Bytes::from_static(BASE_ROWS.as_bytes()),
    )
    .await;
    given_catalog(&router).await;

    let rows = rows();
    let statements: Vec<String> = rows.iter().map(|row| row.statement.clone()).collect();
    let application = started_application(&router, "views-token").await;
    let submitted = start_job_run(
        &router,
        &application,
        json!({
            "clientToken": "views-run-token",
            "executionRoleArn": EXECUTION_ROLE,
            "jobDriver": {
                "sparkSubmit": {
                    "entryPoint": format!("s3://{SPARK_BUCKET}/{PROGRAM_KEY}"),
                    "entryPointArguments": [
                        Value::Array(statements.iter().cloned().map(Value::String).collect())
                            .to_string(),
                        format!("s3://{SPARK_BUCKET}/{REPORT_KEY}"),
                    ],
                }
            }
        }),
    )
    .await;
    assert_eq!(
        submitted.status, 200,
        "the submit must be accepted, got {} with {}",
        submitted.status, submitted.body
    );
    let job_run_id = submitted.body["jobRunId"]
        .as_str()
        .expect("the submit answers a job run id")
        .to_string();
    let settled = settled_job_run(&router, &application, &job_run_id).await;
    assert_eq!(
        settled.at("/jobRun/state").as_str().unwrap_or_default(),
        "SUCCESS",
        "the run must succeed, got {}",
        settled.body
    );

    let report: Vec<Value> = serde_json::from_slice(&super::application_lifecycle::get_object(
        &router, REPORT_KEY,
    )
    .await)
    .expect("the program's report is JSON");
    assert_eq!(
        report.len(),
        rows.len(),
        "every statement must be reported, got {report:?}"
    );
    for (row, answered) in rows.iter().zip(report.iter()) {
        match &row.answered {
            Answered::Rows(expected) => {
                assert_eq!(
                    answered["outcome"].as_str().unwrap_or_default(),
                    "ok",
                    "case {}: expected the statement to be planned and run, got {answered}",
                    row.case
                );
                let reported = answered["rows"].as_array().cloned().unwrap_or_default();
                assert_eq!(
                    reported.len(),
                    expected.len(),
                    "case {}: expected {} row(s), got {answered}",
                    row.case,
                    expected.len()
                );
                for (held, wanted) in reported.iter().zip(expected.iter()) {
                    let values = held.as_array().cloned().unwrap_or_default();
                    assert_eq!(
                        values.len(),
                        wanted.len(),
                        "case {}: expected {} value(s) in a row, got {held}",
                        row.case,
                        wanted.len()
                    );
                    for (value, expected_value) in values.iter().zip(wanted.iter()) {
                        assert!(
                            same_value(value, expected_value),
                            "case {}: expected the value {expected_value}, got {value}",
                            row.case
                        );
                    }
                }
            }
            Answered::Refused(class, fragments) => {
                assert_eq!(
                    answered["outcome"].as_str().unwrap_or_default(),
                    "error",
                    "case {}: expected the statement to be refused, got {answered}",
                    row.case
                );
                assert_eq!(
                    answered["error_type"].as_str().unwrap_or_default(),
                    *class,
                    "case {}: expected the driver to raise {class}, got {answered}",
                    row.case
                );
                let message = answered["error"].as_str().unwrap_or_default();
                for fragment in fragments {
                    assert!(
                        message.contains(fragment.as_str()),
                        "case {}: expected the message to carry {fragment:?}, got {message:?}",
                        row.case
                    );
                }
            }
        }
    }

    // The views the session defined are records of the CATALOG, read back through Glue's own
    // table read: a Hive view the metastore holds as such, and a Data Catalog view carrying the
    // definition that catalog keeps for one.
    let hive_view = glue(&router, "GetTable", json!({
        "DatabaseName": DATABASE,
        "Name": "west_orders",
    }))
    .await;
    assert_eq!(
        hive_view["Table"]["TableType"].as_str().unwrap_or_default(),
        "VIRTUAL_VIEW",
        "case the Hive view: expected the metastore's own view type, got {hive_view}"
    );
    assert!(
        !hive_view["Table"]["IsMultiDialectView"]
            .as_bool()
            .unwrap_or(true),
        "case the Hive view: expected no multi dialect view, got {hive_view}"
    );
    // The definition that replaced it is the one the catalog holds: its single projected column.
    let columns = hive_view["Table"]["StorageDescriptor"]["Columns"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        columns.len(),
        1,
        "case the replaced view: expected the replacement's own column, got {hive_view}"
    );

    let catalog_view = glue(&router, "GetTable", json!({
        "DatabaseName": DATABASE,
        "Name": "all_orders",
    }))
    .await;
    let definition = &catalog_view["Table"]["ViewDefinition"];
    assert!(
        catalog_view["Table"]["IsMultiDialectView"]
            .as_bool()
            .unwrap_or_default(),
        "case the Data Catalog view: expected a multi dialect view, got {catalog_view}"
    );
    assert!(
        definition["IsProtected"].as_bool().unwrap_or_default(),
        "case the Data Catalog view: expected a PROTECTED definition, got {catalog_view}"
    );
    assert_eq!(
        definition["Definer"].as_str().unwrap_or_default(),
        EXECUTION_ROLE,
        "case the Data Catalog view: expected the run's own role as the definer, got \
         {catalog_view}"
    );
    assert_eq!(
        definition["Representations"][0]["Dialect"]
            .as_str()
            .unwrap_or_default(),
        "SPARK",
        "case the Data Catalog view: expected the Spark representation, got {catalog_view}"
    );
    let sub_objects = definition["SubObjects"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        sub_objects.len(),
        1,
        "case the Data Catalog view: expected the base table it is made of, got {catalog_view}"
    );
    assert!(
        sub_objects[0]
            .as_str()
            .unwrap_or_default()
            .ends_with(&format!("table/{DATABASE}/{BASE_TABLE}")),
        "case the Data Catalog view: expected the base table's ARN, got {catalog_view}"
    );

    // A statement the catalog refused defined nothing: the catalog holds no entry for either
    // name those two statements named.
    for absent in ["unprotected", "over_absent"] {
        let (status, payload) = call_glue(
            &router,
            "GetTable",
            json!({ "DatabaseName": DATABASE, "Name": absent }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case the refused definition {absent}: expected the catalog to hold nothing, got \
             {status} with {payload}"
        );
    }
}

/// Whether the report's value and the expected one are the same number or the same text: a
/// number travels as a double, so two are compared to the last bits rather than exactly.
fn same_value(held: &Value, expected: &Value) -> bool {
    match (held.as_f64(), expected.as_f64()) {
        (Some(held), Some(expected)) => (held - expected).abs() < 1e-9,
        _ => held == expected,
    }
}

/// Register the database and the table this suite's views are defined over, the way a client
/// prepares a catalog its Spark workloads resolve their relations in.
async fn given_catalog(router: &MultiServiceRouter) {
    glue(
        router,
        "CreateDatabase",
        json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    glue(
        router,
        "CreateTable",
        json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": BASE_TABLE,
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": {
                    "Columns": [
                        { "Name": "id", "Type": "bigint" },
                        { "Name": "region", "Type": "string" },
                        { "Name": "amount", "Type": "double" },
                    ],
                    "Location": format!("s3://{SPARK_BUCKET}/{BASE_PREFIX}/"),
                    "SerdeInfo": {
                        "SerializationLibrary":
                            "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe",
                        "Parameters": { "field.delim": "," },
                    },
                },
            }
        }),
    )
    .await;
}

/// One AWS Glue call over the same router, asserted to be served.
async fn glue(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, payload) = call_glue(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must answer 200, got {status} with {payload}"
    );
    payload
}

/// One AWS Glue call over the same router, answered as it came.
async fn call_glue(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "glue.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSGlue.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDVIEWS/20261220/us-east-1/glue/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, payload)
}
