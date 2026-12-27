// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's model monitor configuration slice:
//! `CreateModelMonitorConfig`, the `GetModelMonitorConfig` that replays it,
//! `UpdateModelMonitorConfig`, `DeleteModelMonitorConfig` and the
//! `ListModelMonitorConfigs` that pages over a target's configurations.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: the ARN form
//! for every Region and name shape; the create/get round trip for every monitoring source,
//! each member of the evaluation-configuration union and every tag set;
//! that a create naming no evaluation configuration is refused and stores nothing; that a
//! create whose monitoring source names an endpoint this account does not hold is refused for
//! the source rather than for anything else;
//! that both forms of `ModelMonitorConfigNameOrArn` address the one stored configuration and
//! an ARN naming another Region addresses none; that addressing an identifier nothing was
//! created under is refused as not found by every operation that takes one; that a retried
//! client token answers the result of the call that spent it; that an update replaces only the
//! members it carries and bumps the version; that `Enabled` pauses and resumes only a settled
//! configuration; that a delete is asynchronous and frees the name; and that the listing
//! selects on both halves of the target, orders newest first and pages.
//!
//! Every wait below looks again for the CONDITION under a deadline far longer than the span
//! this state gives the transition, so the suite does not depend on how fast the host runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::inference_deployment_lifecycle::{one_variant_config, primary_container};

/// The canonical account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// `ModelMonitorConfigStatus`'s members this slice reaches.
const STATUS_CREATING: &str = "Creating";
/// See [`STATUS_CREATING`].
const STATUS_ACTIVE: &str = "Active";
/// See [`STATUS_CREATING`]: where `Enabled: false` puts a configuration.
const STATUS_INACTIVE: &str = "Inactive";
/// See [`STATUS_CREATING`]: where a delete puts one until the removal completes.
const STATUS_DELETING: &str = "Deleting";

/// How long a poll keeps looking for a status before it gives up. Far longer than the span
/// the state gives the `Creating` -> `Active` move, so it bounds a broken emulator rather
/// than the condition the test waits for.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits before looking again.
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// One emulator: the shared engine plus the SageMaker service mounted on the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not SigV4; the request below carries a
        // credential scope only so the ARN region is the one the caller signed for.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// Call `target` with a SigV4 credential scope naming `region`.
    async fn call_in(&self, region: &str, target: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("SageMaker.{target}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/sagemaker/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    async fn call(&self, target: &str, body: &Value) -> (u16, Value) {
        self.call_in("us-east-1", target, body).await
    }
}

/// The `__type` an error body carries, with any `namespace#` prefix stripped.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `Message` an error body carries, whichever casing the protocol rendered it in.
fn message_field(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a message member in {body}"))
        .to_string()
}

fn str_field(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {member} in {body}"))
        .to_string()
}

/// The ARN a configuration named `name` carries in `region`, as `ModelMonitorConfigArn`'s
/// modelled pattern spells it.
fn config_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:model-monitor-config/{name}")
}

/// An IAM role ARN satisfying `RoleArn`'s modelled pattern.
fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/{role}")
}

/// `Tags` with `count` distinct key/value pairs.
fn tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "Key": format!("k{index}"), "Value": format!("v{index}") }))
            .collect(),
    )
}

/// One `EvalCriteriaConfig`, whose `EvalCriteriaArn` is the hub-content ARN its modelled
/// pattern requires.
fn eval_criteria(name: &str, sampling_percentage: f64) -> Value {
    json!({
        "EvalCriteriaArn": format!(
            "arn:aws:sagemaker:us-east-1:{ACCOUNT}:hub-content/SageMakerPublicHub/EvalCriteria/{name}"
        ),
        "Sampling": { "SamplingPercentage": sampling_percentage },
    })
}

/// The evaluation configuration a create that names no particular one carries: every create is
/// admitted only with its evaluation configuration resolved to exactly one choice, so a request
/// whose case is about something else still has to carry one.
fn some_evaluation_config() -> Value {
    json!({ "EvalCriteria": eval_criteria("toxicity", 12.5) })
}

/// The model and endpoint configuration every seeded endpoint below deploys. One configuration
/// can back many endpoints, so the rows differ only along the axis under test.
const SEED_MODEL: &str = "monitorSeedModel";
/// See [`SEED_MODEL`].
const SEED_CONFIG: &str = "monitorSeedConfig";

/// Create one SageMaker AI endpoint per name, through the service's OWN create path
/// (`CreateModel` -> `CreateEndpointConfig` -> `CreateEndpoint`), so the endpoints a monitoring
/// source resolves against are endpoints the account really holds rather than records written
/// behind the handlers' backs.
async fn seed_endpoints(emulator: &Emulator, names: &[&str]) {
    for (target, body) in [
        (
            "CreateModel",
            json!({ "ModelName": SEED_MODEL, "PrimaryContainer": primary_container("demo:1") }),
        ),
        (
            "CreateEndpointConfig",
            one_variant_config(SEED_CONFIG, SEED_MODEL),
        ),
    ] {
        let (status, answered) = emulator.call(target, &body).await;
        assert_eq!(status, 200, "expected {target} to answer 200, got {status} {answered}");
    }
    for name in names {
        let (status, answered) = emulator
            .call(
                "CreateEndpoint",
                &json!({ "EndpointName": name, "EndpointConfigName": SEED_CONFIG }),
            )
            .await;
        assert_eq!(
            status, 200,
            "expected the endpoint {name} to be created, got {status} {answered}"
        );
    }
}

/// `GetModelMonitorConfig` for `identifier`, which must answer 200.
async fn read_config(emulator: &Emulator, identifier: &str) -> Value {
    let (status, body) = emulator
        .call(
            "GetModelMonitorConfig",
            &json!({ "ModelMonitorConfigNameOrArn": identifier }),
        )
        .await;
    assert_eq!(status, 200, "expected the read to answer 200, got {status} {body}");
    body
}

/// One row of the round-trip table: a configuration to create, and what addressing it should
/// answer.
struct Row {
    case: &'static str,
    region: &'static str,
    name: &'static str,
    monitoring_source: Value,
    evaluation_config: Option<Value>,
    tags: Option<Value>,
}

fn round_trip_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a SageMaker endpoint, no variant, an Eval Criteria list, no tags",
            region: "us-east-1",
            name: "endpointMonitor",
            monitoring_source: json!({ "SageMakerEndpoint": { "EndpointName": "fraud-ep" } }),
            evaluation_config: Some(json!({
                "EvalCriteriaList": [eval_criteria("toxicity", 100.0)],
            })),
            tags: None,
        },
        Row {
            case: "a SageMaker endpoint variant, one Eval Criteria, one tag",
            region: "eu-west-3",
            name: "Variant-Monitor_1",
            monitoring_source: json!({
                "SageMakerEndpoint": { "EndpointName": "fraud-ep", "VariantName": "AllTraffic" },
            }),
            evaluation_config: Some(json!({ "EvalCriteria": eval_criteria("toxicity", 12.5) })),
            tags: Some(tags(1)),
        },
        Row {
            case: "a Bedrock model with request metadata, an Eval Criteria list, three tags",
            region: "ap-southeast-2",
            name: "bedrockMonitor",
            monitoring_source: json!({
                "BedrockModel": {
                    "ModelId": "anthropic.claude-3-5-sonnet-20240620-v1:0",
                    "RequestMetadata": { "tenant": "blue" },
                },
            }),
            evaluation_config: Some(json!({
                "EvalCriteriaList": [eval_criteria("accuracy", 6.25)],
            })),
            tags: Some(tags(3)),
        },
        Row {
            case: "a Bedrock model, no metadata, one Eval Criteria, an empty tag list",
            region: "us-west-2",
            name: "b",
            monitoring_source: json!({ "BedrockModel": { "ModelId": "amazon.titan-text-v1" } }),
            evaluation_config: Some(json!({ "EvalCriteria": eval_criteria("accuracy", 0.5) })),
            tags: Some(tags(0)),
        },
    ]
}

impl Row {
    /// The `CreateModelMonitorConfig` request this row describes.
    fn create_request(&self) -> Value {
        let mut request = json!({
            "ModelMonitorConfigName": self.name,
            "MonitoringSource": self.monitoring_source,
            "ScheduleConfig": { "ScheduleExpression": "rate(1 hour)" },
            "RoleArn": role_arn("SageMakerMonitor"),
        });
        if let Some(evaluation_config) = &self.evaluation_config {
            request["EvaluationConfig"] = evaluation_config.clone();
        }
        if let Some(tags) = &self.tags {
            request["Tags"] = tags.clone();
        }
        request
    }
}

/// What `GetModelMonitorConfig` answers is exactly what the create stored: the minted ARN,
/// the name, the monitoring source and evaluation settings as sent, the schedule, the role,
/// the first version, the transient status the service stands a configuration up in, and the
/// two instants — for every monitoring source and every combination of the optional members.
#[tokio::test]
async fn get_replays_what_the_create_stored() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep"]).await;
    for row in round_trip_rows() {
        let case = row.case;
        let expected_arn = config_arn(row.region, row.name);

        let (status, created) = emulator
            .call_in(row.region, "CreateModelMonitorConfig", &row.create_request())
            .await;
        assert_eq!(status, 200, "case {case:?}: expected the create to answer 200, got {status} {created}");
        assert_eq!(
            str_field(&created, "ModelMonitorConfigArn"),
            expected_arn,
            "case {case:?}: expected the minted ARN {expected_arn}, got {created}"
        );

        let (status, read) = emulator
            .call_in(
                row.region,
                "GetModelMonitorConfig",
                &json!({ "ModelMonitorConfigNameOrArn": row.name }),
            )
            .await;
        assert_eq!(status, 200, "case {case:?}: expected the read to answer 200, got {status} {read}");
        assert_eq!(
            str_field(&read, "ModelMonitorConfigArn"),
            expected_arn,
            "case {case:?}: expected the read to report ARN {expected_arn}, got {read}"
        );
        assert_eq!(
            str_field(&read, "ModelMonitorConfigName"),
            row.name,
            "case {case:?}: expected the read to report name {}, got {read}",
            row.name
        );
        assert_eq!(
            read.get("MonitoringSource"),
            Some(&row.monitoring_source),
            "case {case:?}: expected the monitoring source the create sent, got {read}"
        );
        assert_eq!(
            read.get("EvaluationConfig"),
            row.evaluation_config.as_ref(),
            "case {case:?}: expected the evaluation settings the create sent, got {read}"
        );
        assert_eq!(
            read.get("ScheduleConfig"),
            Some(&json!({ "ScheduleExpression": "rate(1 hour)" })),
            "case {case:?}: expected the schedule the create sent, got {read}"
        );
        assert_eq!(
            str_field(&read, "RoleArn"),
            role_arn("SageMakerMonitor"),
            "case {case:?}: expected the role the create sent, got {read}"
        );
        assert_eq!(
            read.get("Version").and_then(Value::as_i64),
            Some(1),
            "case {case:?}: expected a configuration nothing updated to report version 1, got {read}"
        );
        assert_eq!(
            str_field(&read, "Status"),
            STATUS_CREATING,
            "case {case:?}: expected a configuration read straight after its create to report \
             {STATUS_CREATING}, got {read}"
        );
        assert!(
            read.get("StatusReason").is_none(),
            "case {case:?}: expected no StatusReason on a configuration that did not fail, got {read}"
        );
        let created_at = read
            .get("CreatedAt")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case:?}: expected a CreatedAt instant in {read}"));
        let updated_at = read
            .get("UpdatedAt")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case:?}: expected an UpdatedAt instant in {read}"));
        assert!(
            created_at > 0.0,
            "case {case:?}: expected CreatedAt past the epoch, got {created_at}"
        );
        assert_eq!(
            created_at, updated_at,
            "case {case:?}: expected UpdatedAt to equal CreatedAt on a configuration nothing \
             updated, got {updated_at}"
        );

        // Both forms of `ModelMonitorConfigNameOrArn` address the one stored configuration.
        let (status, by_arn) = emulator
            .call_in(
                row.region,
                "GetModelMonitorConfig",
                &json!({ "ModelMonitorConfigNameOrArn": expected_arn }),
            )
            .await;
        assert_eq!(status, 200, "case {case:?}: expected the ARN form to answer 200, got {status} {by_arn}");
        assert_eq!(
            by_arn, read,
            "case {case:?}: expected the ARN form to report the same configuration as the name \
             form, got {by_arn}"
        );
    }
}

/// An identifier naming no configuration this account holds is refused as not found by every
/// operation that addresses one — the read, the update and the delete — for a bare name never
/// created, an ARN of this Region, an ARN of another Region or another account, and a name
/// created in another Region. The message quotes the identifier the caller sent, so a consumer
/// can cut it back out.
#[tokio::test]
async fn reading_an_unknown_configuration_is_refused_as_not_found() {
    let emulator = Emulator::new();
    let (status, _) = emulator
        .call(
            "CreateModelMonitorConfig",
            &json!({
                "ModelMonitorConfigName": "known",
                "MonitoringSource": { "BedrockModel": { "ModelId": "amazon.titan-text-v1" } },
                "EvaluationConfig": some_evaluation_config(),
                "ScheduleConfig": { "ScheduleExpression": "cron(0 * * * ? *)" },
                "RoleArn": role_arn("SageMakerMonitor"),
            }),
        )
        .await;
    assert_eq!(status, 200, "the configuration the unknown cases are read against must be created");

    // Each case is one identifier nothing answers to, in the Region it is read in.
    let cases = [
        ("a name never created", "us-east-1", "neverCreated".to_string()),
        ("a one-letter name never created", "us-east-1", "z".to_string()),
        (
            "an ARN of a name never created",
            "us-east-1",
            config_arn("us-east-1", "neverCreated"),
        ),
        (
            "an ARN naming another Region for a configuration that exists",
            "us-east-1",
            config_arn("eu-west-1", "known"),
        ),
        (
            "an ARN naming another account for a configuration that exists",
            "us-east-1",
            "arn:aws:sagemaker:us-east-1:210987654321:model-monitor-config/known".to_string(),
        ),
        ("a name created in another Region", "eu-west-1", "known".to_string()),
    ];
    for (case, region, identifier) in cases {
        // Every operation that ADDRESSES a configuration refuses an identifier naming none,
        // and refuses it the same way: the read, the update and the delete.
        for target in ["GetModelMonitorConfig", "UpdateModelMonitorConfig", "DeleteModelMonitorConfig"] {
            let (status, body) = emulator
                .call_in(
                    region,
                    target,
                    &json!({ "ModelMonitorConfigNameOrArn": identifier }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case:?} on {target}: expected HTTP 400 for {identifier}, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFound",
                "case {case:?} on {target}: expected ResourceNotFound for {identifier}, got {body}"
            );
            let message = message_field(&body);
            assert!(
                message.contains(&identifier),
                "case {case:?} on {target}: expected the message to quote {identifier}, \
                 got {message:?}"
            );
        }
    }

    // The configuration the unknown cases were read against is untouched by any of them.
    let read = read_config(&emulator, "known").await;
    assert_eq!(
        str_field(&read, "ModelMonitorConfigName"),
        "known",
        "expected the stored configuration to survive every refused call, got {read}"
    );
}

/// A name this account already holds is refused rather than overwritten, and the
/// configuration stored under it is untouched by the refused call.
#[tokio::test]
async fn creating_a_name_already_in_use_is_refused() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["first-ep", "second-ep"]).await;
    let first = json!({
        "ModelMonitorConfigName": "taken",
        "MonitoringSource": { "SageMakerEndpoint": { "EndpointName": "first-ep" } },
        "EvaluationConfig": some_evaluation_config(),
        "ScheduleConfig": { "ScheduleExpression": "rate(1 hour)" },
        "RoleArn": role_arn("First"),
    });
    let (status, _) = emulator.call("CreateModelMonitorConfig", &first).await;
    assert_eq!(status, 200, "the first create of the name must be accepted");

    let (status, body) = emulator
        .call(
            "CreateModelMonitorConfig",
            &json!({
                "ModelMonitorConfigName": "taken",
                "MonitoringSource": { "SageMakerEndpoint": { "EndpointName": "second-ep" } },
                "EvaluationConfig": some_evaluation_config(),
                "ScheduleConfig": { "ScheduleExpression": "rate(2 hours)" },
                "RoleArn": role_arn("Second"),
            }),
        )
        .await;
    assert_eq!(status, 400, "expected HTTP 400 for a name already in use, got {status} {body}");
    assert_eq!(
        error_code(&body),
        "ResourceInUse",
        "expected ResourceInUse for a name already in use, got {body}"
    );

    let (status, read) = emulator
        .call(
            "GetModelMonitorConfig",
            &json!({ "ModelMonitorConfigNameOrArn": "taken" }),
        )
        .await;
    assert_eq!(status, 200, "expected the stored configuration to still be readable, got {read}");
    assert_eq!(
        read.get("MonitoringSource"),
        Some(&json!({ "SageMakerEndpoint": { "EndpointName": "first-ep" } })),
        "expected the refused create to leave the stored configuration alone, got {read}"
    );
    assert_eq!(
        str_field(&read, "RoleArn"),
        role_arn("First"),
        "expected the refused create to leave the stored role alone, got {read}"
    );
}

/// The sentence AWS refuses a create that resolves no evaluation configuration with. All fixed
/// text: what is wrong with the request is the ABSENCE of a member, so there is nothing of it
/// to quote.
const NO_EVALUATION_CONFIG: &str = "Exactly one of EvaluationConfig or DataDriftConfig is required";

/// A monitor configuration is admitted only with its evaluation configuration resolved to
/// exactly one choice, so a create that names none at all is refused with HTTP 400
/// `ValidationException` and writes nothing — whatever else the request carries.
#[tokio::test]
async fn a_create_that_resolves_no_evaluation_configuration_is_refused() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep"]).await;

    // Each row is one create carrying no evaluation configuration, differing along what the
    // rule generalises over: the monitoring source, the Region, the name's shape, and the
    // optional members (a variant, tags, an idempotency token).
    let rows = [
        (
            "a SageMaker endpoint, nothing optional",
            "us-east-1",
            json!({
                "ModelMonitorConfigName": "noEvaluation",
                "MonitoringSource": { "SageMakerEndpoint": { "EndpointName": "fraud-ep" } },
                "ScheduleConfig": { "ScheduleExpression": "rate(1 hour)" },
                "RoleArn": role_arn("SageMakerMonitor"),
            }),
        ),
        (
            "a SageMaker endpoint variant with tags, in another Region",
            "eu-west-3",
            json!({
                "ModelMonitorConfigName": "N",
                "MonitoringSource": {
                    "SageMakerEndpoint": { "EndpointName": "fraud-ep", "VariantName": "AllTraffic" },
                },
                "ScheduleConfig": { "ScheduleExpression": "cron(0 * * * ? *)" },
                "RoleArn": role_arn("SageMakerMonitor"),
                "Tags": tags(2),
            }),
        ),
        (
            "a Bedrock model with an idempotency token",
            "ap-southeast-2",
            json!({
                "ModelMonitorConfigName": "bedrock_no-Evaluation1",
                "MonitoringSource": { "BedrockModel": { "ModelId": "amazon.titan-text-v1" } },
                "ScheduleConfig": { "ScheduleExpression": "rate(2 hours)" },
                "RoleArn": role_arn("SageMakerMonitor"),
                "ClientToken": "no-evaluation-token",
            }),
        ),
    ];
    for (case, region, request) in &rows {
        let (status, body) = emulator
            .call_in(region, "CreateModelMonitorConfig", request)
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a create resolving no evaluation \
             configuration, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        assert_eq!(
            message_field(&body),
            NO_EVALUATION_CONFIG,
            "case {case:?}: expected the message {NO_EVALUATION_CONFIG:?}, got {body}"
        );

        // Nothing was admitted: the refused name answers to no configuration at all.
        let name = str_field(request, "ModelMonitorConfigName");
        let (status, read) = emulator
            .call_in(
                region,
                "GetModelMonitorConfig",
                &json!({ "ModelMonitorConfigNameOrArn": name }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the refused name to hold no configuration, got {status} {read}"
        );
        assert_eq!(
            error_code(&read),
            "ResourceNotFound",
            "case {case:?}: expected the refused name to hold no configuration, got {read}"
        );
    }

    // The refusal is about the member, not about the name: the same name is admitted once the
    // request resolves one evaluation configuration — each member of the union in turn.
    for (case, name, evaluation_config) in [
        (
            "one Eval Criteria",
            "resolvedCriteria",
            json!({ "EvalCriteria": eval_criteria("toxicity", 0.01) }),
        ),
        (
            "a list of one Eval Criteria",
            "resolvedCriteriaList",
            json!({ "EvalCriteriaList": [eval_criteria("accuracy", 100.0)] }),
        ),
    ] {
        let mut request = create_for_endpoint(name, "fraud-ep");
        request["EvaluationConfig"] = evaluation_config.clone();
        let (status, created) = emulator.call("CreateModelMonitorConfig", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a create resolving one evaluation configuration to answer \
             200, got {status} {created}"
        );
        let read = read_config(&emulator, name).await;
        assert_eq!(
            read.get("EvaluationConfig"),
            Some(&evaluation_config),
            "case {case:?}: expected the stored configuration to replay the one sent, got {read}"
        );
    }
}

/// The sentence AWS refuses a monitoring source naming an endpoint the account does not hold
/// with. The endpoint name is taken from the request; the rest is fixed text.
fn no_such_endpoint(endpoint_name: &str) -> String {
    format!("Endpoint [{endpoint_name}] does not exist in the caller's account")
}

/// A configuration is admitted only for a source that is THERE to be monitored: a
/// `MonitoringSource.SageMakerEndpoint` naming an endpoint this account does not hold is
/// refused with HTTP 400 `ValidationException` naming that endpoint, before the name of the
/// configuration itself is weighed, and writes nothing.
#[tokio::test]
async fn a_monitoring_source_naming_no_endpoint_of_this_account_is_refused() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep", "retired-ep"]).await;

    // An endpoint the account HELD and has since deleted is one it no longer holds, so the
    // source stops resolving the moment the endpoint is gone.
    let (status, deleted) = emulator
        .call("DeleteEndpoint", &json!({ "EndpointName": "retired-ep" }))
        .await;
    assert_eq!(status, 200, "the endpoint under test must be deletable, got {status} {deleted}");

    // Each row is one monitoring source that resolves to no endpoint, differing along the
    // endpoint name's shape, whether a variant is named, how the name relates to names that do
    // resolve, and the Region the create signs for.
    let rows = [
        ("a name never created", "us-east-1", "absent-ep", "monitorAbsent", json!(null)),
        ("the shortest name there is", "us-east-1", "z", "monitorShortest", json!(null)),
        (
            "a name at the modelled maximum",
            "eu-west-3",
            // `SageMakerEndpointSource$EndpointName` is `len 1..63`
            // (smithy_query shape=SageMakerEndpointSource), so this row sits on the bound.
            "a234567890123456789012345678901234567890123456789012345678901b",
            "monitorLongest",
            json!(null),
        ),
        (
            "an endpoint deleted since",
            "us-east-1",
            "retired-ep",
            "monitorRetired",
            json!(null),
        ),
        (
            "a name that differs from one that resolves",
            "ap-southeast-2",
            "fraud-ep-2",
            "monitorNearMiss",
            json!("AllTraffic"),
        ),
    ];
    for (case, region, endpoint_name, name, variant) in &rows {
        let mut source = json!({ "EndpointName": endpoint_name });
        if let Some(variant) = variant.as_str() {
            source["VariantName"] = json!(variant);
        }
        let mut request = create_for_endpoint(name, endpoint_name);
        request["MonitoringSource"] = json!({ "SageMakerEndpoint": source });
        let (status, body) = emulator
            .call_in(region, "CreateModelMonitorConfig", &request)
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for the endpoint {endpoint_name}, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException for the endpoint {endpoint_name}, got {body}"
        );
        let expected = no_such_endpoint(endpoint_name);
        assert_eq!(
            message_field(&body),
            expected,
            "case {case:?}: expected the message {expected:?}, got {body}"
        );

        // Nothing was admitted for a source that resolves to nothing.
        let (status, read) = emulator
            .call_in(
                region,
                "GetModelMonitorConfig",
                &json!({ "ModelMonitorConfigNameOrArn": name }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the refused name to hold no configuration, got {status} {read}"
        );
        assert_eq!(
            error_code(&read),
            "ResourceNotFound",
            "case {case:?}: expected the refused name to hold no configuration, got {read}"
        );
    }

    // An endpoint the account DOES hold is admitted, and so is a Bedrock model source, which
    // names no endpoint at all.
    for (case, name, source) in [
        (
            "an endpoint this account holds",
            "holdsEndpoint",
            json!({ "SageMakerEndpoint": { "EndpointName": "fraud-ep" } }),
        ),
        (
            "a Bedrock model, which is no endpoint of this account",
            "holdsBedrockModel",
            json!({ "BedrockModel": { "ModelId": "amazon.titan-text-v1" } }),
        ),
    ] {
        let mut request = create_for_endpoint(name, "fraud-ep");
        request["MonitoringSource"] = source.clone();
        let (status, created) = emulator.call("CreateModelMonitorConfig", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a resolving source to answer 200, got {status} {created}"
        );
        let read = read_config(&emulator, name).await;
        assert_eq!(
            read.get("MonitoringSource"),
            Some(&source),
            "case {case:?}: expected the stored configuration to replay the source sent, got {read}"
        );
    }

    // The source is resolved BEFORE the configuration's own name is weighed: a create whose
    // name is already taken AND whose source resolves to nothing is refused for the source,
    // because renaming it could never make it work.
    let (status, body) = emulator
        .call(
            "CreateModelMonitorConfig",
            &create_for_endpoint("holdsEndpoint", "absent-ep"),
        )
        .await;
    assert_eq!(status, 400, "expected HTTP 400 for the taken name and the absent endpoint, got {body}");
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "expected the dangling source to be reported rather than the name conflict, got {body}"
    );
    assert_eq!(
        message_field(&body),
        no_such_endpoint("absent-ep"),
        "expected the message to name the endpoint that does not resolve, got {body}"
    );
}

/// `CreateModelMonitorConfig` "is idempotent. If you retry the request with the same
/// ClientToken, you get the result of the original request": a retry answers the ARN the
/// first call minted and stores nothing further, whichever name it carries, while a create
/// presenting a different token mints its own configuration.
#[tokio::test]
async fn a_retried_client_token_answers_the_original_result() {
    let emulator = Emulator::new();
    let request = |name: &str, token: &str| {
        json!({
            "ModelMonitorConfigName": name,
            "MonitoringSource": { "BedrockModel": { "ModelId": "amazon.titan-text-v1" } },
            "EvaluationConfig": some_evaluation_config(),
            "ScheduleConfig": { "ScheduleExpression": "rate(1 hour)" },
            "RoleArn": role_arn("SageMakerMonitor"),
            "ClientToken": token,
        })
    };

    let (status, first) = emulator
        .call("CreateModelMonitorConfig", &request("tokened", "token-1"))
        .await;
    assert_eq!(status, 200, "expected the first create to answer 200, got {status} {first}");
    let minted = str_field(&first, "ModelMonitorConfigArn");

    // Each case is one retry of that call: the same request, and the same token under another
    // name.
    for (case, retry) in [
        ("the same request again", request("tokened", "token-1")),
        ("the same token under another name", request("otherName", "token-1")),
    ] {
        let (status, body) = emulator.call("CreateModelMonitorConfig", &retry).await;
        assert_eq!(status, 200, "case {case:?}: expected a retry to answer 200, got {status} {body}");
        assert_eq!(
            str_field(&body, "ModelMonitorConfigArn"),
            minted,
            "case {case:?}: expected the retry to answer the ARN the original call minted, got {body}"
        );
    }

    let (status, body) = emulator
        .call(
            "GetModelMonitorConfig",
            &json!({ "ModelMonitorConfigNameOrArn": "otherName" }),
        )
        .await;
    assert_eq!(
        error_code(&body),
        "ResourceNotFound",
        "expected a retry to store no second configuration, got {status} {body}"
    );

    let (status, fresh) = emulator
        .call("CreateModelMonitorConfig", &request("fresh", "token-2"))
        .await;
    assert_eq!(status, 200, "expected a create with a new token to answer 200, got {status} {fresh}");
    assert_eq!(
        str_field(&fresh, "ModelMonitorConfigArn"),
        config_arn("us-east-1", "fresh"),
        "expected a create with a new token to mint its own ARN, got {fresh}"
    );
}

/// The `Creating` -> `Active` move is owed by the CLOCK, not by the read: a configuration
/// read straight after its create is still `Creating`, a caller that keeps looking sees
/// `Active`, and settling it leaves the configuration's own revision trail (`Version`,
/// `UpdatedAt`) and every other member alone.
#[tokio::test]
async fn the_status_settles_on_the_clock() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep"]).await;
    let (status, _) = emulator
        .call(
            "CreateModelMonitorConfig",
            &json!({
                "ModelMonitorConfigName": "settles",
                "MonitoringSource": { "SageMakerEndpoint": { "EndpointName": "fraud-ep" } },
                "EvaluationConfig": some_evaluation_config(),
                "ScheduleConfig": { "ScheduleExpression": "rate(1 hour)" },
                "RoleArn": role_arn("SageMakerMonitor"),
            }),
        )
        .await;
    assert_eq!(status, 200, "the configuration under test must be created");

    let transient = read_config(&emulator, "settles").await;
    assert_eq!(
        str_field(&transient, "Status"),
        STATUS_CREATING,
        "expected the transient status to be observable, got {transient}"
    );

    // Wait for the CONDITION, looking again until it holds or a generous deadline passes.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let settled = loop {
        let body = read_config(&emulator, "settles").await;
        if str_field(&body, "Status") == STATUS_ACTIVE {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "expected the configuration to reach {STATUS_ACTIVE} before the deadline, \
             last read {body}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    };

    assert_eq!(
        settled.get("Version"),
        transient.get("Version"),
        "expected the clock-owed status move to leave Version alone, got {settled}"
    );
    assert_eq!(
        settled.get("UpdatedAt"),
        transient.get("UpdatedAt"),
        "expected the clock-owed status move to leave UpdatedAt alone, got {settled}"
    );
    assert_eq!(
        settled.get("CreatedAt"),
        transient.get("CreatedAt"),
        "expected the clock-owed status move to leave CreatedAt alone, got {settled}"
    );
    assert_eq!(
        settled.get("MonitoringSource"),
        transient.get("MonitoringSource"),
        "expected the clock-owed status move to leave the monitoring source alone, got {settled}"
    );

    // A read makes no further difference: the status stays where the clock put it.
    let again = read_config(&emulator, "settles").await;
    assert_eq!(
        again, settled,
        "expected a later read to report the settled configuration unchanged, got {again}"
    );
}

/// The `Tags` a create carried are reachable through the service's tag surface: `ListTags` on
/// the minted ARN reports them, and `AddTags` adds to the same set — a configuration's tags are
/// not a write the create accepts and no reader can see.
#[tokio::test]
async fn the_tags_a_create_carries_are_reachable_through_the_tag_surface() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep"]).await;
    // Each case is one create and the tag set it should be readable with afterwards.
    let cases = [("tagged", tags(3)), ("untagged", tags(0))];
    for (name, carried) in &cases {
        let mut request = create_for_endpoint(name, "fraud-ep");
        request["Tags"] = carried.clone();
        let (status, created) = emulator.call("CreateModelMonitorConfig", &request).await;
        assert_eq!(status, 200, "case {name:?}: expected the create to answer 200, got {created}");

        let arn = str_field(&created, "ModelMonitorConfigArn");
        let (status, listed) = emulator
            .call("ListTags", &json!({ "ResourceArn": arn }))
            .await;
        assert_eq!(status, 200, "case {name:?}: expected ListTags to answer 200, got {status} {listed}");
        let reported = listed
            .get("Tags")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            &Value::Array(reported),
            carried,
            "case {name:?}: expected ListTags to report the tags the create carried, got {listed}"
        );

        // The same set is what a later `AddTags` adds to.
        let (status, added) = emulator
            .call(
                "AddTags",
                &json!({
                    "ResourceArn": arn,
                    "Tags": [{ "Key": "owner", "Value": "fraud-team" }],
                }),
            )
            .await;
        assert_eq!(status, 200, "case {name:?}: expected AddTags to answer 200, got {status} {added}");
        let (_, listed) = emulator
            .call("ListTags", &json!({ "ResourceArn": arn }))
            .await;
        let keys: Vec<String> = listed
            .get("Tags")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {name:?}: expected a tag list in {listed}"))
            .iter()
            .map(|tag| str_field(tag, "Key"))
            .collect();
        assert!(
            keys.contains(&"owner".to_string()),
            "case {name:?}: expected the added tag beside the carried ones, got {keys:?}"
        );
        assert_eq!(
            keys.len(),
            carried.as_array().map_or(0, Vec::len) + 1,
            "case {name:?}: expected exactly the carried tags plus the added one, got {keys:?}"
        );
    }
}

/// Read `name` again until `GetModelMonitorConfig` reports `wanted`, or a generous deadline
/// passes. The wait is for the CONDITION, never for a fixed time.
async fn poll_until_status(emulator: &Emulator, name: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let body = read_config(emulator, name).await;
        if str_field(&body, "Status") == wanted {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "expected {name} to report {wanted} before the deadline, last read {body}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// The `CreateModelMonitorConfig` request for `name` monitoring `endpoint`.
fn create_for_endpoint(name: &str, endpoint: &str) -> Value {
    json!({
        "ModelMonitorConfigName": name,
        "MonitoringSource": { "SageMakerEndpoint": { "EndpointName": endpoint } },
        "EvaluationConfig": some_evaluation_config(),
        "ScheduleConfig": { "ScheduleExpression": "rate(1 hour)" },
        "RoleArn": role_arn("SageMakerMonitor"),
    })
}

/// An update applies the members it carries and leaves out what it omits — "parameters that
/// you don't specify keep their current values" — bumps the version by one each time and moves
/// `UpdatedAt`, over a table of member combinations.
#[tokio::test]
async fn an_update_replaces_only_the_members_it_carries() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep"]).await;
    let (status, _) = emulator
        .call("CreateModelMonitorConfig", &create_for_endpoint("edit", "fraud-ep"))
        .await;
    assert_eq!(status, 200, "the configuration under test must be created");
    let created = read_config(&emulator, "edit").await;

    // Each row is one update request and the members it is expected to change.
    let rows = [
        (
            "the schedule alone",
            json!({ "ScheduleConfig": { "ScheduleExpression": "rate(2 hours)" } }),
        ),
        ("the role alone", json!({ "RoleArn": role_arn("Rotated") })),
        (
            "the evaluation settings alone",
            json!({ "EvaluationConfig": { "EvalCriteria": eval_criteria("toxicity", 12.5) } }),
        ),
        (
            "the evaluation settings replaced by a list",
            json!({ "EvaluationConfig": { "EvalCriteriaList": [eval_criteria("accuracy", 6.25)] } }),
        ),
        ("nothing at all", json!({})),
    ];
    let mut before = created.clone();
    for (index, (case, change)) in rows.iter().enumerate() {
        let mut request = change.clone();
        request["ModelMonitorConfigNameOrArn"] = json!("edit");
        let (status, answered) = emulator.call("UpdateModelMonitorConfig", &request).await;
        assert_eq!(status, 200, "case {case:?}: expected the update to answer 200, got {status} {answered}");
        let expected_version = index as i64 + 2;
        assert_eq!(
            answered.get("Version").and_then(Value::as_i64),
            Some(expected_version),
            "case {case:?}: expected the version to increment to {expected_version}, got {answered}"
        );
        assert_eq!(
            str_field(&answered, "ModelMonitorConfigArn"),
            config_arn("us-east-1", "edit"),
            "case {case:?}: expected the update to answer the configuration's ARN, got {answered}"
        );

        let read = read_config(&emulator, "edit").await;
        assert_eq!(
            read.get("Version").and_then(Value::as_i64),
            Some(expected_version),
            "case {case:?}: expected the read to report the bumped version, got {read}"
        );
        // Every member the request did NOT carry is what it was before the update.
        for member in ["ScheduleConfig", "RoleArn", "EvaluationConfig", "MonitoringSource"] {
            let expected = if change.get(member).is_some() {
                change.get(member)
            } else {
                before.get(member)
            };
            assert_eq!(
                read.get(member),
                expected,
                "case {case:?}: expected {member} to be {expected:?}, got {read}"
            );
        }
        assert_eq!(
            read.get("CreatedAt"),
            created.get("CreatedAt"),
            "case {case:?}: expected CreatedAt to stay at the create instant, got {read}"
        );
        assert!(
            read.get("UpdatedAt").and_then(Value::as_f64)
                >= created.get("CreatedAt").and_then(Value::as_f64),
            "case {case:?}: expected UpdatedAt to be at or after the create instant, got {read}"
        );
        before = read;
    }
}

/// `Enabled` pauses and resumes a configuration — `false` makes it `Inactive`, `true` makes it
/// `Active` again — and only "when its status is Active or Inactive", so a configuration the
/// service is still standing up answers the modelled `ConflictException` instead.
#[tokio::test]
async fn enabled_pauses_and_resumes_a_settled_configuration() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep"]).await;
    for name in ["pausable", "fresh"] {
        let (status, _) = emulator
            .call("CreateModelMonitorConfig", &create_for_endpoint(name, "fraud-ep"))
            .await;
        assert_eq!(status, 200, "the {name} configuration must be created");
    }

    // A configuration still being created admits neither a pause nor a resume.
    for enabled in [false, true] {
        let (status, body) = emulator
            .call(
                "UpdateModelMonitorConfig",
                &json!({ "ModelMonitorConfigNameOrArn": "fresh", "Enabled": enabled }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case Enabled={enabled} while creating: expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ConflictException",
            "case Enabled={enabled} while creating: expected ConflictException, got {body}"
        );
        assert!(
            message_field(&body).contains(STATUS_CREATING),
            "case Enabled={enabled} while creating: expected the message to name the status in \
             the way, got {:?}",
            message_field(&body)
        );
    }

    // Once the clock has settled it, the pause and the resume both take effect.
    poll_until_status(&emulator, "pausable", STATUS_ACTIVE).await;
    for (enabled, expected) in [(false, STATUS_INACTIVE), (true, STATUS_ACTIVE)] {
        let (status, answered) = emulator
            .call(
                "UpdateModelMonitorConfig",
                &json!({ "ModelMonitorConfigNameOrArn": "pausable", "Enabled": enabled }),
            )
            .await;
        assert_eq!(status, 200, "case Enabled={enabled}: expected 200, got {status} {answered}");
        assert_eq!(
            str_field(&answered, "Status"),
            expected,
            "case Enabled={enabled}: expected the update to answer {expected}, got {answered}"
        );
        let read = read_config(&emulator, "pausable").await;
        assert_eq!(
            str_field(&read, "Status"),
            expected,
            "case Enabled={enabled}: expected the read to report {expected}, got {read}"
        );
    }
}

/// `UpdateModelMonitorConfig` "is idempotent. If you retry the request with the same
/// ClientToken, you get the result of the original request": the retry answers the version the
/// first call produced and bumps nothing, while the next token applies its own change.
#[tokio::test]
async fn a_retried_update_token_answers_the_original_result() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep"]).await;
    let (status, _) = emulator
        .call("CreateModelMonitorConfig", &create_for_endpoint("tokened", "fraud-ep"))
        .await;
    assert_eq!(status, 200, "the configuration under test must be created");

    let request = |token: &str, schedule: &str| {
        json!({
            "ModelMonitorConfigNameOrArn": "tokened",
            "ScheduleConfig": { "ScheduleExpression": schedule },
            "ClientToken": token,
        })
    };

    let (_, first) = emulator
        .call("UpdateModelMonitorConfig", &request("token-1", "rate(2 hours)"))
        .await;
    assert_eq!(
        first.get("Version").and_then(Value::as_i64),
        Some(2),
        "expected the first update to answer version 2, got {first}"
    );

    // A retry of that call — even one carrying a different schedule — answers the original
    // result and applies nothing again.
    for (case, retry) in [
        ("the same request again", request("token-1", "rate(2 hours)")),
        ("the same token with another schedule", request("token-1", "rate(12 hours)")),
    ] {
        let (status, body) = emulator.call("UpdateModelMonitorConfig", &retry).await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {status} {body}");
        assert_eq!(
            body.get("Version"),
            first.get("Version"),
            "case {case:?}: expected the retry to answer the original version, got {body}"
        );
        let read = read_config(&emulator, "tokened").await;
        assert_eq!(
            read.get("ScheduleConfig"),
            Some(&json!({ "ScheduleExpression": "rate(2 hours)" })),
            "case {case:?}: expected the retry to change nothing, got {read}"
        );
    }

    let (_, next) = emulator
        .call("UpdateModelMonitorConfig", &request("token-2", "rate(12 hours)"))
        .await;
    assert_eq!(
        next.get("Version").and_then(Value::as_i64),
        Some(3),
        "expected an update with a new token to bump the version, got {next}"
    );
}

/// Deletion is asynchronous: the configuration reports `Deleting` first, a caller that keeps
/// looking finds it gone, a second delete inside that window is accepted without restarting it,
/// a delete after it is refused as not found, and the name is free to create again.
#[tokio::test]
async fn deletion_is_asynchronous_and_then_the_name_is_free() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep", "other-ep"]).await;
    let (status, _) = emulator
        .call("CreateModelMonitorConfig", &create_for_endpoint("doomed", "fraud-ep"))
        .await;
    assert_eq!(status, 200, "the configuration under test must be created");

    let (status, answered) = emulator
        .call(
            "DeleteModelMonitorConfig",
            &json!({ "ModelMonitorConfigNameOrArn": "doomed" }),
        )
        .await;
    assert_eq!(status, 200, "expected the delete to answer 200, got {status} {answered}");

    let deleting = read_config(&emulator, "doomed").await;
    assert_eq!(
        str_field(&deleting, "Status"),
        STATUS_DELETING,
        "expected the transient delete status to be observable, got {deleting}"
    );

    // The second delete inside the window is accepted — the operation is modelled @idempotent.
    let (status, again) = emulator
        .call(
            "DeleteModelMonitorConfig",
            &json!({ "ModelMonitorConfigNameOrArn": "doomed" }),
        )
        .await;
    assert_eq!(status, 200, "expected a second delete to answer 200, got {status} {again}");

    // Wait for the CONDITION with a READ ONLY — nothing in this loop releases the record — so
    // the re-create below proves the name is free once the removal is due, not merely once
    // another call has swept it.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = emulator
            .call(
                "GetModelMonitorConfig",
                &json!({ "ModelMonitorConfigNameOrArn": "doomed" }),
            )
            .await;
        if status == 400 && error_code(&body) == "ResourceNotFound" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected the configuration to be gone before the deadline, last read {body}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }

    // The name is free the moment the removal is due: the only calls since the delete were
    // reads, so nothing but this create has swept the record.
    let (status, recreated) = emulator
        .call("CreateModelMonitorConfig", &create_for_endpoint("doomed", "other-ep"))
        .await;
    assert_eq!(status, 200, "expected the released name to be creatable again, got {status} {recreated}");

    // A delete of a configuration whose removal is over is refused as not found: the name now
    // belongs to the configuration just created, so the ARN of the released one answers to
    // nothing.
    let (status, body) = emulator
        .call(
            "DeleteModelMonitorConfig",
            &json!({ "ModelMonitorConfigNameOrArn": config_arn("eu-west-1", "doomed") }),
        )
        .await;
    assert_eq!(status, 400, "expected a delete of a released configuration to be refused, got {status} {body}");
    assert_eq!(
        error_code(&body),
        "ResourceNotFound",
        "expected ResourceNotFound for a configuration already removed, got {body}"
    );

    let read = read_config(&emulator, "doomed").await;
    assert_eq!(
        read.get("MonitoringSource"),
        Some(&json!({ "SageMakerEndpoint": { "EndpointName": "other-ep" } })),
        "expected the re-created configuration to be the new one, got {read}"
    );
}

/// `ListModelMonitorConfigs` reports every configuration attached to the target it names —
/// "a target can have more than one configuration" — newest first, pages over them, reports
/// the empty list for a target nothing monitors, and selects on BOTH the target type and the
/// target name.
#[tokio::test]
async fn the_listing_reports_the_configurations_of_one_target_newest_first() {
    let emulator = Emulator::new();
    seed_endpoints(&emulator, &["fraud-ep", "shared-name"]).await;
    // Three configurations on one endpoint, one on another endpoint, one on a Bedrock model
    // whose id is the same string as the second endpoint's name — so a row selected by name
    // alone would be wrong.
    let creates = [
        ("first", json!({ "SageMakerEndpoint": { "EndpointName": "fraud-ep" } })),
        ("second", json!({ "SageMakerEndpoint": { "EndpointName": "fraud-ep" } })),
        ("third", json!({ "SageMakerEndpoint": { "EndpointName": "fraud-ep" } })),
        ("elsewhere", json!({ "SageMakerEndpoint": { "EndpointName": "shared-name" } })),
        ("bedrock", json!({ "BedrockModel": { "ModelId": "shared-name" } })),
    ];
    for (name, source) in &creates {
        let (status, body) = emulator
            .call(
                "CreateModelMonitorConfig",
                &json!({
                    "ModelMonitorConfigName": name,
                    "MonitoringSource": source,
                    "EvaluationConfig": some_evaluation_config(),
                    "ScheduleConfig": { "ScheduleExpression": "rate(1 hour)" },
                    "RoleArn": role_arn("SageMakerMonitor"),
                }),
            )
            .await;
        assert_eq!(status, 200, "the {name} configuration must be created, got {body}");
    }

    // Each case is one target and the configurations it holds, newest first.
    let cases = [
        (
            "an endpoint with three configurations",
            "SageMakerEndpoint",
            "fraud-ep",
            vec!["third", "second", "first"],
        ),
        (
            "an endpoint sharing its name with a Bedrock model id",
            "SageMakerEndpoint",
            "shared-name",
            vec!["elsewhere"],
        ),
        (
            "a Bedrock model sharing its id with an endpoint name",
            "BedrockModel",
            "shared-name",
            vec!["bedrock"],
        ),
        ("an endpoint nothing monitors", "SageMakerEndpoint", "unwatched-ep", vec![]),
        ("a Bedrock model nothing monitors", "BedrockModel", "amazon.titan-text-v1", vec![]),
    ];
    for (case, target_type, target_name, expected) in cases {
        let (status, body) = emulator
            .call(
                "ListModelMonitorConfigs",
                &json!({ "TargetType": target_type, "TargetName": target_name }),
            )
            .await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {status} {body}");
        let summaries = body
            .get("ModelMonitorConfigSummaries")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a summary list in {body}"));
        let listed: Vec<String> = summaries
            .iter()
            .map(|summary| str_field(summary, "ModelMonitorConfigName"))
            .collect();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected {expected:?} newest first, got {listed:?}"
        );
        assert!(
            body.get("NextToken").is_none(),
            "case {case:?}: expected no token where nothing is left, got {body}"
        );
        for summary in summaries {
            let name = str_field(summary, "ModelMonitorConfigName");
            assert_eq!(
                str_field(summary, "ModelMonitorConfigArn"),
                config_arn("us-east-1", &name),
                "case {case:?}: expected the summary to carry the configuration's ARN, got {summary}"
            );
            assert_eq!(
                summary.get("Target"),
                Some(&json!({ "TargetType": target_type, "TargetName": target_name })),
                "case {case:?}: expected the summary to name the target asked for, got {summary}"
            );
            assert!(
                summary.get("CreatedAt").and_then(Value::as_f64).unwrap_or_default() > 0.0,
                "case {case:?}: expected a CreatedAt instant on the summary, got {summary}"
            );
            assert!(
                [STATUS_CREATING, STATUS_ACTIVE].contains(&str_field(summary, "Status").as_str()),
                "case {case:?}: expected the stored status on the summary, got {summary}"
            );
        }
    }

    // The page is capped by `MaxResults`, and the token walks the rest of the result set
    // exactly once.
    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({
            "TargetType": "SageMakerEndpoint",
            "TargetName": "fraud-ep",
            "MaxResults": 1,
        });
        if let Some(token) = &token {
            request["NextToken"] = json!(token);
        }
        let (status, body) = emulator.call("ListModelMonitorConfigs", &request).await;
        assert_eq!(status, 200, "expected a page to answer 200, got {status} {body}");
        let summaries = body
            .get("ModelMonitorConfigSummaries")
            .and_then(Value::as_array)
            .expect("expected a summary list")
            .clone();
        assert!(
            summaries.len() <= 1,
            "expected MaxResults=1 to cap the page, got {body}"
        );
        walked.extend(
            summaries
                .iter()
                .map(|summary| str_field(summary, "ModelMonitorConfigName")),
        );
        token = body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        if token.is_none() {
            break;
        }
        assert!(
            walked.len() <= creates.len(),
            "expected the pages to end rather than repeat, walked {walked:?}"
        );
    }
    assert_eq!(
        walked,
        vec!["third", "second", "first"],
        "expected the pages to walk the target's configurations once, newest first, got {walked:?}"
    );

    // A token this listing never issued names no boundary of the result set.
    let (status, refused) = emulator
        .call(
            "ListModelMonitorConfigs",
            &json!({
                "TargetType": "SageMakerEndpoint",
                "TargetName": "fraud-ep",
                "NextToken": "c2ltMnJlYWwtbmV2ZXItaXNzdWVk",
            }),
        )
        .await;
    assert_eq!(status, 400, "expected an unissued token to be refused, got {status} {refused}");
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "expected ValidationException for an unissued token, got {refused}"
    );
}
