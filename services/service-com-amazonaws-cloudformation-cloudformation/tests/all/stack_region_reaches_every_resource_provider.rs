// SPDX-License-Identifier: CC0-1.0

//! A whole search-indexing pipeline — the source bucket, the indexing function and the role it
//! runs as, the function's log group and the alarm that watches it — deployed in ONE stack, in
//! each of several Regions.
//!
//! RULE: a stack is deployed in the Region its own request names, so every resource provider
//! addresses and signs its call to the owning service for THAT Region, the resource is created
//! in it, and the stack reaches `CREATE_COMPLETE` whichever Region the deployment was requested
//! in — never a refusal about where the call was sent.
//!
//! The observable the rule buys is the stack's terminal status (`DescribeStacks` ->
//! `Stack$StackStatus`, enum value `CREATE_COMPLETE`), and behind it the estate the pipeline
//! declares: a provider that signed its call for a fixed Region while the stack belonged to
//! another would be answered about the ADDRESS the call reached instead of about the resource
//! — Amazon S3 answers such a call for its authorization header or redirects it to the Region
//! the bucket is served at — the resource would fail, and everything the deployment orders
//! behind it (the function, its log group, the alarm) would never be created at all.
//!
//! So each row asserts both halves: the stack COMPLETES, and every resource is held by the
//! service that owns it IN THE ROW'S REGION — the bucket reports that Region as its location and
//! serves an object round trip at that Region's endpoint, while the function, the log group and
//! the alarm each carry that Region in the ARN the owning service reports.
//!
//! What the rows span is what the rule generalises over: the REGION the deployment is requested
//! in — the one whose bucket location constraint is implicit, another of the same partition, and
//! two on other continents.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, router, settled_stack_status, stack_event_reasons, xml_blocks, xml_text,
    AMBIENT_ACCESS_KEY_ID,
};
use crate::stack_lifecycle::{acknowledging_iam, iam, ACCOUNT_ID};

/// The status a deployment of a well-formed template settles on (`DescribeStacks` ->
/// `Stack$StackStatus`, enum value `CREATE_COMPLETE`).
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The two answers Amazon S3 gives a request that reached a Region other than the one serving
/// the bucket it addressed: the refusal for the credential scope the request was signed under,
/// and the redirect to the Region the bucket is served at. Neither may appear in the events of
/// a deployment whose providers reached the stack's own Region.
const WRONG_REGION_ANSWERS: [&str; 2] = ["AuthorizationHeaderMalformed", "PermanentRedirect"];

/// The handler the indexing function is declared with: what is under test is that the function
/// EXISTS in the stack's Region, so the source only has to be a function.
const HANDLER_SOURCE: &str = "def handler(event, context):\n    return {}\n";

/// The retention the log group is declared with, one of the values `PutRetentionPolicy`
/// publishes for `retentionInDays`.
const RETENTION_IN_DAYS: i64 = 14;

/// The alarm's cadence, count and threshold, inside the ranges `PutMetricAlarm` publishes for
/// them (`Period` a multiple of 60).
const ALARM_PERIOD: i64 = 300;
const ALARM_EVALUATION_PERIODS: i64 = 1;

/// The object each row writes through its bucket at the stack's own Region, and its bytes.
const OBJECT_KEY: &str = "incoming/document.json";
const OBJECT_BODY: &[u8] = b"{\"id\":\"1\",\"title\":\"indexed\"}";

/// One row: the Region the pipeline is deployed in.
struct Row {
    case: &'static str,
    region: &'static str,
}

/// The rows: the Region whose location constraint `CreateBucket` leaves implicit, another of the
/// same partition, and two on other continents.
const ROWS: [Row; 4] = [
    Row {
        case: "the Region a bucket's location constraint is implicit in",
        region: "us-east-1",
    },
    Row {
        case: "another Region of the same partition",
        region: "us-west-2",
    },
    Row {
        case: "a Region on another continent",
        region: "eu-central-1",
    },
    Row {
        case: "a Region south of the equator",
        region: "ap-southeast-2",
    },
];

/// The names one row's resources are declared under, each carrying the row's Region so two rows
/// never read each other's records.
struct Names {
    stack: String,
    bucket: String,
    role: String,
    function: String,
    log_group: String,
    alarm: String,
}

impl Names {
    fn of(region: &str) -> Self {
        Self {
            stack: format!("search-indexing-{region}"),
            bucket: format!("search-source-{region}"),
            role: format!("search-indexer-{region}"),
            function: format!("search-indexer-{region}"),
            log_group: format!("/aws/lambda/search-indexer-{region}"),
            alarm: format!("search-indexer-errors-{region}"),
        }
    }
}

/// The template one row deploys: the source bucket the pipeline indexes from, the execution
/// role, the indexing function, its log group and the alarm over the function's errors.
fn template(names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "SourceBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": names.bucket},
            },
            "IndexerRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": names.role,
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
            "IndexerFunction": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": names.function,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": ["IndexerRole", "Arn"]},
                    "Code": {"ZipFile": HANDLER_SOURCE},
                },
            },
            "IndexerLogs": {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {
                    "LogGroupName": names.log_group,
                    "RetentionInDays": RETENTION_IN_DAYS,
                },
            },
            "IndexerErrors": {
                "Type": "AWS::CloudWatch::Alarm",
                "Properties": {
                    "AlarmName": names.alarm,
                    "Namespace": "AWS/Lambda",
                    "MetricName": "Errors",
                    "Statistic": "Sum",
                    "Dimensions": [{"Name": "FunctionName", "Value": names.function}],
                    "Period": ALARM_PERIOD,
                    "EvaluationPeriods": ALARM_EVALUATION_PERIODS,
                    "Threshold": 1,
                    "ComparisonOperator": "GreaterThanOrEqualToThreshold",
                },
            },
        },
        "Outputs": {"SourceBucketName": {"Value": {"Ref": "SourceBucket"}}},
    })
    .to_string()
}

/// One request signed for `region`'s endpoint of `signing_name`, the way a client's SDK signs
/// one: the status, the response headers and the body.
///
/// The callers of this target sign for the suite's own fixed Region (`harness::call`,
/// `stack_resource_provisioning::s3`, `hotswapped_function_code::lambda`), and what this suite
/// reads is each service IN THE ROW'S REGION — so the Region is a parameter here, and every
/// read below goes through this one convention rather than spelling a signed request again.
///
/// `pub(crate)` so the sibling suites that read ANOTHER service in the row's own Region reach it
/// through this one convention too — the API Gateway read of
/// `edge_and_api_estate_in_the_stacks_region` among them, beside the Amazon S3 and awsJson
/// callers below.
pub(crate) async fn signed(
    router: &MultiServiceRouter,
    region: &str,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: &[u8],
) -> (u16, http::HeaderMap, Vec<u8>) {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host.as_str())
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, value.as_str());
    }
    let request = builder
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    (parts.status.as_u16(), parts.headers, body.to_vec())
}

/// One Amazon S3 request at `region`'s endpoint: the status, the headers and the body as text.
///
/// `pub(crate)` so the sibling suite that deploys the scheduled-ECS-task estate over the same
/// Region span (`scheduled_ecs_task_estate_in_the_stacks_region.rs`) addresses Amazon S3
/// through this one convention rather than spelling a signed request again.
pub(crate) async fn s3_at(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, http::HeaderMap, String) {
    let (status, headers, answered) = signed(router, region, "s3", method, path, &[], body).await;
    (
        status,
        headers,
        String::from_utf8_lossy(&answered).to_string(),
    )
}

/// One awsJson call at `region`'s endpoint of `signing_name`: the status and the parsed answer.
///
/// `pub(crate)` for the reason [`s3_at`] is.
pub(crate) async fn json_at(
    router: &MultiServiceRouter,
    region: &str,
    signing_name: &str,
    media_type: &str,
    target: &str,
    request: &Value,
) -> (u16, Value) {
    let (status, _headers, body) = signed(
        router,
        region,
        signing_name,
        "POST",
        "/",
        &[
            ("content-type", media_type.to_string()),
            ("x-amz-target", target.to_string()),
        ],
        request.to_string().as_bytes(),
    )
    .await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// One AWS Lambda read over its restJson1 wire at `region`'s endpoint.
async fn lambda_at(router: &MultiServiceRouter, region: &str, path: &str) -> (u16, Value) {
    let (status, _headers, body) = signed(
        router,
        region,
        "lambda",
        "GET",
        path,
        &[("content-type", "application/json".to_string())],
        b"",
    )
    .await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// The awsJson version and service shape Amazon CloudWatch Logs's model declares (`awsJson1_1`,
/// `Logs_20140328`) and Amazon CloudWatch's (`awsJson1_0`,
/// `GraniteServiceVersion20100801`) — the prefixes their `X-Amz-Target` names an operation
/// under.
const LOGS_JSON: &str = "application/x-amz-json-1.1";
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";
const CLOUDWATCH_JSON: &str = "application/x-amz-json-1.0";
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";

/// The whole rule over one row.
async fn the_pipeline_is_deployed_in(row: &Row) {
    let case = row.case;
    let region = row.region;
    let names = Names::of(region);
    let router = router();

    let (status, created) = call_in(
        &router,
        region,
        "CreateStack",
        &acknowledging_iam(&[
            member("StackName", &names.stack),
            member("TemplateBody", &template(&names)),
        ]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack in {region} must answer 200, got {status} {created}"
    );

    // THE OBSERVABLE: the stack completes. A provider signing for another Region than the
    // stack's would be answered about the address its call reached, and the resource would fail.
    let reached = settled_stack_status(case, &router, region, &names.stack).await;
    let reasons = stack_event_reasons(&router, region, &names.stack).await;
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: the pipeline deployed in {region} must reach {CREATE_COMPLETE}, got \
         {reached} with {reasons:?}"
    );
    for reason in &reasons {
        for answer in WRONG_REGION_ANSWERS {
            assert!(
                !reason.contains(answer),
                "case {case:?}: no resource of a stack deployed in {region} may be answered \
                 {answer}, got {reason:?}"
            );
        }
    }

    // THE BUCKET, where the Region a provider resolved is visible to a client: Amazon S3
    // reports the stack's Region as the bucket's location ("Buckets in Region us-east-1 have a
    // LocationConstraint of null", `GetBucketLocationOutput$LocationConstraint`).
    let (status, _headers, located) =
        s3_at(&router, region, "GET", &format!("/{}?location", names.bucket), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetBucketLocation at {region} must answer 200, got {status} {located}"
    );
    // The element carries the payload's own namespace attribute, so it is read as a BLOCK; a
    // bucket of the Region whose constraint is null reports the empty text.
    let reported = xml_blocks(&located, "LocationConstraint")
        .into_iter()
        .next()
        .unwrap_or_default();
    let expected_location = if region == "us-east-1" { "" } else { region };
    assert_eq!(
        reported, expected_location,
        "case {case:?}: the bucket must be located in {region}, got {located}"
    );

    // ...and it is LIVE there: an object written through that Region's endpoint reads back.
    let path = format!("/{}/{OBJECT_KEY}", names.bucket);
    let (status, _headers, written) =
        s3_at(&router, region, "PUT", &path, OBJECT_BODY).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a write into the bucket at {region} must answer 200, got {status} \
         {written}"
    );
    let (status, _headers, read) = s3_at(&router, region, "GET", &path, b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: a read of that object at {region} must answer 200, got {status} {read}"
    );
    assert_eq!(
        read.as_bytes(),
        OBJECT_BODY,
        "case {case:?}: the object written at {region} must read back, got {read:?}"
    );

    // THE ROLE the function runs as, which IAM holds for the account rather than for a Region.
    let (status, described) = iam(&router, "GetRole", &[("RoleName", names.role.as_str())]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: IAM must hold the role the stack created, got {status} {described}"
    );
    assert_eq!(
        xml_text(&described, "Arn"),
        Some(format!("arn:aws:iam::{ACCOUNT_ID}:role/{}", names.role)),
        "case {case:?}: expected the declared role's own ARN, got {described}"
    );

    // THE FUNCTION, read at the Region's own endpoint: the ARN AWS Lambda reports carries the
    // Region the create was signed for, which is the stack's.
    let (status, configuration) = lambda_at(
        &router,
        region,
        &format!("/2015-03-31/functions/{}/configuration", names.function),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AWS Lambda in {region} must hold the function the stack created, got \
         {status} {configuration}"
    );
    assert_in_region(
        case,
        region,
        "the function's FunctionArn",
        configuration.get("FunctionArn").and_then(Value::as_str),
    );

    // THE LOG GROUP, with the retention the declaration asked for and an ARN of the Region.
    let (status, groups) = json_at(
        &router,
        region,
        "logs",
        LOGS_JSON,
        &format!("{LOGS_TARGET_PREFIX}.DescribeLogGroups"),
        &json!({"logGroupNamePrefix": names.log_group}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeLogGroups in {region} must answer 200, got {status} {groups}"
    );
    let group = groups
        .get("logGroups")
        .and_then(Value::as_array)
        .and_then(|held| {
            held.iter()
                .find(|entry| {
                    entry.get("logGroupName").and_then(Value::as_str) == Some(&names.log_group)
                })
                .cloned()
        })
        .unwrap_or(Value::Null);
    assert_eq!(
        group.get("retentionInDays").and_then(Value::as_i64),
        Some(RETENTION_IN_DAYS),
        "case {case:?}: CloudWatch Logs in {region} must hold the declared group, got {groups}"
    );
    assert_in_region(
        case,
        region,
        "the log group's arn",
        group.get("arn").and_then(Value::as_str),
    );

    // THE ALARM, the last thing the deployment orders behind the bucket.
    let (status, alarms) = json_at(
        &router,
        region,
        "monitoring",
        CLOUDWATCH_JSON,
        &format!("{CLOUDWATCH_TARGET_PREFIX}.DescribeAlarms"),
        &json!({"AlarmNames": [names.alarm], "AlarmTypes": ["MetricAlarm"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAlarms in {region} must answer 200, got {status} {alarms}"
    );
    let held: Vec<Value> = alarms
        .get("MetricAlarms")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        held.len(),
        1,
        "case {case:?}: CloudWatch in {region} must hold exactly the declared alarm, got {held:?}"
    );
    let alarm = held.into_iter().next().unwrap_or(Value::Null);
    assert_eq!(
        (
            alarm.get("Period").and_then(Value::as_i64),
            alarm.get("EvaluationPeriods").and_then(Value::as_i64),
        ),
        (Some(ALARM_PERIOD), Some(ALARM_EVALUATION_PERIODS)),
        "case {case:?}: expected the declared cadence and count, got {alarm}"
    );
    assert_in_region(
        case,
        region,
        "the alarm's AlarmArn",
        alarm.get("AlarmArn").and_then(Value::as_str),
    );
}

/// Assert that `arn` — the identity the owning service reports for a resource — names `region`
/// in its Region field, which is what says the provider's call was made for the stack's own
/// Region.
fn assert_in_region(case: &str, region: &str, what: &str, arn: Option<&str>) {
    let arn = arn.unwrap_or_else(|| panic!("case {case:?}: expected {what} to be reported"));
    let named = arn.split(':').nth(3).unwrap_or_default();
    assert_eq!(
        named, region,
        "case {case:?}: expected {what} to name the Region {region}, got {arn:?}"
    );
}

#[tokio::test]
async fn a_pipeline_deploys_in_whichever_region_the_stack_was_requested_in() {
    for row in &ROWS {
        the_pipeline_is_deployed_in(row).await;
    }
}
