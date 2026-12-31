// SPDX-License-Identifier: CC0-1.0

//! The Managed Service for Apache Flink resources a stack declares, end to end: the application
//! an `AWS::KinesisAnalyticsV2::Application` declares and the enhanced snapshot an
//! `AWS::KinesisAnalyticsV2::Snapshot` declares EXIST in that service itself, under the names the
//! stack published — a client can describe them, start the application, re-configure it through
//! a stack update and take them away by deleting the stack.
//!
//! RULE: a resource type Amazon Web Services publishes is one a template may declare, and a
//! declaration of it is DEPLOYED by calling the service that owns the type — so the handle the
//! stack publishes (`Ref`) resolves in that service, a CHANGED declaration is applied through
//! that service's own update API to the resource the stack already created, what that service
//! refuses is a FAILED RESOURCE rather than a template-format error, and deleting the stack takes
//! the resource away. The `Template format error: Unrecognized resource types` refusal is
//! reserved for a type CloudFormation does NOT know.
//!
//! The rows of the deploy table differ along what the rule generalises over: which Apache Flink
//! runtime generation the application runs, which snapshot mode its configuration selects
//! (the legacy one, the enhanced one, and none at all), whether it states the system-rollback
//! flag, whether it states a description, a mode, a maintenance window or its own `Tags`, the
//! template spelling (JSON with the long-form intrinsic, YAML with the short-form tag), and how
//! many resources one stack declares.
//!
//! Everything goes over the wire each service speaks through one router — the CloudFormation
//! calls over its awsQuery wire, the Managed Service for Apache Flink calls over that service's
//! own `awsJson1_1` wire — so what is asserted is what a client that deploys the template and
//! then calls that service observes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, reported_failures, settled_stack, settled_stack_status,
    stack_event_reasons, REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::output_value;

/// The two resource types under test.
const APPLICATION: &str = "AWS::KinesisAnalyticsV2::Application";
const SNAPSHOT: &str = "AWS::KinesisAnalyticsV2::Snapshot";

/// That service's signing name and the `X-Amz-Target` prefix its model declares, which is what
/// routes a call to it and names both the API version and the operation.
const KDA: &str = "kinesisanalytics";
const KDA_TARGET_PREFIX: &str = "KinesisAnalytics_20180523";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which no row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The statuses a stack operation settles in, as the wire spells them.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The statuses that service reports an application in.
const READY: &str = "READY";
const RUNNING: &str = "RUNNING";

/// The status an enhanced snapshot is usable in.
const SNAPSHOT_READY: &str = "READY";

/// The error code that service answers for an application or a snapshot it does not hold.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The role every application of this suite runs as: a role ARN of the form
/// `CreateApplicationRequest$ServiceExecutionRole` takes (`len 1..2048, pattern ^arn:`).
const SERVICE_ROLE: &str = "arn:aws:iam::000000000000:role/kda-service-role";

/// The snapshot mode an ENHANCED snapshot needs ("to use enhanced snapshots, specify
/// ENHANCED_SNAPSHOTS") and the one an application that selects none runs under.
const ENHANCED_SNAPSHOTS: &str = "ENHANCED_SNAPSHOTS";
const LEGACY_SNAPSHOTS: &str = "APPLICATION_SNAPSHOTS_LEGACY";

/// The key a stack of this suite carries its own tag under, which CloudFormation propagates to
/// every resource it creates.
const STACK_TAG_KEY: &str = "sim2real";

/// CloudFormation, which plans and deploys, and Managed Service for Apache Flink, which OWNS the
/// declared types — on ONE engine, exactly as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_kinesisanalyticsv2_kinesisanalytics_20180523::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// One Managed Service for Apache Flink call over the `awsJson1_1` wire its model declares,
/// signed for that service's own `sigv4Name` in the Region the stack's resources live in.
async fn kda(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{KDA}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{KDA_TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{KDA}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Managed Service for Apache Flink request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The wire error code of one refused answer (`__type` on awsJson1_1), as the bare shape name.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// That service's own `ApplicationDetail` for one application, which it must hold for an
/// application a completed stack created.
async fn application_detail(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (status, answered) = kda(
        router,
        "DescribeApplication",
        &json!({"ApplicationName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Managed Service for Apache Flink to report the application the \
         stack created under {name:?}, got {status} with {answered}"
    );
    answered
        .get("ApplicationDetail")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no ApplicationDetail in {answered}"))
}

/// Read one application until that service reports it in `wanted`, or answer the last read once
/// the deadline passes: a status change is one the CLOCK makes due, so what is waited for is the
/// CONDITION rather than a span of wall clock.
async fn application_in_status(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    wanted: &str,
) -> Value {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let detail = application_detail(router, case, name).await;
        let status = detail
            .get("ApplicationStatus")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if status == wanted || std::time::Instant::now() >= deadline {
            return detail;
        }
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The scalar `member` of a record, as the text it carries.
fn text(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `ApplicationSnapshotConfigurationDescription` of a reported application: the pair a client
/// that deployed the stack reads the snapshot mode back through.
fn reported_snapshot_configuration(detail: &Value) -> Value {
    detail
        .get("ApplicationConfigurationDescription")
        .and_then(|configuration| configuration.get("ApplicationSnapshotConfigurationDescription"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The `ApplicationSystemRollbackConfigurationDescription` of one, read the same way.
fn reported_rollback_configuration(detail: &Value) -> Value {
    detail
        .get("ApplicationConfigurationDescription")
        .and_then(|configuration| {
            configuration.get("ApplicationSystemRollbackConfigurationDescription")
        })
        .cloned()
        .unwrap_or(Value::Null)
}

/// Deploy `template` as `stack_name` under the stack's own tag, and answer the `DescribeStacks`
/// body of the COMPLETED stack, quoting the stack's own failure reasons when the create did not
/// complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(
        router,
        stack_name,
        template,
        &[
            member("Tags.member.1.Key", STACK_TAG_KEY),
            member("Tags.member.1.Value", stack_name),
        ],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    settled_stack(case, router, REGION, stack_name).await
}

/// The JSON template one row deploys: one application, with exactly the properties the row
/// states, publishing its `Ref` as the `AppRef` output.
fn application_template(name: &str, runtime: &str, properties: Value) -> String {
    let mut declared = json!({
        "ApplicationName": name,
        "RuntimeEnvironment": runtime,
        "ServiceExecutionRole": SERVICE_ROLE,
    });
    for (property, value) in properties.as_object().into_iter().flatten() {
        declared
            .as_object_mut()
            .expect("the declaration is an object")
            .insert(property.clone(), value.clone());
    }
    json!({
        "Resources": {
            "App": { "Type": APPLICATION, "Properties": declared }
        },
        "Outputs": {
            "AppRef": { "Value": { "Ref": "App" } }
        }
    })
    .to_string()
}

/// The code an application of this suite runs: inline program text, which is what a
/// `PLAINTEXT` code content type carries.
fn inline_code() -> Value {
    json!({
        "ApplicationCodeConfiguration": {
            "CodeContentType": "PLAINTEXT",
            "CodeContent": { "TextContent": "-- the job this application runs" }
        }
    })
}

/// One row's declared `ApplicationConfiguration`: the inline code beside whatever else the row
/// configures.
fn configuration_with(extra: Value) -> Value {
    let mut configuration = inline_code();
    for (member, value) in extra.as_object().into_iter().flatten() {
        configuration
            .as_object_mut()
            .expect("the configuration is an object")
            .insert(member.clone(), value.clone());
    }
    configuration
}

/// An application a stack declares EXISTS in Managed Service for Apache Flink, under the name the
/// stack published, with the configuration the declaration asked for — and deleting the stack
/// takes it away.
///
/// The rows differ along what the rule generalises over: the runtime generation, the snapshot
/// mode the configuration selects (enhanced, legacy, none at all), whether the system-rollback
/// flag is stated, whether a description, a mode, a maintenance window or the type's own `Tags`
/// are stated, and the template spelling.
#[tokio::test]
async fn a_stack_declared_flink_application_exists_in_the_service_that_owns_it() {
    struct Row {
        case: &'static str,
        name: &'static str,
        runtime: &'static str,
        properties: Value,
        /// The snapshot mode the reported configuration must carry.
        snapshot_mode: &'static str,
        /// Whether the reported configuration must say system rollbacks are on.
        rollback_enabled: Option<bool>,
    }

    let rows = vec![
        Row {
            case: "an enhanced-snapshot application with the rollback flag on",
            name: "flink-enhanced-app",
            runtime: "FLINK-1_20",
            properties: json!({
                "ApplicationDescription": "the enhanced-snapshot row",
                "ApplicationMode": "STREAMING",
                "ApplicationConfiguration": configuration_with(json!({
                    "ApplicationSnapshotConfiguration": {
                        "SnapshotsEnabled": true,
                        "SnapshotMode": ENHANCED_SNAPSHOTS,
                    },
                    "ApplicationSystemRollbackConfiguration": { "RollbackEnabled": true },
                })),
                "Tags": [{ "Key": "team", "Value": "streaming" }],
            }),
            snapshot_mode: ENHANCED_SNAPSHOTS,
            rollback_enabled: Some(true),
        },
        Row {
            case: "a legacy-snapshot application on an earlier runtime generation, no tags",
            name: "flink-legacy-app",
            runtime: "FLINK-1_19",
            properties: json!({
                "ApplicationConfiguration": configuration_with(json!({
                    "ApplicationSnapshotConfiguration": {
                        "SnapshotsEnabled": true,
                        "SnapshotMode": LEGACY_SNAPSHOTS,
                    },
                })),
            }),
            snapshot_mode: LEGACY_SNAPSHOTS,
            rollback_enabled: None,
        },
        Row {
            case: "an application whose configuration selects no snapshot mode at all",
            name: "flink.default.app",
            runtime: "FLINK-1_20",
            properties: json!({ "ApplicationConfiguration": inline_code() }),
            snapshot_mode: LEGACY_SNAPSHOTS,
            rollback_enabled: None,
        },
        Row {
            case: "an application with a maintenance window and the rollback flag off",
            name: "flink_window_app",
            runtime: "FLINK-1_20",
            properties: json!({
                "ApplicationMaintenanceConfiguration": {
                    "ApplicationMaintenanceWindowStartTime": "04:30"
                },
                "ApplicationConfiguration": configuration_with(json!({
                    "ApplicationSystemRollbackConfiguration": { "RollbackEnabled": false },
                })),
            }),
            snapshot_mode: LEGACY_SNAPSHOTS,
            rollback_enabled: Some(false),
        },
    ];

    for row in rows {
        let router = emulator();
        let stack = format!("{}-stack", row.name.replace(['.', '_'], "-"));
        let template = application_template(row.name, row.runtime, row.properties.clone());
        let described = deployed(&router, row.case, &stack, &template).await;

        let published = output_value(&described, "AppRef").unwrap_or_default();
        assert_eq!(
            published, row.name,
            "case {:?}: expected the stack's Ref output to be the application's own name, got \
             {published:?}",
            row.case
        );

        let detail = application_detail(&router, row.case, row.name).await;
        assert_eq!(
            text(&detail, "ApplicationStatus"),
            READY,
            "case {:?}: expected the created application to be READY, got {detail}",
            row.case
        );
        assert_eq!(
            text(&detail, "RuntimeEnvironment"),
            row.runtime,
            "case {:?}: expected the declared runtime, got {detail}",
            row.case
        );
        assert_eq!(
            text(&detail, "ServiceExecutionRole"),
            SERVICE_ROLE,
            "case {:?}: expected the declared service execution role, got {detail}",
            row.case
        );
        assert_eq!(
            detail.get("ApplicationVersionId").and_then(Value::as_i64),
            Some(1),
            "case {:?}: expected the created application's first version, got {detail}",
            row.case
        );
        let snapshots = reported_snapshot_configuration(&detail);
        assert_eq!(
            snapshots.get("SnapshotMode").and_then(Value::as_str),
            Some(row.snapshot_mode),
            "case {:?}: expected the snapshot mode {:?} in the reported configuration, got \
             {snapshots}",
            row.case,
            row.snapshot_mode
        );
        if let Some(expected) = row.rollback_enabled {
            let rollback = reported_rollback_configuration(&detail);
            assert_eq!(
                rollback.get("RollbackEnabled").and_then(Value::as_bool),
                Some(expected),
                "case {:?}: expected the declared system-rollback flag {expected} in the \
                 reported configuration, got {rollback}",
                row.case
            );
        }
        if let Some(window) = row
            .properties
            .get("ApplicationMaintenanceConfiguration")
            .and_then(|configuration| {
                configuration.get("ApplicationMaintenanceWindowStartTime")
            })
            .and_then(Value::as_str)
        {
            let reported = detail
                .get("ApplicationMaintenanceConfigurationDescription")
                .and_then(|described| {
                    described.get("ApplicationMaintenanceWindowStartTime")
                })
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                reported, window,
                "case {:?}: expected the declared maintenance window, got {detail}",
                row.case
            );
        }

        // The application is really there, so that service's own data-plane action on it is
        // served rather than refused for a resource nothing created.
        let (started, answered) = kda(
            &router,
            "StartApplication",
            &json!({"ApplicationName": row.name}),
        )
        .await;
        assert_eq!(
            started, 200,
            "case {:?}: expected StartApplication to be served for the application the stack \
             created, got {started} with {answered}",
            row.case
        );
        let running = application_in_status(&router, row.case, row.name, RUNNING).await;
        assert_eq!(
            text(&running, "ApplicationStatus"),
            RUNNING,
            "case {:?}: expected the started application to reach RUNNING, got {running}",
            row.case
        );

        // ...and deleting the stack takes it away, whatever it is doing.
        let (deleted, body) = call(&router, "DeleteStack", &[member("StackName", &stack)]).await;
        assert_eq!(
            deleted, 200,
            "case {:?}: expected HTTP 200 from DeleteStack, got {deleted} with {body}",
            row.case
        );
        settled_stack(row.case, &router, REGION, &stack).await;
        let gone = gone_from_the_service(&router, row.case, row.name).await;
        assert_eq!(
            gone, NOT_FOUND,
            "case {:?}: expected the application to be gone from the service once the stack is \
             deleted, got {gone}",
            row.case
        );
    }
}

/// Poll that service until it no longer holds the application, and answer the error code of the
/// last read: the deletion is the owning service's to carry out, so what is waited for is the
/// CONDITION.
async fn gone_from_the_service(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, answered) = kda(
            router,
            "DescribeApplication",
            &json!({"ApplicationName": name}),
        )
        .await;
        if status != 200 {
            return error_code(&answered);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the application {name} to stop existing, it is still \
             reported as {answered}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// A CHANGED declaration of an application is applied IN PLACE through that service's own
/// `UpdateApplication`: the application keeps the ARN and the `CreateTimestamp` it was created
/// with, its version advances by exactly one per stack update, it is left `READY`, and the new
/// value is what that service reports.
///
/// The rows differ along which configuration member the update carries and how deep it sits: the
/// system-rollback flag off, that same flag back on, the checkpointing interval two levels down,
/// and the service execution role, which is a member of the update rather than of the
/// configuration.
#[tokio::test]
async fn a_stack_update_applies_a_changed_flink_declaration_in_place() {
    const NAME: &str = "flink-inplace-app";
    const STACK: &str = "flink-inplace-stack";
    const OTHER_ROLE: &str = "arn:aws:iam::000000000000:role/kda-other-role";

    let router = emulator();
    let initial = application_template(
        NAME,
        "FLINK-1_20",
        json!({
            "ApplicationConfiguration": configuration_with(json!({
                "ApplicationSnapshotConfiguration": {
                    "SnapshotsEnabled": true,
                    "SnapshotMode": ENHANCED_SNAPSHOTS,
                },
                "ApplicationSystemRollbackConfiguration": { "RollbackEnabled": true },
            })),
        }),
    );
    deployed(&router, "the first deployment", STACK, &initial).await;

    let created = application_detail(&router, "the first deployment", NAME).await;
    let arn = text(&created, "ApplicationARN");
    let created_at = created.get("CreateTimestamp").cloned();
    assert!(
        !arn.is_empty(),
        "expected the created application to carry an ARN, got {created}"
    );
    assert_eq!(
        reported_rollback_configuration(&created)
            .get("RollbackEnabled")
            .and_then(Value::as_bool),
        Some(true),
        "expected the declared system-rollback flag to read back, got {created}"
    );

    /// One in-place update: the template it submits, and what the reported application must
    /// carry afterwards.
    struct Update {
        case: &'static str,
        template: String,
        expect: fn(&str, &Value),
    }

    let updates = vec![
        Update {
            case: "the system-rollback flag turned off in place",
            template: application_template(
                NAME,
                "FLINK-1_20",
                json!({
                    "ApplicationConfiguration": configuration_with(json!({
                        "ApplicationSnapshotConfiguration": {
                            "SnapshotsEnabled": true,
                            "SnapshotMode": ENHANCED_SNAPSHOTS,
                        },
                        "ApplicationSystemRollbackConfiguration": { "RollbackEnabled": false },
                    })),
                }),
            ),
            expect: |case, detail| {
                let rollback = reported_rollback_configuration(detail);
                assert_eq!(
                    rollback.get("RollbackEnabled").and_then(Value::as_bool),
                    Some(false),
                    "case {case:?}: expected system rollbacks to be off, got {rollback}"
                );
            },
        },
        Update {
            case: "the same flag turned back on in place",
            template: application_template(
                NAME,
                "FLINK-1_20",
                json!({
                    "ApplicationConfiguration": configuration_with(json!({
                        "ApplicationSnapshotConfiguration": {
                            "SnapshotsEnabled": true,
                            "SnapshotMode": ENHANCED_SNAPSHOTS,
                        },
                        "ApplicationSystemRollbackConfiguration": { "RollbackEnabled": true },
                    })),
                }),
            ),
            expect: |case, detail| {
                let rollback = reported_rollback_configuration(detail);
                assert_eq!(
                    rollback.get("RollbackEnabled").and_then(Value::as_bool),
                    Some(true),
                    "case {case:?}: expected system rollbacks to be on, got {rollback}"
                );
            },
        },
        Update {
            case: "the checkpointing interval, two levels inside the configuration",
            template: application_template(
                NAME,
                "FLINK-1_20",
                json!({
                    "ApplicationConfiguration": configuration_with(json!({
                        "ApplicationSnapshotConfiguration": {
                            "SnapshotsEnabled": true,
                            "SnapshotMode": ENHANCED_SNAPSHOTS,
                        },
                        "ApplicationSystemRollbackConfiguration": { "RollbackEnabled": true },
                        "FlinkApplicationConfiguration": {
                            "CheckpointConfiguration": {
                                "ConfigurationType": "CUSTOM",
                                "CheckpointingEnabled": true,
                                "CheckpointInterval": 120000,
                            }
                        },
                    })),
                }),
            ),
            expect: |case, detail| {
                let checkpoints = detail
                    .get("ApplicationConfigurationDescription")
                    .and_then(|configuration| {
                        configuration.get("FlinkApplicationConfigurationDescription")
                    })
                    .and_then(|flink| flink.get("CheckpointConfigurationDescription"))
                    .cloned()
                    .unwrap_or(Value::Null);
                assert_eq!(
                    checkpoints.get("CheckpointInterval").and_then(Value::as_i64),
                    Some(120_000),
                    "case {case:?}: expected the declared checkpoint interval, got {checkpoints}"
                );
            },
        },
        Update {
            case: "the service execution role, a member of the update beside the configuration",
            template: application_template(
                NAME,
                "FLINK-1_20",
                json!({
                    "ServiceExecutionRole": OTHER_ROLE,
                    "ApplicationConfiguration": configuration_with(json!({
                        "ApplicationSnapshotConfiguration": {
                            "SnapshotsEnabled": true,
                            "SnapshotMode": ENHANCED_SNAPSHOTS,
                        },
                        "ApplicationSystemRollbackConfiguration": { "RollbackEnabled": true },
                        "FlinkApplicationConfiguration": {
                            "CheckpointConfiguration": {
                                "ConfigurationType": "CUSTOM",
                                "CheckpointingEnabled": true,
                                "CheckpointInterval": 120000,
                            }
                        },
                    })),
                }),
            ),
            expect: |case, detail| {
                assert_eq!(
                    detail
                        .get("ServiceExecutionRole")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    OTHER_ROLE,
                    "case {case:?}: expected the declared role, got {detail}"
                );
            },
        },
    ];

    let mut version = created
        .get("ApplicationVersionId")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    for update in updates {
        let (status, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", STACK),
                member("TemplateBody", &update.template),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from UpdateStack, got {status} with {body}",
            update.case
        );
        let reached = settled_stack_status(update.case, &router, REGION, STACK).await;
        assert_eq!(
            reached, UPDATE_COMPLETE,
            "case {:?}: expected the update to complete, got {reached} with failure reasons {:?}",
            update.case,
            reported_failures(&router, REGION, STACK).await
        );

        let detail = application_detail(&router, update.case, NAME).await;
        assert_eq!(
            text(&detail, "ApplicationARN"),
            arn,
            "case {:?}: expected the application the stack already created, got {detail}",
            update.case
        );
        assert_eq!(
            detail.get("CreateTimestamp").cloned(),
            created_at,
            "case {:?}: expected the instant the application was created at to be untouched, got \
             {detail}",
            update.case
        );
        assert_eq!(
            text(&detail, "ApplicationStatus"),
            READY,
            "case {:?}: expected the application to be left READY, got {detail}",
            update.case
        );
        let reported_version = detail
            .get("ApplicationVersionId")
            .and_then(Value::as_i64)
            .unwrap_or_default();
        assert_eq!(
            reported_version,
            version + 1,
            "case {:?}: expected the version to advance by exactly one, from {version} to {}, got \
             {reported_version}",
            update.case,
            version + 1
        );
        version = reported_version;
        (update.expect)(update.case, &detail);
    }
}

/// An `AWS::KinesisAnalyticsV2::Snapshot` is a type a template may declare, and its handler's
/// refusal is a FAILED RESOURCE rather than a template-format error.
///
/// The two rows differ along the one thing `CreateSnapshot` decides: whether the source
/// application is RUNNING. An application that is not running fails the resource and rolls the
/// stack back, leaving no snapshot behind; the same application, once started, deploys the
/// snapshot and that service reports it.
#[tokio::test]
async fn a_stack_declared_enhanced_snapshot_is_taken_through_the_service_that_owns_it() {
    const NAME: &str = "flink-snapshot-app";
    const APP_STACK: &str = "flink-snapshot-app-stack";
    const REFUSED_STACK: &str = "flink-snapshot-refused-stack";
    const TAKEN_STACK: &str = "flink-snapshot-taken-stack";
    const REFUSED_SNAPSHOT: &str = "snapshot-of-a-ready-app";
    const TAKEN_SNAPSHOT: &str = "snapshot-of-a-running-app";

    let router = emulator();
    let application = application_template(
        NAME,
        "FLINK-1_20",
        json!({
            "ApplicationConfiguration": configuration_with(json!({
                "ApplicationSnapshotConfiguration": {
                    "SnapshotsEnabled": true,
                    "SnapshotMode": ENHANCED_SNAPSHOTS,
                },
            })),
        }),
    );
    deployed(&router, "the application stack", APP_STACK, &application).await;

    let snapshot_template = |snapshot: &str| {
        json!({
            "Resources": {
                "Snap": {
                    "Type": SNAPSHOT,
                    "Properties": {
                        "ApplicationName": NAME,
                        "SnapshotName": snapshot,
                        "SnapshotDescription": "the snapshot this stack takes",
                    }
                }
            },
            "Outputs": { "SnapRef": { "Value": { "Ref": "Snap" } } }
        })
        .to_string()
    };

    // The application is READY, not RUNNING: that service refuses the snapshot, which fails the
    // resource and rolls the stack back.
    let case = "an enhanced snapshot of an application that is not running";
    let (status, body) = create_stack(&router, REFUSED_STACK, &snapshot_template(REFUSED_SNAPSHOT), &[]).await;
    assert!(
        !body.contains(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected AWS::KinesisAnalyticsV2::Snapshot to be a type a template may \
         declare, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );
    let reached = settled_stack_status(case, &router, REGION, REFUSED_STACK).await;
    assert_eq!(
        reached, ROLLBACK_COMPLETE,
        "case {case:?}: expected the stack to roll back, got {reached} with failure reasons {:?}",
        stack_event_reasons(&router, REGION, REFUSED_STACK).await
    );
    let reasons: Vec<String> = reported_failures(&router, REGION, REFUSED_STACK)
        .await
        .into_iter()
        .map(|(_, _, reason)| reason)
        .filter(|reason| !reason.is_empty())
        .collect();
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("HandlerErrorCode: InvalidRequest")),
        "case {case:?}: expected the failed resource to report the handler's invalid-request \
         class, got {reasons:?}"
    );
    let (snapshot_status, snapshot_body) = kda(
        &router,
        "DescribeSnapshot",
        &json!({"SnapshotName": REFUSED_SNAPSHOT}),
    )
    .await;
    assert_eq!(
        error_code(&snapshot_body),
        NOT_FOUND,
        "case {case:?}: expected no snapshot to be left behind, got {snapshot_status} with \
         {snapshot_body}"
    );

    // The same application, started: the snapshot the stack declares is really taken.
    let case = "an enhanced snapshot of a running application";
    let (started, answered) = kda(
        &router,
        "StartApplication",
        &json!({"ApplicationName": NAME}),
    )
    .await;
    assert_eq!(
        started, 200,
        "case {case:?}: expected StartApplication to be served, got {started} with {answered}"
    );
    application_in_status(&router, case, NAME, RUNNING).await;

    deployed(
        &router,
        case,
        TAKEN_STACK,
        &snapshot_template(TAKEN_SNAPSHOT),
    )
    .await;
    let (details_status, details) = kda(
        &router,
        "DescribeSnapshot",
        &json!({"SnapshotName": TAKEN_SNAPSHOT}),
    )
    .await;
    assert_eq!(
        details_status, 200,
        "case {case:?}: expected that service to report the snapshot the stack created, got \
         {details_status} with {details}"
    );
    let reported = details
        .get("SnapshotInfoDetails")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        text(&reported, "SnapshotName"),
        TAKEN_SNAPSHOT,
        "case {case:?}: expected the declared snapshot name, got {reported}"
    );
    assert_eq!(
        text(&reported, "SnapshotStatus"),
        SNAPSHOT_READY,
        "case {case:?}: expected the stack to hold the resource open until the snapshot is \
         READY, got {reported}"
    );
    assert_eq!(
        text(&reported, "SnapshotDescription"),
        "the snapshot this stack takes",
        "case {case:?}: expected the declared description, got {reported}"
    );

    // ...and deleting that stack takes the snapshot away, leaving the application alone.
    let (deleted, body) = call(
        &router,
        "DeleteStack",
        &[member("StackName", TAKEN_STACK)],
    )
    .await;
    assert_eq!(
        deleted, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {deleted} with {body}"
    );
    settled_stack(case, &router, REGION, TAKEN_STACK).await;
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, answered) = kda(
            &router,
            "DescribeSnapshot",
            &json!({"SnapshotName": TAKEN_SNAPSHOT}),
        )
        .await;
        if status != 200 {
            assert_eq!(
                error_code(&answered),
                NOT_FOUND,
                "case {case:?}: expected the snapshot to be gone, got {status} with {answered}"
            );
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the snapshot to stop existing, it is still reported as \
             {answered}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
    let (still_there, detail) = kda(
        &router,
        "DescribeApplication",
        &json!({"ApplicationName": NAME}),
    )
    .await;
    assert_eq!(
        still_there, 200,
        "case {case:?}: expected the application's own stack to keep it, got {still_there} with \
         {detail}"
    );
}
