// SPDX-License-Identifier: CC0-1.0

//! The AUTHORIZATION of the data quality result a job run's Spark application publishes.
//!
//! RULE: a Spark runtime's data quality library evaluates its ruleset in-process under whatever
//! role the work runs as — the per-rule outcomes it answers are the ones its own rows decided —
//! but the result is REGISTERED in AWS Glue only while that role holds the Glue data quality
//! runtime configuration action. A role scoped down without it publishes nothing: Glue refuses
//! the publish, the evaluation keeps its outcomes and answers no `ResultId`, the work finishes
//! all the same, and no listing of that service reports a result under the evaluation context
//! it named.
//!
//! The rows differ along what the rule generalises over: whether the run's runtime role holds
//! the runtime configuration action beside the publish action, which evaluation context the
//! evaluation names, and — through the per-rule outcomes both rows assert — that what differs
//! between them is the PUBLISH and not the evaluation.
//!
//! Every call drives the real HTTP path through the router's `dispatch`, against one emulator
//! carrying EMR Serverless, AWS Glue, Amazon S3, IAM and STS over one shared engine: the roles
//! are the ones `iam:CreateRole`/`iam:PutRolePolicy` wrote, the program that runs is the object
//! Amazon S3 holds, and every result is read back through Glue's own listing rather than out of
//! any service's state. Every wait is a POLL for the condition, never a sleep of a fixed length.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    emulator_with_engine, get_object, given_spark_bucket, put_object, settled_job_run,
    start_job_run, started_application, SPARK_BUCKET,
};

/// This emulator's account id, which the roles below are held under.
const ACCOUNT_ID: &str = "000000000000";

/// Where the program lives, and where each run writes its report.
const PROGRAM_KEY: &str = "programs/data_quality.py";

/// The ruleset both runs evaluate: one rule the rows satisfy and one they do not, so the
/// per-rule outcomes a run answers are a real decision over its own data.
const RULESET: &str = "Rules = [ RowCount = 3, RowCount > 10 ]";

/// The outcomes those two rules must come to, in the order the ruleset declares them. SOURCE:
/// `DataQualityRuleResult$Result`, as the transform's own outcome frame reports it.
const EXPECTED_OUTCOMES: [(&str, &str); 2] =
    [("RowCount = 3", "Passed"), ("RowCount > 10", "Failed")];

/// The Glue action a publish is authorized under, and the other data quality action a
/// publishing role carries. SOURCE: the Glue actions a compute that evaluates a ruleset in its
/// own runtime holds to publish the result of that evaluation.
const RUNTIME_CONFIGURATION_ACTION: &str = "glue:AccessDataQualityRuntimeConfiguration";
const PUBLISH_ACTION: &str = "glue:PublishDataQuality";

/// The program each run submits: it evaluates the ruleset its command line names over a frame
/// it builds from its own rows, and writes the id the publish answered — null for a publish Glue
/// withheld — and the per-rule outcomes where the command told it to.
const PROGRAM: &str = r#"
import json
import sys

from awsdataquality import EvaluateDataQuality
from pyspark.sql import SparkSession

ruleset, context, destination = sys.argv[1:4]
spark = SparkSession.builder.appName("data-quality").getOrCreate()
frame = spark.createDataFrame(
    [[1, "ada", 10.5], [2, "grace", 20.0], [3, "alan", 30.25]], ["id", "name", "amount"]
)
evaluation = EvaluateDataQuality.apply(
    frame=frame,
    ruleset=ruleset,
    publishing_options={
        "dataQualityEvaluationContext": context,
        "enableDataQualityResultsPublishing": True,
    },
)
outcomes = [[row["Rule"], row["Outcome"]] for row in evaluation.collect()]
report = json.dumps({"ResultId": evaluation.ResultId, "Outcomes": outcomes})
path = spark._jvm.org.apache.hadoop.fs.Path(destination)
out = path.getFileSystem(spark._jsc.hadoopConfiguration()).create(path, True)
out.write(bytearray(report.encode("utf-8")))
out.close()
spark.stop()
"#;

/// One row: the role the run runs as, what its policy states, and whether its result is
/// registered in Glue.
struct Row {
    case: &'static str,
    role: &'static str,
    /// The Glue actions the role's inline policy allows.
    glue_actions: &'static [&'static str],
    /// Whether the publish must be registered and listable under the run's own context.
    published: bool,
}

fn rows() -> [Row; 2] {
    [
        Row {
            case: "a runtime role holding the runtime configuration action",
            role: "dq-granted-runtime-role",
            glue_actions: &[PUBLISH_ACTION, RUNTIME_CONFIGURATION_ACTION],
            published: true,
        },
        Row {
            case: "a runtime role holding the publish action alone",
            role: "dq-withheld-runtime-role",
            glue_actions: &[PUBLISH_ACTION],
            published: false,
        },
    ]
}

/// RULE: see the module docs — both runs evaluate the ruleset and answer the same per-rule
/// outcomes, and only the run whose role may reach the data quality runtime configuration has
/// its result registered in Glue.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_a_run_that_may_reach_the_runtime_configuration_publishes_its_result() {
    let (mut router, engine) = emulator_with_engine();
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    given_spark_bucket(&router).await;
    put_object(&router, PROGRAM_KEY, Bytes::from_static(PROGRAM.as_bytes())).await;

    let application = started_application(&router, "data-quality-authorization-token").await;
    for (index, row) in rows().iter().enumerate() {
        let role_arn = given_runtime_role(&router, row).await;
        let context = format!("ctx-{}", row.role);
        let report_key = format!("programs/out/{}.json", row.role);
        let submitted = start_job_run(
            &router,
            &application,
            json!({
                "clientToken": format!("data-quality-authorization-run-{index}"),
                "executionRoleArn": role_arn,
                "jobDriver": {
                    "sparkSubmit": {
                        "entryPoint": format!("s3://{SPARK_BUCKET}/{PROGRAM_KEY}"),
                        "entryPointArguments": [
                            RULESET,
                            context.clone(),
                            format!("s3://{SPARK_BUCKET}/{report_key}"),
                        ],
                    }
                }
            }),
        )
        .await;
        assert_eq!(
            submitted.status, 200,
            "case {}: the submit must be accepted, got {} with {}",
            row.case, submitted.status, submitted.body
        );
        let job_run_id = submitted.body["jobRunId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: the submit answers a job run id", row.case))
            .to_string();
        let settled = settled_job_run(&router, &application, &job_run_id).await;
        assert_eq!(
            settled.at("/jobRun/state").as_str().unwrap_or_default(),
            "SUCCESS",
            "case {}: the run must finish whether or not its result was published, got {}",
            row.case,
            settled.body
        );

        // The EVALUATION is the same under either role: the rules were decided over the
        // program's own rows, which is what the report carries.
        let report: Value = serde_json::from_slice(&get_object(&router, &report_key).await)
            .unwrap_or_else(|_| panic!("case {}: the program's report is JSON", row.case));
        let outcomes = report["Outcomes"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            outcomes.len(),
            EXPECTED_OUTCOMES.len(),
            "case {}: expected one outcome per rule, got {report}",
            row.case
        );
        for (held, (rule, outcome)) in outcomes.iter().zip(EXPECTED_OUTCOMES.iter()) {
            assert_eq!(
                (
                    held[0].as_str().unwrap_or_default(),
                    held[1].as_str().unwrap_or_default()
                ),
                (*rule, *outcome),
                "case {}: expected the rule {rule:?} to come out {outcome:?}, got {held}",
                row.case
            );
        }

        // ... and the PUBLISH is not: the evaluation answers an id only where Glue registered
        // one, and the listing filtered on this run's own context reports exactly what that
        // service holds.
        assert_eq!(
            report["ResultId"].as_str().is_some(),
            row.published,
            "case {}: expected published={}, got {report}",
            row.case,
            row.published
        );
        let listed = glue(
            &router,
            "ListDataQualityResultsV2",
            json!({ "Filter": { "EvaluationContext": context } }),
        )
        .await;
        let results = listed["Results"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            results.len(),
            usize::from(row.published),
            "case {}: expected {} result(s) listed under its evaluation context, got {listed}",
            row.case,
            usize::from(row.published)
        );
    }
}

/// Create the row's runtime role with the policy it carries, answering the ARN the account
/// holds it under — the value a job run's `executionRoleArn` names.
async fn given_runtime_role(router: &MultiServiceRouter, row: &Row) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "emr-serverless.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let mut actions: Vec<Value> = row.glue_actions.iter().map(|a| json!(a)).collect();
    // The program reads itself and writes its report through Amazon S3 as this same role, so
    // the object store's own actions are granted to every row: what the rows differ along is
    // the data quality half alone.
    actions.push(json!("s3:*"));
    let created = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", row.role.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", row.role.to_string()),
            ("PolicyName", format!("{}-policy", row.role)),
            (
                "PolicyDocument",
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": actions,
                        "Resource": "*",
                    }],
                })
                .to_string(),
            ),
        ],
    )
    .await;
    let arn = xml_element(&created, "Arn")
        .unwrap_or_else(|| format!("arn:aws:iam::{ACCOUNT_ID}:role/{}", row.role));
    assert_eq!(
        arn,
        format!("arn:aws:iam::{ACCOUNT_ID}:role/{}", row.role),
        "case {}: expected the account's own role ARN, got {arn:?}",
        row.case
    );
    arn
}

/// One awsQuery call to IAM or STS over the same router, asserted to be served, answering the
/// XML body.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.amazonaws.com/"))
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDDQAUTH/20261220/us-east-1/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "the {action} setup call must succeed, got {status} with {text}"
    );
    text
}

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC 3986's
/// unreserved characters literal — so a policy document's braces and quotes survive the trip.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The text of the first `<name>…</name>` element of an awsQuery answer.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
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
            "AWS4-HMAC-SHA256 Credential=AKIDDQAUTH/20261220/us-east-1/glue/aws4_request, \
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
