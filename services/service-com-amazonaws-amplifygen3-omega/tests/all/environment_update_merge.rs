// SPDX-License-Identifier: CC0-1.0

//! What `UpdateEnvironment` changes about a stored environment, end to end over the wire.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the `restJson1` protocol, the boundary constraint
//! validation and the handlers all run — and asserts what `GetEnvironment` reports
//! afterwards, which is the only thing a client can see.
//!
//! The rule under test: `UpdateEnvironment` is a PATCH of the environment, so every
//! member the request names replaces the value in force on the stored environment — and so
//! in what the following read reports — while every member it leaves out keeps it. A
//! successful update also ANSWERS with that merged environment's own representation, the
//! member set a read of it reports, so a caller needs no second round trip to see what the
//! merge took.
//!
//! The rows differ along what the rule generalises over: which member is named, which
//! union member a union-typed one carries, whether a delivery destination is turned on or
//! off, and whether a value is stated or cleared.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_amplifygen3_omega::state::{
    waf_log_group_name, ACCESS_LOG_DELIVERY_DISABLED, CLOUD_WATCH_LOGS_DELIVERY_ENABLED,
    DEFAULT_PERMISSION_MODE, FULL_PERMISSION_MODE,
};

/// The refusal this API states for an update that raises the role's permission mode
/// without naming the role it applies to, written out here so the wording is pinned by
/// the test rather than taken from the code under test.
const PERMISSION_MODE_REQUIRES_ROLE_ARN: &str =
    "Setting environmentRolePermissionMode to FULL requires environmentRoleArn in the same \
     request. Add the environment's role ARN and try again.";

/// The Region every call below is signed for, and so the Region segment of every ARN
/// those calls mint.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The name `CreateApp` gives the app's production environment, from
/// `state::default_environment_name`.
const PRODUCTION_ENVIRONMENT: &str = "production";

/// The name `CreateApp` gives the app's preview environment, from the same rule.
const PREVIEW_ENVIRONMENT: &str = "preview";

/// Amplify Gen 3 and CloudWatch Logs over ONE engine, addressed through the production
/// router: the groups a log delivery writes to are created in the store CloudWatch Logs'
/// own readers answer from.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These requests carry an unverifiable placeholder signature: this suite tests the
        // operations, not SigV4.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_amplifygen3_omega::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// One Amplify Gen 3 call: restJson1, addressed by path.
    async fn amplify(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let mut request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://amplifygen3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("amplifygen3.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/amplifygen3/\
                     aws4_request, SignedHeaders=host, Signature=00"
                ),
            );
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let response = self
            .router
            .dispatch(request.body(payload).expect("the request builds"))
            .await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, body)
    }

    /// `CreateApp` with the two default environments, and `Backend` when `with_backend`.
    async fn create_app(&self, app_name: &str, with_backend: bool) -> (u16, Value) {
        let role = json!({"ExecutionRoleArn": role_arn("created")});
        let mut body = json!({
            "AppName": app_name,
            "DefaultEnvironmentsConfiguration": [
                {"EnvironmentType": "PRODUCTION", "EnvironmentPermissionsConfig": role},
                {"EnvironmentType": "PREVIEW", "EnvironmentPermissionsConfig": role},
            ],
            "SourceConfig": {"GitHubSource": {
                "RepositoryUrl": "https://github.com/example/site",
                "ProductionBranch": "main",
            }},
        });
        if with_backend {
            body["Backend"] = json!({});
        }
        self.amplify("POST", "/apps", Some(&body)).await
    }

    /// `UpdateEnvironment`: `PATCH /apps/{AppName}/environments/{EnvironmentName}`.
    async fn update_environment(
        &self,
        app_name: &str,
        environment_name: &str,
        body: &Value,
    ) -> (u16, Value) {
        self.amplify(
            "PATCH",
            &format!("/apps/{app_name}/environments/{environment_name}"),
            Some(body),
        )
        .await
    }

    /// `GetEnvironment`, asserting it answered 200.
    async fn environment(&self, case: &str, app_name: &str, environment_name: &str) -> Value {
        let (status, body) = self
            .amplify(
                "GET",
                &format!("/apps/{app_name}/environments/{environment_name}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetEnvironment must answer 200, got {status} {body:?}"
        );
        body
    }

    /// The log groups `DescribeLogGroups` reports, keyed by name.
    async fn log_groups(&self) -> BTreeMap<String, Value> {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://logs.{REGION}.amazonaws.com/"))
            .header("host", format!("logs.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", "Logs_20140328.DescribeLogGroups")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/logs/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(Bytes::from(json!({}).to_string()))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        body["logGroups"]
            .as_array()
            .map(|groups| {
                groups
                    .iter()
                    .map(|group| {
                        (
                            group["logGroupName"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            group.clone(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// An IAM role an environment can run under. Any value within `EnvironmentRoleArn`'s
/// `@length(min: 20, max: 2048)`.
fn role_arn(suffix: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/amplify-{suffix}")
}

/// A network connector ARN of this service, as `NetworkConnectorArn`'s own `@pattern`
/// writes one (`smithy_query shape=NetworkConnectorArn`).
fn connector_arn(name: &str) -> String {
    format!("arn:aws:amplifygen3:{REGION}:{ACCOUNT}:network-connector/{name}")
}

/// An Amazon S3 bucket ARN, as `S3DeliveryConfigRequest$BucketArn`'s own `@pattern`
/// writes one.
fn bucket_arn(name: &str) -> String {
    format!("arn:aws:s3:::{name}")
}

/// Assert that `body` carries `expected` at each JSON pointer, naming the case and the
/// value actually reported.
fn assert_members(case: &str, body: &Value, expected: &[(&str, Value)]) {
    for (pointer, want) in expected {
        let actual = body.pointer(pointer).cloned().unwrap_or(Value::Null);
        assert_eq!(
            &actual, want,
            "case {case:?}: expected {pointer} to be {want:?}, got {actual:?} in {body:?}"
        );
    }
}

/// One row of the merge table: the case it names, the update it sends, and the members
/// `GetEnvironment` must report afterwards — each a JSON pointer and the value at it.
type MergeRow = (&'static str, Value, Vec<(&'static str, Value)>);

/// One row of the refusal table: the case, the app and environment it addresses, the
/// update it sends, and the status, error code and message it must be refused with.
type RefusalRow = (
    &'static str,
    &'static str,
    &'static str,
    Value,
    u16,
    &'static str,
    Option<&'static str>,
);

/// Every member an `UpdateEnvironment` request names is merged into the stored
/// environment, so the following `GetEnvironment` reports it.
///
/// One app and one environment per row, so a row's update is applied to an environment
/// exactly as `CreateApp` left it.
#[tokio::test]
async fn an_update_merges_every_member_it_names() {
    // Rows differ along which member the request names, which union member a union-typed
    // one carries, and whether a delivery destination is turned on or off.
    let rows: Vec<MergeRow> = vec![
        (
            "the role ARN and the full permission mode together",
            json!({
                "EnvironmentRoleArn": role_arn("updated"),
                "EnvironmentRolePermissionMode": FULL_PERMISSION_MODE,
            }),
            vec![
                ("/EnvironmentRoleArn", json!(role_arn("updated"))),
                ("/EnvironmentRolePermissionMode", json!(FULL_PERMISSION_MODE)),
            ],
        ),
        (
            "the role ARN alone, leaving the mode in force",
            json!({"EnvironmentRoleArn": role_arn("rotated")}),
            vec![
                ("/EnvironmentRoleArn", json!(role_arn("rotated"))),
                (
                    "/EnvironmentRolePermissionMode",
                    json!(DEFAULT_PERMISSION_MODE),
                ),
            ],
        ),
        (
            "the scoped permission mode alone, leaving the role in force",
            json!({"EnvironmentRolePermissionMode": DEFAULT_PERMISSION_MODE}),
            vec![
                ("/EnvironmentRoleArn", json!(role_arn("created"))),
                (
                    "/EnvironmentRolePermissionMode",
                    json!(DEFAULT_PERMISSION_MODE),
                ),
            ],
        ),
        (
            "a Git source naming two branch patterns",
            json!({"SourceConfig": {"GitSource": {
                "BranchMatchPatterns": ["main", "release/*"],
                "DeploymentTriggerEvents": ["PUSH"],
            }}}),
            vec![
                (
                    "/SourceConfig/GitSource/BranchMatchPatterns",
                    json!(["main", "release/*"]),
                ),
                (
                    "/SourceConfig/GitSource/DeploymentTriggerEvents",
                    json!(["PUSH"]),
                ),
            ],
        ),
        (
            "no source at all, which removes the configured repository",
            json!({"SourceConfig": {"NoSource": {}}}),
            vec![("/SourceConfig", Value::Null)],
        ),
        (
            "another gradual rollout preset",
            json!({"GradualRolloutConfig": {"PresetConfig": {"Preset": "LINEAR_10_PERCENT_EVERY_10_MINUTES"}}}),
            vec![(
                "/GradualRolloutConfig/PresetConfig/Preset",
                json!("LINEAR_10_PERCENT_EVERY_10_MINUTES"),
            )],
        ),
        (
            "the web alias routing and skew protection settings",
            json!({"Web": {
                "EnvironmentAliasConfig": {"RoutingMode": "MANUAL"},
                "SkewProtectionConfig": {"Status": "DISABLED", "CookieMaxAgeSeconds": 600},
            }}),
            vec![
                ("/Web/EnvironmentAliasConfig/RoutingMode", json!("MANUAL")),
                ("/Web/SkewProtectionConfig/Status", json!("DISABLED")),
                ("/Web/SkewProtectionConfig/CookieMaxAgeSeconds", json!(600)),
            ],
        ),
        (
            "an access-log delivery to Amazon S3, leaving the CloudWatch Logs one in force",
            json!({"Web": {"AccessLogConfig": {"S3Config": {
                "Status": CLOUD_WATCH_LOGS_DELIVERY_ENABLED,
                "SamplingRate": 25,
                "BucketArn": bucket_arn("access-logs"),
            }}}}),
            vec![
                (
                    "/Web/AccessLogConfig/S3Config/Status",
                    json!(CLOUD_WATCH_LOGS_DELIVERY_ENABLED),
                ),
                ("/Web/AccessLogConfig/S3Config/SamplingRate", json!(25)),
                (
                    "/Web/AccessLogConfig/S3Config/BucketArn",
                    json!(bucket_arn("access-logs")),
                ),
                // The destination the request did NOT name is left exactly as the
                // environment was created with it.
                (
                    "/Web/AccessLogConfig/CloudWatchLogsConfig/Status",
                    json!(CLOUD_WATCH_LOGS_DELIVERY_ENABLED),
                ),
            ],
        ),
        (
            "an access-log delivery turned off",
            json!({"Web": {"AccessLogConfig": {"CloudWatchLogsConfig": {
                "Status": ACCESS_LOG_DELIVERY_DISABLED,
                "SamplingRate": 0,
            }}}}),
            vec![
                (
                    "/Web/AccessLogConfig/CloudWatchLogsConfig/Status",
                    json!(ACCESS_LOG_DELIVERY_DISABLED),
                ),
                (
                    "/Web/AccessLogConfig/CloudWatchLogsConfig/SamplingRate",
                    json!(0),
                ),
            ],
        ),
        (
            "an AWS WAF log delivery to Amazon S3",
            json!({"WafLogConfigs": [{"S3Config": {
                "Status": CLOUD_WATCH_LOGS_DELIVERY_ENABLED,
                "SamplingRate": 100,
                "Scope": "BLOCKED_ONLY",
                "BucketArn": bucket_arn("waf-logs"),
            }}]}),
            vec![
                (
                    "/WafLogConfigs/0/S3Config/Status",
                    json!(CLOUD_WATCH_LOGS_DELIVERY_ENABLED),
                ),
                ("/WafLogConfigs/0/S3Config/SamplingRate", json!(100)),
                ("/WafLogConfigs/0/S3Config/Scope", json!("BLOCKED_ONLY")),
                (
                    "/WafLogConfigs/0/S3Config/BucketArn",
                    json!(bucket_arn("waf-logs")),
                ),
            ],
        ),
        (
            "a network connector on each side",
            json!({"NetworkConfig": {
                "BuildNetworkConnectorArn": connector_arn("build"),
                "ComputeNetworkConnectorArn": connector_arn("compute"),
            }}),
            vec![
                (
                    "/NetworkConfig/BuildNetworkConnectorArn",
                    json!(connector_arn("build")),
                ),
                (
                    "/NetworkConfig/ComputeNetworkConnectorArn",
                    json!(connector_arn("compute")),
                ),
            ],
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, update, expected)) in rows.iter().enumerate() {
        let app_name = format!("merge-{index}");
        let (status, body) = emulator.create_app(&app_name, false).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateApp must answer 200, got {status} {body:?}"
        );
        let (status, body) = emulator
            .update_environment(&app_name, PRODUCTION_ENVIRONMENT, update)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateEnvironment must answer 200, got {status} {body:?}"
        );
        let reported = emulator
            .environment(case, &app_name, PRODUCTION_ENVIRONMENT)
            .await;
        assert_members(case, &reported, expected);
    }
}

/// A member the request leaves out keeps the value in force: a second update changes only
/// what it names, and every other member reads back exactly as the first update left it.
#[tokio::test]
async fn a_member_an_update_omits_is_unchanged() {
    let emulator = Emulator::new();
    let app_name = "unchanged-members";
    let (status, body) = emulator.create_app(app_name, false).await;
    assert_eq!(
        status, 200,
        "CreateApp must answer 200, got {status} {body:?}"
    );

    let first = json!({
        "EnvironmentRoleArn": role_arn("first"),
        "EnvironmentRolePermissionMode": FULL_PERMISSION_MODE,
        "GradualRolloutConfig": {"PresetConfig": {"Preset": "LINEAR_10_PERCENT_EVERY_10_MINUTES"}},
        "Web": {"EnvironmentAliasConfig": {"RoutingMode": "MANUAL"}},
        "NetworkConfig": {"BuildNetworkConnectorArn": connector_arn("build")},
    });
    let (status, body) = emulator
        .update_environment(app_name, PRODUCTION_ENVIRONMENT, &first)
        .await;
    assert_eq!(
        status, 200,
        "the first UpdateEnvironment must answer 200, got {status} {body:?}"
    );
    let after_first = emulator
        .environment("the first update", app_name, PRODUCTION_ENVIRONMENT)
        .await;

    // The second update names ONE member, and the role ARN it names it with is the only
    // thing that may differ afterwards.
    let (status, body) = emulator
        .update_environment(
            app_name,
            PRODUCTION_ENVIRONMENT,
            &json!({"EnvironmentRoleArn": role_arn("second")}),
        )
        .await;
    assert_eq!(
        status, 200,
        "the second UpdateEnvironment must answer 200, got {status} {body:?}"
    );
    let after_second = emulator
        .environment("the second update", app_name, PRODUCTION_ENVIRONMENT)
        .await;

    assert_eq!(
        after_second.pointer("/EnvironmentRoleArn"),
        Some(&json!(role_arn("second"))),
        "case \"the second update\": expected the role ARN it named, got {after_second:?}"
    );
    for (member, held) in after_first
        .as_object()
        .expect("GetEnvironment reports an object")
    {
        // `EnvironmentRoleArn` is what the second update changed, and `UpdatedAt` is when
        // it changed it.
        if member == "EnvironmentRoleArn" || member == "UpdatedAt" {
            continue;
        }
        assert_eq!(
            after_second.get(member),
            Some(held),
            "case {member:?}: a member the second update did not name must be unchanged, \
             got {:?} where {held:?} was in force",
            after_second.get(member)
        );
    }
    // The write is a change, so the instant the environment last changed moved past its
    // creation.
    let created_at = after_second
        .pointer("/CreatedAt")
        .and_then(Value::as_f64)
        .expect("CreatedAt is reported");
    let updated_at = after_second
        .pointer("/UpdatedAt")
        .and_then(Value::as_f64)
        .expect("UpdatedAt is reported");
    assert!(
        updated_at >= created_at,
        "case \"the second update\": expected UpdatedAt at or after CreatedAt, got \
         {updated_at} against {created_at}"
    );
}

/// An AWS WAF log delivery turned on to CloudWatch Logs names the group this service
/// vends for it — and that group EXISTS: `DescribeLogGroups` reports it under the ARN the
/// environment reports.
#[tokio::test]
async fn a_waf_log_delivery_names_a_group_cloud_watch_logs_holds() {
    let emulator = Emulator::new();
    let app_name = "waf-logs";
    let (status, body) = emulator.create_app(app_name, false).await;
    assert_eq!(
        status, 200,
        "CreateApp must answer 200, got {status} {body:?}"
    );

    let (status, body) = emulator
        .update_environment(
            app_name,
            PRODUCTION_ENVIRONMENT,
            &json!({"WafLogConfigs": [{"CloudWatchLogsConfig": {
                "Status": CLOUD_WATCH_LOGS_DELIVERY_ENABLED,
                "SamplingRate": 50,
                "Scope": "ALL_REQUESTS",
            }}]}),
        )
        .await;
    assert_eq!(
        status, 200,
        "UpdateEnvironment must answer 200, got {status} {body:?}"
    );

    let case = "a WAF log delivery to CloudWatch Logs";
    let reported = emulator
        .environment(case, app_name, PRODUCTION_ENVIRONMENT)
        .await;
    let group_name = waf_log_group_name(app_name, PRODUCTION_ENVIRONMENT);
    let groups = emulator.log_groups().await;
    let held = groups.get(&group_name).unwrap_or_else(|| {
        panic!("case {case:?}: CloudWatch Logs must hold {group_name:?}, it holds {groups:?}")
    });
    assert_members(
        case,
        &reported,
        &[
            (
                "/WafLogConfigs/0/CloudWatchLogsConfig/Status",
                json!(CLOUD_WATCH_LOGS_DELIVERY_ENABLED),
            ),
            (
                "/WafLogConfigs/0/CloudWatchLogsConfig/SamplingRate",
                json!(50),
            ),
            (
                "/WafLogConfigs/0/CloudWatchLogsConfig/Scope",
                json!("ALL_REQUESTS"),
            ),
            (
                "/WafLogConfigs/0/CloudWatchLogsConfig/LogGroupArn",
                held["logGroupArn"].clone(),
            ),
        ],
    );
}

/// The backend settings an update names are merged into the environment's backend, which
/// only an environment of an app that HAS a backend has.
#[tokio::test]
async fn backend_settings_are_merged_for_an_app_with_a_backend() {
    let emulator = Emulator::new();
    let app_name = "backed-app";
    let (status, body) = emulator.create_app(app_name, true).await;
    assert_eq!(
        status, 200,
        "CreateApp must answer 200, got {status} {body:?}"
    );

    let case = "backend auth, database and log delivery";
    let (status, body) = emulator
        .update_environment(
            app_name,
            PRODUCTION_ENVIRONMENT,
            &json!({"Backend": {
                "Auth": "{\"loginWith\":\"email\"}",
                "Database": {"MaxBackendCapacityUnits": 8, "BackupRetentionDays": 14},
                "DatabaseLogConfig": {"CloudWatchLogsConfig": {
                    "Status": CLOUD_WATCH_LOGS_DELIVERY_ENABLED,
                    "SamplingRate": 10,
                }},
            }}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateEnvironment must answer 200, got {status} {body:?}"
    );
    let reported = emulator
        .environment(case, app_name, PRODUCTION_ENVIRONMENT)
        .await;
    assert_members(
        case,
        &reported,
        &[
            ("/Backend/Auth", json!("{\"loginWith\":\"email\"}")),
            ("/Backend/Database/MaxBackendCapacityUnits", json!(8)),
            ("/Backend/Database/BackupRetentionDays", json!(14)),
            (
                "/Backend/DatabaseLogConfig/CloudWatchLogsConfig/Status",
                json!(CLOUD_WATCH_LOGS_DELIVERY_ENABLED),
            ),
            (
                "/Backend/DatabaseLogConfig/CloudWatchLogsConfig/SamplingRate",
                json!(10),
            ),
        ],
    );

    // An empty JSON object resets the authentication settings to the defaults, which is
    // the state an environment created without `Auth` is in.
    let case = "the authentication settings reset to the defaults";
    let (status, body) = emulator
        .update_environment(
            app_name,
            PRODUCTION_ENVIRONMENT,
            &json!({"Backend": {"Auth": "{}"}}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateEnvironment must answer 200, got {status} {body:?}"
    );
    let reported = emulator
        .environment(case, app_name, PRODUCTION_ENVIRONMENT)
        .await;
    assert_members(
        case,
        &reported,
        &[
            ("/Backend/Auth", Value::Null),
            // The members this request did not name are unchanged.
            ("/Backend/Database/MaxBackendCapacityUnits", json!(8)),
            (
                "/Backend/DatabaseLogConfig/CloudWatchLogsConfig/SamplingRate",
                json!(10),
            ),
        ],
    );
}

/// What `UpdateEnvironment` refuses, and what it leaves unchanged when it does.
#[tokio::test]
async fn an_update_is_refused_where_the_request_cannot_be_served() {
    let emulator = Emulator::new();
    let app_name = "refusals";
    let (status, body) = emulator.create_app(app_name, false).await;
    assert_eq!(
        status, 200,
        "CreateApp must answer 200, got {status} {body:?}"
    );

    // (case, app, environment, body, status, error type, message)
    let rows: Vec<RefusalRow> = vec![
        (
            "the full permission mode without the role it applies to",
            app_name,
            PRODUCTION_ENVIRONMENT,
            json!({"EnvironmentRolePermissionMode": FULL_PERMISSION_MODE}),
            400,
            "ValidationException",
            Some(PERMISSION_MODE_REQUIRES_ROLE_ARN),
        ),
        (
            "backend settings on an environment of an app with no backend",
            app_name,
            PRODUCTION_ENVIRONMENT,
            json!({"Backend": {"Database": {"MaxBackendCapacityUnits": 4}}}),
            400,
            "ValidationException",
            None,
        ),
        (
            "an app this account holds none of",
            "no-such-app",
            PRODUCTION_ENVIRONMENT,
            json!({"EnvironmentRoleArn": role_arn("updated")}),
            404,
            "ResourceNotFoundException",
            None,
        ),
        (
            "an environment the app does not have",
            app_name,
            "no-such-environment",
            json!({"EnvironmentRoleArn": role_arn("updated")}),
            404,
            "ResourceNotFoundException",
            None,
        ),
    ];

    for (case, app, environment, update, expected_status, expected_code, expected_message) in rows {
        let (status, body) = emulator.update_environment(app, environment, &update).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} {body:?}"
        );
        let code = body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            code == expected_code || code.is_empty(),
            "case {case:?}: expected {expected_code}, got {code:?} {body:?}"
        );
        assert!(
            !message.is_empty(),
            "case {case:?}: expected a refusal message, got {body:?}"
        );
        if let Some(expected_message) = expected_message {
            assert_eq!(
                message, expected_message,
                "case {case:?}: expected the published refusal wording, got {message:?}"
            );
        }
    }

    // Nothing a refused update named reached the environment.
    let reported = emulator
        .environment("after the refusals", app_name, PRODUCTION_ENVIRONMENT)
        .await;
    assert_members(
        "after the refusals",
        &reported,
        &[
            ("/EnvironmentRoleArn", json!(role_arn("created"))),
            (
                "/EnvironmentRolePermissionMode",
                json!(DEFAULT_PERMISSION_MODE),
            ),
            ("/Backend", Value::Null),
        ],
    );
}

/// An app without a backend may still turn backend log delivery off, which is the one
/// backend change its environments admit.
#[tokio::test]
async fn backend_log_delivery_can_be_turned_off_without_a_backend() {
    let emulator = Emulator::new();
    let app_name = "no-backend";
    let (status, body) = emulator.create_app(app_name, false).await;
    assert_eq!(
        status, 200,
        "CreateApp must answer 200, got {status} {body:?}"
    );

    let case = "backend log delivery turned off without a backend";
    let (status, body) = emulator
        .update_environment(
            app_name,
            PRODUCTION_ENVIRONMENT,
            &json!({"Backend": {"DatabaseLogConfig": {"CloudWatchLogsConfig": {
                "Status": ACCESS_LOG_DELIVERY_DISABLED,
            }}}}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateEnvironment must answer 200, got {status} {body:?}"
    );
    let reported = emulator
        .environment(case, app_name, PRODUCTION_ENVIRONMENT)
        .await;
    assert_members(
        case,
        &reported,
        // "Present only when the app has a backend": there are no backend settings to
        // report for an app that has none.
        &[("/Backend", Value::Null)],
    );
}

/// One row of the answered-representation table: the case it names, whether the app it
/// creates has a backend, the environment the update addresses, the update it sends, and
/// the members the update's OWN response must carry.
type RepresentationRow = (
    &'static str,
    bool,
    &'static str,
    Value,
    Vec<(&'static str, Value)>,
);

/// A successful `UpdateEnvironment` answers with the merged environment's representation:
/// the same member set a read of that environment reports, reflecting the merge this
/// request just applied.
///
/// The rows differ along which members the update names, which environment (and so which
/// `Type`) it addresses, whether the app has a backend to report, and how many entries a
/// list-valued member carries.
#[tokio::test]
async fn an_update_answers_with_the_merged_environment_representation() {
    // The members `GetEnvironmentResponse` marks required
    // (`smithy_query query="operation" operation="GetEnvironment"`): every successful
    // update reports each of them, whatever it named.
    const REQUIRED_MEMBERS: [&str; 7] = [
        "AppName",
        "EnvironmentName",
        "EnvironmentArn",
        "Type",
        "EnvironmentRoleArn",
        "CreatedAt",
        "UpdatedAt",
    ];

    let rows: Vec<RepresentationRow> = vec![
        (
            "the role ARN and the full permission mode",
            false,
            PRODUCTION_ENVIRONMENT,
            json!({
                "EnvironmentRoleArn": role_arn("answered"),
                "EnvironmentRolePermissionMode": FULL_PERMISSION_MODE,
            }),
            vec![
                ("/EnvironmentRoleArn", json!(role_arn("answered"))),
                ("/EnvironmentRolePermissionMode", json!(FULL_PERMISSION_MODE)),
                ("/Type", json!("PRODUCTION")),
                ("/EnvironmentName", json!(PRODUCTION_ENVIRONMENT)),
            ],
        ),
        (
            "the web settings of the preview environment",
            false,
            PREVIEW_ENVIRONMENT,
            json!({"Web": {
                "EnvironmentAliasConfig": {"RoutingMode": "MANUAL"},
                "SkewProtectionConfig": {"Status": "DISABLED", "CookieMaxAgeSeconds": 600},
            }}),
            vec![
                ("/Web/EnvironmentAliasConfig/RoutingMode", json!("MANUAL")),
                ("/Web/SkewProtectionConfig/Status", json!("DISABLED")),
                ("/Web/SkewProtectionConfig/CookieMaxAgeSeconds", json!(600)),
                ("/Type", json!("PREVIEW")),
                ("/EnvironmentName", json!(PREVIEW_ENVIRONMENT)),
            ],
        ),
        (
            "the backend settings of an app that has a backend",
            true,
            PRODUCTION_ENVIRONMENT,
            json!({"Backend": {
                "Auth": "{\"loginWith\":\"email\"}",
                "Database": {"MaxBackendCapacityUnits": 8},
            }}),
            vec![
                ("/Backend/Auth", json!("{\"loginWith\":\"email\"}")),
                ("/Backend/Database/MaxBackendCapacityUnits", json!(8)),
            ],
        ),
        (
            "an AWS WAF log delivery and a network connector on one side",
            false,
            PRODUCTION_ENVIRONMENT,
            json!({
                "WafLogConfigs": [{"S3Config": {
                    "Status": CLOUD_WATCH_LOGS_DELIVERY_ENABLED,
                    "SamplingRate": 100,
                    "Scope": "BLOCKED_ONLY",
                    "BucketArn": bucket_arn("answered-waf-logs"),
                }}],
                "NetworkConfig": {"BuildNetworkConnectorArn": connector_arn("answered")},
            }),
            vec![
                (
                    "/WafLogConfigs/0/S3Config/BucketArn",
                    json!(bucket_arn("answered-waf-logs")),
                ),
                ("/WafLogConfigs/0/S3Config/Scope", json!("BLOCKED_ONLY")),
                (
                    "/NetworkConfig/BuildNetworkConnectorArn",
                    json!(connector_arn("answered")),
                ),
            ],
        ),
        (
            "a gradual rollout preset alone, leaving every other member in force",
            false,
            PRODUCTION_ENVIRONMENT,
            json!({"GradualRolloutConfig": {"PresetConfig": {"Preset": "LINEAR_10_PERCENT_EVERY_10_MINUTES"}}}),
            vec![
                (
                    "/GradualRolloutConfig/PresetConfig/Preset",
                    json!("LINEAR_10_PERCENT_EVERY_10_MINUTES"),
                ),
                // The members this update did not name are the ones in force, reported
                // just as a read of the environment reports them.
                ("/EnvironmentRoleArn", json!(role_arn("created"))),
                (
                    "/EnvironmentRolePermissionMode",
                    json!(DEFAULT_PERMISSION_MODE),
                ),
            ],
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, with_backend, environment_name, update, expected)) in rows.iter().enumerate()
    {
        let app_name = format!("answered-{index}");
        let (status, body) = emulator.create_app(&app_name, *with_backend).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateApp must answer 200, got {status} {body:?}"
        );

        let (status, answered) = emulator
            .update_environment(&app_name, environment_name, update)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateEnvironment must answer 200, got {status} {answered:?}"
        );
        for member in REQUIRED_MEMBERS {
            assert!(
                answered.get(member).is_some_and(|value| !value.is_null()),
                "case {case:?}: the update's own response must report {member}, got {answered:?}"
            );
        }
        assert_members(case, &answered, expected);
        // The ARN template of an environment: the app's own ARN plus its environment
        // segment.
        let environment_arn = json!(format!(
            "arn:aws:amplifygen3:{REGION}:{ACCOUNT}:app/{app_name}/environment/{environment_name}"
        ));
        assert_eq!(
            answered.get("EnvironmentArn"),
            Some(&environment_arn),
            "case {case:?}: expected {environment_arn:?}, got {:?}",
            answered.get("EnvironmentArn")
        );

        // The representation the update answered with IS the one a read reports: nothing
        // changed in between, so the caller needs no second round trip.
        let reported = emulator
            .environment(case, &app_name, environment_name)
            .await;
        assert_eq!(
            answered, reported,
            "case {case:?}: the update must answer the representation GetEnvironment \
             reports, got {answered:?} against {reported:?}"
        );
    }
}
