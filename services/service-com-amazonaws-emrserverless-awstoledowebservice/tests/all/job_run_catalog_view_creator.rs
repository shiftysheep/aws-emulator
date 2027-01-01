// SPDX-License-Identifier: CC0-1.0

//! WHO the Data Catalog records as the creator of a view a job run's Spark session defines.
//!
//! RULE: the catalog records as an entry's creator (`Table$CreatedBy`, "the person or entity
//! who created the table") the principal that really created it. For a definition written by
//! another service's work that principal is the role the work runs as — the identity every
//! metastore call of the session is made with, and the one the definition names as the view's
//! definer — not whatever identity happened to be published by the emulator. That record is
//! what Lake Formation renders a resource's creation-time permissions from, so a workload that
//! defines a view through its own role can read that view's definition back.
//!
//! The rows differ along what the rule generalises over: the kind of view the statement defines
//! (the metastore's own Hive view, and the Data Catalog's PROTECTED `MULTI DIALECT` view read
//! with its definer's permissions) and the entry the CONTROL PLANE's own `CreateTable` made,
//! which records the credential that call was signed with — so the recorded creator follows who
//! created the entry rather than being one fixed value.
//!
//! Every call drives the real HTTP path through the router's `dispatch`, against one emulator
//! carrying EMR Serverless, AWS Glue and Amazon S3 over one shared engine, and every wait is a
//! POLL for the condition rather than a sleep of a fixed length.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    emulator_with_engine, given_spark_bucket, put_object, settled_job_run, start_job_run,
    started_application, EXECUTION_ROLE, SPARK_BUCKET,
};

/// The database this suite's relations live in, and the table its views are defined over.
const DATABASE: &str = "emr_serverless_view_creators";
const BASE_TABLE: &str = "orders";
const BASE_PREFIX: &str = "creators/orders";

/// The rows that table's data holds, laid out the way its SerDe declares them.
const BASE_ROWS: &str = "1,west,10.5\n2,east,4.25\n3,west,1.25\n";

/// The views the session defines: a Hive view and a Data Catalog view.
const HIVE_VIEW: &str = "west_orders";
const CATALOG_VIEW: &str = "all_orders";

/// Where the program lives.
const PROGRAM_KEY: &str = "programs/view_creators.py";

/// The principal the emulator's own long-term credential speaks for, which is what the catalog
/// records for an entry created by a call signed with it. SOURCE: the identity
/// `sts:GetCallerIdentity` reports for a request whose access key id names no session
/// (`arn:aws:iam::<account>:user/emulator`).
const ACCOUNT_PRINCIPAL: &str = "arn:aws:iam::000000000000:user/emulator";

/// The program the run submits: it defines both views in the session's catalog and stops. A
/// statement the catalog refuses raises, which fails the run — so a run that reaches `SUCCESS`
/// is one whose definitions were applied.
fn program() -> String {
    format!(
        r#"
from pyspark.sql import SparkSession

spark = SparkSession.builder.enableHiveSupport().getOrCreate()
spark.sql(
    "CREATE VIEW {DATABASE}.{HIVE_VIEW} AS SELECT id, amount FROM {DATABASE}.{BASE_TABLE} "
    "WHERE region = 'west'"
)
spark.sql(
    "CREATE PROTECTED MULTI DIALECT VIEW {DATABASE}.{CATALOG_VIEW} SECURITY DEFINER AS "
    "SELECT id, region FROM {DATABASE}.{BASE_TABLE}"
)
spark.stop()
"#
    )
}

/// RULE: see the module docs — a view a job run's session defines is recorded as created by the
/// role the run runs as, and an entry the control plane created is recorded as created by the
/// credential that call was signed with.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_view_a_job_run_defines_is_recorded_as_created_by_the_runs_own_role() {
    let (mut router, engine) = emulator_with_engine();
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    given_spark_bucket(&router).await;
    put_object(&router, PROGRAM_KEY, Bytes::from(program())).await;
    put_object(
        &router,
        &format!("{BASE_PREFIX}/rows.csv"),
        Bytes::from_static(BASE_ROWS.as_bytes()),
    )
    .await;
    given_catalog(&router).await;

    let application = started_application(&router, "view-creators-token").await;
    let submitted = start_job_run(
        &router,
        &application,
        json!({
            "clientToken": "view-creators-run-token",
            "executionRoleArn": EXECUTION_ROLE,
            "jobDriver": {
                "sparkSubmit": {
                    "entryPoint": format!("s3://{SPARK_BUCKET}/{PROGRAM_KEY}"),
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

    // (case, the entry, the principal the catalog must record as having created it)
    let rows = [
        (
            "the Hive view the session defined",
            HIVE_VIEW,
            EXECUTION_ROLE,
        ),
        (
            "the Data Catalog view the session defined",
            CATALOG_VIEW,
            EXECUTION_ROLE,
        ),
        (
            "the base table the control plane created",
            BASE_TABLE,
            ACCOUNT_PRINCIPAL,
        ),
    ];
    for (case, entry, creator) in rows {
        let read = glue(
            &router,
            "GetTable",
            json!({ "DatabaseName": DATABASE, "Name": entry }),
        )
        .await;
        assert_eq!(
            read["Table"]["CreatedBy"].as_str().unwrap_or_default(),
            creator,
            "case {case}: expected the creator {creator}, got {:?}",
            read["Table"]["CreatedBy"]
        );
    }

    // The definer the Data Catalog view's own definition names is that same role: the principal
    // the view runs as and the principal that created it are one.
    let catalog_view = glue(
        &router,
        "GetTable",
        json!({ "DatabaseName": DATABASE, "Name": CATALOG_VIEW }),
    )
    .await;
    assert_eq!(
        catalog_view["Table"]["ViewDefinition"]["Definer"]
            .as_str()
            .unwrap_or_default(),
        EXECUTION_ROLE,
        "case the Data Catalog view: expected the run's own role as the definer, got \
         {catalog_view}"
    );
    assert!(
        catalog_view["Table"]["ViewDefinition"]["IsProtected"]
            .as_bool()
            .unwrap_or_default(),
        "case the Data Catalog view: expected a PROTECTED definition, got {catalog_view}"
    );
}

/// Register the database and the table the views are defined over, through Glue's own API and
/// signed with the account's own credential.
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
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "glue.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSGlue.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDCREATORS/20261220/us-east-1/glue/aws4_request, \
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
    assert_eq!(
        status, 200,
        "{operation} must answer 200, got {status} with {payload}"
    );
    payload
}
