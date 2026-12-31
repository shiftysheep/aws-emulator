// SPDX-License-Identifier: CC0-1.0

//! The documented Config bring-up, from an empty account to a rule's first verdict.
//!
//! The rule pinned here: **a read of Config's discovered-resource inventory observes exactly
//! the resources the request asks about — a read narrowed to resource ids reads those
//! resources alone — so the resource a caller has just created in its own service is
//! reported by the FIRST such read, whatever else the account holds, and the documented
//! bring-up (recorder role, delivery bucket, configuration recorder, delivery channel,
//! evaluator function, Custom Lambda rules) is accepted call by call on the FIRST call.**
//!
//! So nothing below retries a control-plane write: a bring-up a caller drives exactly as the
//! service documents it is taken as it is sent, and the reads that follow it converge with
//! the write that caused them rather than with a later sweep. The verdicts the rules then
//! report are their own evaluator's, delivered with `PutEvaluations` from a handler that runs
//! in process.
//!
//! Config, IAM, Lambda and Amazon S3 are mounted on ONE engine, as `core/router/src/lib.rs`
//! mounts them: the recorder reads the resources it records from the owning service's own
//! API, the evaluator runs in process, and the SDK call its handler makes is dispatched back
//! into this same router.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for. Not `us-east-1`, so the delivery bucket is
/// created with the `CreateBucketConfiguration.LocationConstraint` a bucket outside that
/// Region needs.
pub(crate) const REGION: &str = "us-west-2";

/// Where `CreateFunction` is bound (`POST /2015-03-31/functions`).
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The resource type Config records a Lambda function under — an entry of
/// `com.amazonaws.configservice#ResourceType`, from `smithy_query(query="shape",
/// shape="ResourceType")`.
pub(crate) const FUNCTION_RESOURCE_TYPE: &str = "AWS::Lambda::Function";

/// The resource type Config records an Amazon S3 general purpose bucket under, from the same
/// enum.
pub(crate) const BUCKET_RESOURCE_TYPE: &str = "AWS::S3::Bucket";

/// How long a poll waits for work the clock owes — the function becoming `Active`, the
/// evaluation pass and the delivery its evaluator makes. Many passes' worth of slack, so the
/// deadline is here only so a condition that never holds reports what the read did answer
/// instead of hanging; nothing below asserts on how long anything took.
const BUDGET: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `ComplianceType` the evaluator below delivers, a
/// `com.amazonaws.configservice#ComplianceType` value.
const COMPLIANT: &str = "COMPLIANT";

/// Config, IAM, Lambda and Amazon S3 over one shared engine.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
    callback: smithy_server_runtime::EmbeddedEmulator,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        let callback = smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// An Amazon S3 client over the in-process callback, addressing path style exactly as the
    /// recorder's own client does.
    pub(crate) fn s3(&self) -> aws_sdk_s3::Client {
        let config = aws_sdk_s3::Config::builder()
            .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
            .region(aws_sdk_s3::config::Region::new(REGION.to_string()))
            .endpoint_url(format!("https://s3.{REGION}.amazonaws.com"))
            .force_path_style(true)
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(aws_sdk_s3::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_s3::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_s3::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_s3::Client::from_conf(config)
    }

    /// An IAM client over the in-process callback.
    pub(crate) fn iam(&self) -> aws_sdk_iam::Client {
        service_common::iam_client::iam_client_through(&self.callback, REGION)
    }

    /// One Config call (`awsJson1_1`), as its HTTP status and parsed body.
    pub(crate) async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/config/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=deadbeef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("config.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("StarlingDoveService.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// A Config call that has to be accepted AS IT WAS SENT: the assertion names the call and
    /// what the service answered, so a refusal a client would have retried fails here instead.
    pub(crate) async fn accepted(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must be accepted on the first call, got {status} \
             with {parsed}"
        );
        parsed
    }

    /// One Lambda `restJson1` call, as its status and parsed body.
    pub(crate) async fn lambda(
        &self,
        method: &str,
        uri: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        let payload = body
            .map(|value| value.to_string().into_bytes())
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("lambda.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/lambda/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(payload))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create `bucket` in [`REGION`], the way a caller outside `us-east-1` creates one.
    pub(crate) async fn create_bucket(&self, case: &str, bucket: &str) {
        self.s3()
            .create_bucket()
            .bucket(bucket)
            .create_bucket_configuration(
                aws_sdk_s3::types::CreateBucketConfiguration::builder()
                    .location_constraint(aws_sdk_s3::types::BucketLocationConstraint::from(REGION))
                    .build(),
            )
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: creating {bucket} must succeed, got {error:?}")
            });
    }

    /// The `(resourceType, resourceId)` pairs one discovered-resource read reports.
    pub(crate) async fn discovered(&self, case: &str, request: &Value) -> Vec<(String, String)> {
        let body = self.accepted(case, "ListDiscoveredResources", request).await;
        body["resourceIdentifiers"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected resourceIdentifiers, got {body}")
            })
            .iter()
            .map(|identifier| {
                (
                    identifier["resourceType"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    identifier["resourceId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect()
    }

    /// What Config has DISCOVERED of one resource type, read without observing anything
    /// itself: `GetDiscoveredResourceCounts` reports the inventory as it stands, so it says
    /// what the reads before it recorded.
    pub(crate) async fn discovered_counts(&self, case: &str, resource_type: &str) -> i64 {
        let body = self
            .accepted(
                case,
                "GetDiscoveredResourceCounts",
                &json!({ "resourceTypes": [resource_type] }),
            )
            .await;
        body["totalDiscoveredResources"].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: expected totalDiscoveredResources, got {body}")
        })
    }
}

/// The evaluator every rule below is pointed at: it reads the invoking event and the rule
/// parameters Config handed it and delivers ONE evaluation back with `PutEvaluations`,
/// spending the `resultToken` of that invocation and annotating the verdict with the marker
/// its own rule's `InputParameters` carries.
const EVALUATOR_SOURCE: &str = r#"
import json

import boto3

CONFIG = boto3.client("config")


def lambda_handler(event, context):
    token = event["resultToken"]
    invoking = json.loads(event["invokingEvent"])
    parameters = json.loads(event.get("ruleParameters") or "{}")
    item = invoking.get("configurationItem")
    if item is None:
        resource_type = "AWS::::Account"
        resource_id = event["accountId"]
    else:
        resource_type = item["resourceType"]
        resource_id = item["resourceId"]
    CONFIG.put_evaluations(
        Evaluations=[
            {
                "ComplianceResourceType": resource_type,
                "ComplianceResourceId": resource_id,
                "ComplianceType": "COMPLIANT",
                "Annotation": parameters["marker"],
                "OrderingTimestamp": 0,
            }
        ],
        ResultToken=token,
    )
    return {"delivered": "COMPLIANT"}
"#;

/// The trust policy a role assumed by `service` carries.
fn trusts(service: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": service },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// An identity policy allowing `actions` on every resource.
fn allows(actions: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": actions,
            "Resource": "*",
        }],
    })
    .to_string()
}

/// The bucket policy `PutDeliveryChannel` requires of the bucket a channel delivers into:
/// `s3:GetBucketAcl` and `s3:ListBucket` on the bucket and `s3:PutObject` under
/// `AWSLogs/<account>/`, each granted to the Config service principal and conditioned on the
/// delivering account.
fn delivery_bucket_policy(bucket: &str, account: &str) -> String {
    let statement = |sid: &str, action: &str, resource: String| {
        json!({
            "Sid": sid,
            "Effect": "Allow",
            "Principal": { "Service": "config.amazonaws.com" },
            "Action": action,
            "Resource": resource,
            "Condition": { "StringEquals": { "AWS:SourceAccount": account } },
        })
    };
    json!({
        "Version": "2012-10-17",
        "Statement": [
            statement(
                "AWSConfigBucketPermissionsCheck",
                "s3:GetBucketAcl",
                format!("arn:aws:s3:::{bucket}"),
            ),
            statement(
                "AWSConfigBucketExistenceCheck",
                "s3:ListBucket",
                format!("arn:aws:s3:::{bucket}"),
            ),
            statement(
                "AWSConfigBucketDelivery",
                "s3:PutObject",
                format!("arn:aws:s3:::{bucket}/AWSLogs/{account}/*"),
            ),
        ],
    })
    .to_string()
}

/// The evaluation results one rule reports, as `(ruleName, resourceType, resourceId,
/// complianceType, annotation)` rows.
async fn reported(emulator: &Emulator, case: &str, rule: &str) -> Vec<(String, String, String, String, String)> {
    let body = emulator
        .accepted(
            case,
            "GetComplianceDetailsByConfigRule",
            &json!({ "ConfigRuleName": rule }),
        )
        .await;
    let mut rows: Vec<(String, String, String, String, String)> = body["EvaluationResults"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|result| {
            let qualifier = &result["EvaluationResultIdentifier"]["EvaluationResultQualifier"];
            (
                qualifier["ConfigRuleName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                qualifier["ResourceType"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                qualifier["ResourceId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                result["ComplianceType"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                result["Annotation"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    rows.sort();
    rows
}

/// Read the evaluation results of `rule` until there are `want` of them, and answer them.
///
/// What is waited for is the invocation and the delivery Config owes, never a span: the
/// assertion that fails at the deadline names what the read did report.
async fn await_results(
    emulator: &Emulator,
    case: &str,
    rule: &str,
    want: usize,
) -> Vec<(String, String, String, String, String)> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let rows = reported(emulator, case, rule).await;
        if rows.len() >= want {
            return rows;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {want} evaluation result(s) under {rule}, got {rows:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Drive the whole documented bring-up once over `emulator`, with every resource it creates
/// named after `tag`, and assert what each leg owes: every control-plane write accepted as it
/// was sent, every resource reported by the first discovered-resource read that asks about
/// it, and each rule's own evaluator's verdict carrying that rule's own marker.
async fn bring_up(emulator: &Emulator, case: &str, tag: &str) {
    let account = engine::emulator_account_id();
    let recorder_name = format!("{tag}-recorder");
    let delivery_bucket = format!("{tag}-delivery");
    let evaluator = format!("{tag}-evaluator");
    let subject = format!("{tag}-subject");
    let narrow_rule = format!("{tag}-narrow");
    let wide_rule = format!("{tag}-wide");

    // The role the configuration recorder runs as, and the permissions Config needs through
    // it to read the resources it records.
    let recorder_role = emulator
        .iam()
        .create_role()
        .role_name(format!("{tag}-config-role"))
        .assume_role_policy_document(trusts("config.amazonaws.com"))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: CreateRole must succeed, got {error:?}"))
        .role
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole answers the role"))
        .arn;
    emulator
        .iam()
        .put_role_policy()
        .role_name(format!("{tag}-config-role"))
        .policy_name(format!("{tag}-config-policy"))
        .policy_document(allows(&[
            "lambda:Get*",
            "lambda:List*",
            "s3:Get*",
            "s3:List*",
        ]))
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: PutRolePolicy must succeed, got {error:?}")
        });

    // The bucket the delivery channel delivers into, with the tags and the policy a caller
    // attaches to it.
    emulator.create_bucket(case, &delivery_bucket).await;
    emulator
        .s3()
        .put_bucket_tagging()
        .bucket(&delivery_bucket)
        .tagging(
            aws_sdk_s3::types::Tagging::builder()
                .tag_set(
                    aws_sdk_s3::types::Tag::builder()
                        .key("purpose")
                        .value("config-delivery")
                        .build()
                        .expect("a tag"),
                )
                .build()
                .expect("a tagging"),
        )
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: PutBucketTagging must succeed, got {error:?}")
        });
    emulator
        .s3()
        .put_bucket_policy()
        .bucket(&delivery_bucket)
        .policy(delivery_bucket_policy(&delivery_bucket, account))
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: PutBucketPolicy must succeed, got {error:?}")
        });

    // The recorder, the channel and recording itself — each taken as it was sent.
    emulator
        .accepted(
            case,
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": recorder_name,
                    "roleARN": recorder_role,
                    "recordingGroup": {
                        "allSupported": true,
                        "includeGlobalResourceTypes": false,
                    },
                }
            }),
        )
        .await;
    emulator
        .accepted(
            case,
            "PutDeliveryChannel",
            &json!({ "DeliveryChannel": { "s3BucketName": delivery_bucket } }),
        )
        .await;
    // The delivery bucket is removed again before recording starts, so the only buckets the
    // recorder records are the ones this test creates for the rules to evaluate. The
    // writability probe `PutDeliveryChannel` wrote into it is deleted first: Amazon S3
    // refuses to remove a bucket that still holds an object.
    let held = emulator
        .s3()
        .list_objects_v2()
        .bucket(&delivery_bucket)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: listing the delivery bucket must succeed, got {error:?}")
        });
    for object in held.contents() {
        let Some(key) = object.key() else {
            continue;
        };
        emulator
            .s3()
            .delete_object()
            .bucket(&delivery_bucket)
            .key(key)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: removing {key} must succeed, got {error:?}")
            });
    }
    emulator
        .s3()
        .delete_bucket()
        .bucket(&delivery_bucket)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: removing the delivery bucket must succeed, got {error:?}")
        });
    emulator
        .accepted(
            case,
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": recorder_name }),
        )
        .await;

    // The evaluator: its execution role, the function itself, and Config's permission to
    // invoke it.
    emulator
        .iam()
        .create_role()
        .role_name(format!("{tag}-evaluator-role"))
        .assume_role_policy_document(trusts("lambda.amazonaws.com"))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: CreateRole must succeed, got {error:?}"));
    emulator
        .iam()
        .put_role_policy()
        .role_name(format!("{tag}-evaluator-role"))
        .policy_name(format!("{tag}-evaluator-policy"))
        .policy_document(allows(&["config:PutEvaluations"]))
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: PutRolePolicy must succeed, got {error:?}")
        });
    let (status, created) = emulator
        .lambda(
            "POST",
            FUNCTIONS_URI,
            Some(&json!({
                "FunctionName": evaluator,
                "Role": format!("arn:aws:iam::{account}:role/{tag}-evaluator-role"),
                "Runtime": "python3.13",
                "Handler": "lambda_function.lambda_handler",
                "Timeout": 30,
                "Code": {
                    "ZipFile": base64::engine::general_purpose::STANDARD.encode(
                        crate::custom_lambda_rule_evaluation::package(EVALUATOR_SOURCE),
                    ),
                },
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateFunction must be accepted on the first call, got {status} \
         with {created}"
    );
    let function_arn = created["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no FunctionArn in {created}"))
        .to_string();
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, read) = emulator
            .lambda(
                "GET",
                &format!("{FUNCTIONS_URI}/{evaluator}/configuration"),
                None,
            )
            .await;
        if status == 200 && read["State"] == json!("Active") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the evaluator to become Active, got {status} with {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let (status, granted) = emulator
        .lambda(
            "POST",
            &format!("{FUNCTIONS_URI}/{evaluator}/policy"),
            Some(&json!({
                "StatementId": "AllowExecutionFromConfig",
                "Action": "lambda:InvokeFunction",
                "Principal": "config.amazonaws.com",
                "SourceAccount": account,
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: AddPermission must be accepted on the first call, got {status} \
         with {granted}"
    );

    // The subject the rules judge, created through S3's own API.
    emulator.create_bucket(case, &subject).await;

    // Each resource is reported by the FIRST read that asks about it: a read narrowed to a
    // resource id observes that resource for itself before it answers.
    for (resource_type, resource_id) in [
        (FUNCTION_RESOURCE_TYPE, evaluator.as_str()),
        (BUCKET_RESOURCE_TYPE, subject.as_str()),
    ] {
        let listed = emulator
            .discovered(
                case,
                &json!({ "resourceType": resource_type, "resourceIds": [resource_id] }),
            )
            .await;
        assert_eq!(
            listed,
            vec![(resource_type.to_string(), resource_id.to_string())],
            "case {case:?}: the first discovered-resource read about {resource_id} must \
             report it, got {listed:?}"
        );
    }

    // Two Custom Lambda rules over one evaluator: one scoped to the function's type alone,
    // one to both types, each carrying its own marker.
    for (rule, types) in [
        (narrow_rule.as_str(), vec![FUNCTION_RESOURCE_TYPE]),
        (
            wide_rule.as_str(),
            vec![FUNCTION_RESOURCE_TYPE, BUCKET_RESOURCE_TYPE],
        ),
    ] {
        emulator
            .accepted(
                case,
                "PutConfigRule",
                &json!({
                    "ConfigRule": {
                        "ConfigRuleName": rule,
                        "Scope": { "ComplianceResourceTypes": types },
                        "InputParameters": json!({ "marker": rule }).to_string(),
                        "Source": {
                            "Owner": "CUSTOM_LAMBDA",
                            "SourceIdentifier": function_arn,
                            "SourceDetails": [{
                                "EventSource": "aws.config",
                                "MessageType": "ConfigurationItemChangeNotification",
                            }],
                        },
                    }
                }),
            )
            .await;
    }

    // Each rule holds the verdicts its OWN evaluator delivered, about the resources its own
    // scope covers, annotated with its own marker: one evaluator shared by two rules files
    // each verdict under the rule whose invocation carried it, and the rule scoped to the
    // function's type alone never judges a recorded bucket.
    let narrow = await_results(emulator, case, &narrow_rule, 1).await;
    assert!(
        narrow.contains(&(
            narrow_rule.clone(),
            FUNCTION_RESOURCE_TYPE.to_string(),
            evaluator.clone(),
            COMPLIANT.to_string(),
            narrow_rule.clone(),
        )),
        "case {case:?}: {narrow_rule} must hold its own evaluator's verdict about \
         {evaluator}, got {narrow:?}"
    );
    for row in &narrow {
        assert_eq!(
            (row.1.as_str(), row.4.as_str()),
            (FUNCTION_RESOURCE_TYPE, narrow_rule.as_str()),
            "case {case:?}: every verdict under {narrow_rule} is about a \
             {FUNCTION_RESOURCE_TYPE} and carries that rule's own marker, got {row:?}"
        );
    }

    let wide = await_results(emulator, case, &wide_rule, 2).await;
    for resource in [
        (FUNCTION_RESOURCE_TYPE, evaluator.clone()),
        (BUCKET_RESOURCE_TYPE, subject.clone()),
    ] {
        assert!(
            wide.contains(&(
                wide_rule.clone(),
                resource.0.to_string(),
                resource.1.clone(),
                COMPLIANT.to_string(),
                wide_rule.clone(),
            )),
            "case {case:?}: {wide_rule} must hold its own evaluator's verdict about {:?}, \
             got {wide:?}",
            resource
        );
    }
    for row in &wide {
        assert_eq!(
            row.4.as_str(),
            wide_rule.as_str(),
            "case {case:?}: every verdict under {wide_rule} carries that rule's own marker, \
             got {row:?}"
        );
    }
}

/// Clear the per-Region singletons an account already holds — the configuration recorder and
/// the delivery channel — the way a caller that is about to put its own does: read what is
/// there, stop the recorder, then delete both. Each call is taken as it was sent.
async fn clear_singletons(emulator: &Emulator, case: &str) {
    let recorders = emulator
        .accepted(case, "DescribeConfigurationRecorders", &json!({}))
        .await;
    emulator
        .accepted(case, "DescribeConfigurationRecorderStatus", &json!({}))
        .await;
    emulator
        .accepted(case, "DescribeDeliveryChannels", &json!({}))
        .await;
    for recorder in recorders["ConfigurationRecorders"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let name = recorder["name"].as_str().unwrap_or_default().to_string();
        emulator
            .accepted(
                case,
                "StopConfigurationRecorder",
                &json!({ "ConfigurationRecorderName": name }),
            )
            .await;
        emulator
            .accepted(
                case,
                "DeleteConfigurationRecorder",
                &json!({ "ConfigurationRecorderName": name }),
            )
            .await;
    }
    let channels = emulator
        .accepted(case, "DescribeDeliveryChannels", &json!({}))
        .await;
    for channel in channels["DeliveryChannels"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let name = channel["name"].as_str().unwrap_or_default().to_string();
        emulator
            .accepted(
                case,
                "DeleteDeliveryChannel",
                &json!({ "DeliveryChannelName": name }),
            )
            .await;
    }
}

/// The whole documented bring-up over an empty account.
#[tokio::test]
async fn the_documented_bring_up_is_accepted_call_by_call_and_converges() {
    let emulator = Emulator::new();
    bring_up(&emulator, "an empty account", "first").await;
}

/// And again over the SAME account, once the per-Region singletons the first bring-up left
/// behind have been cleared: a caller that brings Config up after another has is not made to
/// retry anything either, and its own resources are discovered and evaluated as the first
/// caller's were — the verdicts of its rules carrying its own markers rather than the earlier
/// rules'.
#[tokio::test]
async fn a_second_bring_up_over_the_same_account_is_accepted_call_by_call_too() {
    let emulator = Emulator::new();
    bring_up(&emulator, "the first bring-up", "first").await;
    clear_singletons(&emulator, "clearing the singletons").await;
    bring_up(&emulator, "a second bring-up", "second").await;
}
