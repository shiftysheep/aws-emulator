// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a function PLACED on a capacity provider's managed instances
//! reports about that placement.
//!
//! The RULE pinned here: **a function whose compute is a Lambda Managed Instances capacity
//! provider (a configuration carrying a `CapacityProviderConfig`) reports the placement it runs
//! under with every optional member of it in force — the memory per vCPU and the
//! per-environment concurrency it was configured with, and the placement's own default where it
//! was configured with none — writes STRUCTURED records, so it reports the JSON log format with
//! both level filters at their documented `INFO` default unless its request named another
//! format, and carries a `ConfigSha256`, the digest of its own configuration, and NO
//! `SnapStart` setting, because the snapshot that setting asks for is of an execution
//! environment Lambda itself initializes. A function Lambda places on its own fleet reports the
//! opposite of the last three: the plain-text default, no `ConfigSha256`, and its `SnapStart`
//! setting.**
//!
//! Why it matters to a client: a client that reads back the memory per vCPU or the
//! per-environment concurrency its fleet is running under reads the values in effect rather than
//! only the ones it happened to state; one parsing the function's logs is told the format they
//! really arrive in; and `ConfigSha256` is the value a reconcile loop keys on to tell that the
//! configuration its compute is running has drifted from the one it deployed.
//!
//! The rows differ along what the rule generalises over: which optional member of the placement
//! the request states (neither, each one alone, both, and each at both bounds of its modelled
//! range), what the request states for its logging configuration (nothing, a log group with no
//! format, the plain-text format, the structured format with explicit levels), and whether the
//! function is placed on managed instances at all. Every row is read back through the real
//! `GetFunctionConfiguration`, so a value answered but never stored fails here.
//!
//! Nothing here sleeps or waits on the clock: every assertion is about what a create answers
//! and what a read reports straight afterwards.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, make_update_due, package_bytes, router_on,
    zip_file, Answer, ACCOUNT, REGION, ROLE,
};

/// Where `CreateFunction` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the capacity-provider operations are bound.
const CAPACITY_PROVIDERS_URI: &str = "/2025-11-30/capacity-providers";

/// A well-formed capacity-provider operator role ARN.
const OPERATOR_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-capacity";

/// The provider every placed function here runs on.
const PROVIDER: &str = "placement-fleet";

/// The structured log format, from the model's `LogFormat` enum
/// (`smithy_query(query="shape", shape="LogFormat")`: `JSON | Text`).
const JSON_FORMAT: &str = "JSON";

/// The other value that enum declares, which is also the documented default ("The default log
/// format is plain text").
const TEXT_FORMAT: &str = "Text";

/// The level each of the two filters of the structured format carries until a caller names one
/// ("Default: INFO").
const DEFAULT_LEVEL: &str = "INFO";

/// The memory in GiB per vCPU a placement that names none runs under, and the per-environment
/// concurrency likewise — the defaults
/// `service_com_amazonaws_lambda_awsgirapiservice::state::managed_instances` states beside what
/// records them. Named here independently, so the test asserts the rule rather than reading the
/// service's own constant back.
const DEFAULT_MEMORY_GIB_PER_VCPU: f64 = 2.0;
/// See [`DEFAULT_MEMORY_GIB_PER_VCPU`].
const DEFAULT_MAX_CONCURRENCY: i64 = 16;

/// The bounds of `PerExecutionEnvironmentMaxConcurrency` (`@range(min: 1, max: 1600)`) and of
/// `ExecutionEnvironmentMemoryGiBPerVCpu` (`@range(min: 2, max: 8)`), from
/// `smithy_query(query="shape", shape="LambdaManagedInstancesCapacityProviderConfig")`.
const MIN_CONCURRENCY: i64 = 1;
/// See [`MIN_CONCURRENCY`].
const MAX_CONCURRENCY: i64 = 1600;
/// See [`MIN_CONCURRENCY`].
const MIN_MEMORY_GIB_PER_VCPU: f64 = 2.0;
/// See [`MIN_CONCURRENCY`].
const MAX_MEMORY_GIB_PER_VCPU: f64 = 8.0;

/// The ARN a capacity provider of `name` carries.
fn provider_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:capacity-provider:{name}")
}

/// `CreateCapacityProvider`, stating the required configuration alone.
async fn create_provider(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    let created = json_call(
        router,
        "POST",
        CAPACITY_PROVIDERS_URI,
        &json!({
            "CapacityProviderName": name,
            "VpcConfig": { "SubnetIds": ["subnet-10000000"], "SecurityGroupIds": [] },
            "PermissionsConfig": { "CapacityProviderOperatorRoleArn": OPERATOR_ROLE },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "CreateCapacityProvider must answer 202, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
}

/// `GetFunctionConfiguration` on a function's unpublished configuration.
async fn get_configuration(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// `UpdateFunctionConfiguration` on the same.
async fn update_configuration(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    patch: &Value,
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        patch,
    )
    .await
}

/// A `CreateFunction` body for `name`, with the members of `extras` merged in.
fn create_body(name: &str, extras: &Value) -> Value {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.13",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(48)) },
    });
    if let (Value::Object(target), Value::Object(members)) = (&mut body, extras) {
        for (member, value) in members {
            target.insert(member.clone(), value.clone());
        }
    }
    body
}

/// One row: what a create states, and the placement, logging configuration, digest and
/// SnapStart setting the function must then report.
struct PlacementCase {
    case: &'static str,
    function: &'static str,
    /// The members the create states beside the required ones.
    extras: Value,
    /// The `CapacityProviderConfig` the function must report, or `Value::Null` for a function
    /// that reports none.
    placement: Value,
    /// The `LoggingConfig` it must report, with `<name>` standing for its own log group.
    logging: Value,
    /// Whether it must report a `ConfigSha256`.
    digest: bool,
}

/// The rows.
fn placement_cases() -> Vec<PlacementCase> {
    let arn = provider_arn(PROVIDER);
    vec![
        PlacementCase {
            case: "a placement naming only its provider",
            function: "defaulted-placement",
            extras: json!({
                "CapacityProviderConfig": {
                    "LambdaManagedInstancesCapacityProviderConfig": { "CapacityProviderArn": arn },
                },
            }),
            placement: json!({
                "LambdaManagedInstancesCapacityProviderConfig": {
                    "CapacityProviderArn": arn,
                    "PerExecutionEnvironmentMaxConcurrency": DEFAULT_MAX_CONCURRENCY,
                    "ExecutionEnvironmentMemoryGiBPerVCpu": DEFAULT_MEMORY_GIB_PER_VCPU,
                },
            }),
            logging: json!({
                "LogFormat": JSON_FORMAT,
                "ApplicationLogLevel": DEFAULT_LEVEL,
                "SystemLogLevel": DEFAULT_LEVEL,
                "LogGroup": "/aws/lambda/defaulted-placement",
            }),
            digest: true,
        },
        PlacementCase {
            case: "a placement naming only the per-environment concurrency",
            function: "concurrency-only-placement",
            extras: json!({
                "CapacityProviderConfig": {
                    "LambdaManagedInstancesCapacityProviderConfig": {
                        "CapacityProviderArn": arn,
                        "PerExecutionEnvironmentMaxConcurrency": MIN_CONCURRENCY,
                    },
                },
            }),
            placement: json!({
                "LambdaManagedInstancesCapacityProviderConfig": {
                    "CapacityProviderArn": arn,
                    "PerExecutionEnvironmentMaxConcurrency": MIN_CONCURRENCY,
                    "ExecutionEnvironmentMemoryGiBPerVCpu": DEFAULT_MEMORY_GIB_PER_VCPU,
                },
            }),
            logging: json!({
                "LogFormat": JSON_FORMAT,
                "ApplicationLogLevel": DEFAULT_LEVEL,
                "SystemLogLevel": DEFAULT_LEVEL,
                "LogGroup": "/aws/lambda/concurrency-only-placement",
            }),
            digest: true,
        },
        PlacementCase {
            case: "a placement naming only the memory per vCPU, with a log group of its own",
            function: "memory-only-placement",
            extras: json!({
                "CapacityProviderConfig": {
                    "LambdaManagedInstancesCapacityProviderConfig": {
                        "CapacityProviderArn": arn,
                        "ExecutionEnvironmentMemoryGiBPerVCpu": MAX_MEMORY_GIB_PER_VCPU,
                    },
                },
                "LoggingConfig": { "LogGroup": "/custom/placed" },
            }),
            placement: json!({
                "LambdaManagedInstancesCapacityProviderConfig": {
                    "CapacityProviderArn": arn,
                    "PerExecutionEnvironmentMaxConcurrency": DEFAULT_MAX_CONCURRENCY,
                    "ExecutionEnvironmentMemoryGiBPerVCpu": MAX_MEMORY_GIB_PER_VCPU,
                },
            }),
            logging: json!({
                "LogFormat": JSON_FORMAT,
                "ApplicationLogLevel": DEFAULT_LEVEL,
                "SystemLogLevel": DEFAULT_LEVEL,
                "LogGroup": "/custom/placed",
            }),
            digest: true,
        },
        PlacementCase {
            case: "a placement naming both members at the high bound of each range",
            function: "fully-stated-placement",
            extras: json!({
                "CapacityProviderConfig": {
                    "LambdaManagedInstancesCapacityProviderConfig": {
                        "CapacityProviderArn": arn,
                        "PerExecutionEnvironmentMaxConcurrency": MAX_CONCURRENCY,
                        "ExecutionEnvironmentMemoryGiBPerVCpu": MAX_MEMORY_GIB_PER_VCPU,
                    },
                },
                "LoggingConfig": {
                    "LogFormat": JSON_FORMAT,
                    "ApplicationLogLevel": "DEBUG",
                    "SystemLogLevel": "WARN",
                },
            }),
            placement: json!({
                "LambdaManagedInstancesCapacityProviderConfig": {
                    "CapacityProviderArn": arn,
                    "PerExecutionEnvironmentMaxConcurrency": MAX_CONCURRENCY,
                    "ExecutionEnvironmentMemoryGiBPerVCpu": MAX_MEMORY_GIB_PER_VCPU,
                },
            }),
            logging: json!({
                "LogFormat": JSON_FORMAT,
                "ApplicationLogLevel": "DEBUG",
                "SystemLogLevel": "WARN",
                "LogGroup": "/aws/lambda/fully-stated-placement",
            }),
            digest: true,
        },
        PlacementCase {
            case: "a placement at the low bound of both ranges that names the plain-text format",
            function: "plain-text-placement",
            extras: json!({
                "CapacityProviderConfig": {
                    "LambdaManagedInstancesCapacityProviderConfig": {
                        "CapacityProviderArn": arn,
                        "PerExecutionEnvironmentMaxConcurrency": MIN_CONCURRENCY,
                        "ExecutionEnvironmentMemoryGiBPerVCpu": MIN_MEMORY_GIB_PER_VCPU,
                    },
                },
                "LoggingConfig": { "LogFormat": TEXT_FORMAT },
            }),
            placement: json!({
                "LambdaManagedInstancesCapacityProviderConfig": {
                    "CapacityProviderArn": arn,
                    "PerExecutionEnvironmentMaxConcurrency": MIN_CONCURRENCY,
                    "ExecutionEnvironmentMemoryGiBPerVCpu": MIN_MEMORY_GIB_PER_VCPU,
                },
            }),
            logging: json!({
                "LogFormat": TEXT_FORMAT,
                "LogGroup": "/aws/lambda/plain-text-placement",
            }),
            digest: true,
        },
        PlacementCase {
            case: "a function Lambda places on its own fleet",
            function: "unplaced-function",
            extras: json!({}),
            placement: Value::Null,
            logging: json!({
                "LogFormat": TEXT_FORMAT,
                "LogGroup": "/aws/lambda/unplaced-function",
            }),
            digest: false,
        },
        PlacementCase {
            case: "a function on Lambda's own fleet stating a log group and no format",
            function: "unplaced-grouped-function",
            extras: json!({ "LoggingConfig": { "LogGroup": "/custom/unplaced" } }),
            placement: Value::Null,
            logging: json!({
                "LogFormat": TEXT_FORMAT,
                "LogGroup": "/custom/unplaced",
            }),
            digest: false,
        },
    ]
}

/// The four members the rule is about, as one answer reports them.
fn reported(answer: &Answer) -> (Value, Value, Option<String>, Option<Value>) {
    let body = answer.json();
    (
        body.get("CapacityProviderConfig").cloned().unwrap_or(Value::Null),
        body.get("LoggingConfig").cloned().unwrap_or(Value::Null),
        body.get("ConfigSha256")
            .and_then(Value::as_str)
            .map(str::to_string),
        body.get("SnapStart").cloned(),
    )
}

#[tokio::test]
async fn a_managed_instances_function_reports_the_placement_logging_and_digest_in_effect() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_provider(&router, PROVIDER).await;

    for case in placement_cases() {
        let created = create_function(&router, &create_body(case.function, &case.extras)).await;
        assert_eq!(
            created.status,
            201,
            "case {:?}: CreateFunction must answer 201, got {} {}",
            case.case,
            created.status,
            String::from_utf8_lossy(&created.body)
        );

        // The create's answer and the read of the same function must agree member for
        // member: one projection, so what was answered is what was stored.
        let read = get_configuration(&router, case.function).await;
        assert_eq!(
            read.status,
            200,
            "case {:?}: GetFunctionConfiguration must answer 200, got {} {}",
            case.case,
            read.status,
            String::from_utf8_lossy(&read.body)
        );

        for (surface, answer) in [("the create", &created), ("the read", &read)] {
            let (placement, logging, digest, snap_start) = reported(answer);
            assert_eq!(
                placement,
                case.placement,
                "case {:?}: {surface} must report the placement {}, got {}",
                case.case,
                case.placement,
                String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                logging,
                case.logging,
                "case {:?}: {surface} must report the logging configuration {}, got {}",
                case.case,
                case.logging,
                String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                digest.is_some(),
                case.digest,
                "case {:?}: {surface} must {} a ConfigSha256, got {:?}",
                case.case,
                if case.digest { "report" } else { "report no" },
                digest
            );
            // A function on managed instances carries no SnapStart setting at all; one Lambda
            // places itself reports the documented default beside it.
            let expected_snap_start = (!case.digest).then(|| {
                json!({ "ApplyOn": "None", "OptimizationStatus": "Off" })
            });
            assert_eq!(
                snap_start,
                expected_snap_start,
                "case {:?}: {surface} must report the SnapStart setting {expected_snap_start:?}, \
                 got {}",
                case.case,
                String::from_utf8_lossy(&answer.body)
            );
        }

        // The digest is of the configuration itself, so two reads of an unchanged
        // configuration report the same one.
        let again = get_configuration(&router, case.function).await;
        assert_eq!(
            reported(&again).2,
            reported(&read).2,
            "case {:?}: two reads of one configuration must report one ConfigSha256, got {}",
            case.case,
            String::from_utf8_lossy(&again.body)
        );
    }
}

#[tokio::test]
async fn the_configuration_digest_follows_the_configuration_and_the_placement_it_is_given() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_provider(&router, PROVIDER).await;
    let function = "drifting-function";

    // A function Lambda places itself carries no digest and writes plain-text records.
    let created = create_function(&router, &create_body(function, &json!({}))).await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    assert_eq!(
        reported(&created).2,
        None,
        "a function on Lambda's own fleet must report no ConfigSha256, got {}",
        String::from_utf8_lossy(&created.body)
    );

    // Placing it on managed instances gives it both: the digest of what the provider is now
    // running, and the structured format its records arrive in. The function has to have
    // settled before it can be modified, which the clock owes rather than this test waiting
    // for it.
    make_activation_due(&engine);
    let settled = get_configuration(&router, function).await;
    assert_eq!(
        settled.status,
        200,
        "GetFunctionConfiguration must answer 200, got {} {}",
        settled.status,
        String::from_utf8_lossy(&settled.body)
    );
    let placed = update_configuration(
        &router,
        function,
        &json!({
            "CapacityProviderConfig": {
                "LambdaManagedInstancesCapacityProviderConfig": {
                    "CapacityProviderArn": provider_arn(PROVIDER),
                },
            },
        }),
    )
    .await;
    assert_eq!(
        placed.status,
        200,
        "UpdateFunctionConfiguration must answer 200, got {} {}",
        placed.status,
        String::from_utf8_lossy(&placed.body)
    );
    let (placement, logging, digest, snap_start) = reported(&placed);
    assert_eq!(
        placement["LambdaManagedInstancesCapacityProviderConfig"]
            ["PerExecutionEnvironmentMaxConcurrency"],
        json!(DEFAULT_MAX_CONCURRENCY),
        "an update that places a function must report the placement's own defaults, got {}",
        String::from_utf8_lossy(&placed.body)
    );
    assert_eq!(
        logging["LogFormat"],
        json!(JSON_FORMAT),
        "a function placed on managed instances must report the structured format, got {}",
        String::from_utf8_lossy(&placed.body)
    );
    assert_eq!(
        snap_start, None,
        "a function placed on managed instances must report no SnapStart setting, got {}",
        String::from_utf8_lossy(&placed.body)
    );
    let placed_digest =
        digest.unwrap_or_else(|| panic!("a placed function reports a ConfigSha256"));

    // And the read agrees with the write.
    let read = get_configuration(&router, function).await;
    assert_eq!(
        reported(&read).2.as_deref(),
        Some(placed_digest.as_str()),
        "the read must report the digest the update answered, got {}",
        String::from_utf8_lossy(&read.body)
    );

    // A change to any member of the configuration changes the digest, which is what a client
    // watching for drift keys on. The update above has to have settled first, for the reason
    // the activation above had to. The memory named is one a managed-instances function may
    // carry: such a function is held to a floor of its own, which another suite pins.
    make_update_due(&engine);
    let changed = update_configuration(&router, function, &json!({ "MemorySize": 4096 })).await;
    assert_eq!(
        changed.status,
        200,
        "UpdateFunctionConfiguration must answer 200, got {} {}",
        changed.status,
        String::from_utf8_lossy(&changed.body)
    );
    let changed_digest = reported(&changed)
        .2
        .unwrap_or_else(|| panic!("a placed function reports a ConfigSha256 after an update"));
    assert_ne!(
        changed_digest, placed_digest,
        "a configuration change must change the ConfigSha256, got {changed_digest} twice"
    );
}
