// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's shadow tests: `CreateInferenceExperiment` ->
//! `DescribeInferenceExperiment` -> `DeleteInferenceExperiment`, beside the endpoint the
//! experiment runs on.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: the
//! create/describe round trip for every combination of the optional members; the schedule
//! an experiment is owed its statuses against, resolved from the request or from the
//! documented default; the shadow variant a shadow test deploys beside the endpoint's
//! production variant; the delete that releases only the experiment's own metadata; and the
//! refusals of a request naming something the account does not hold.

use std::time::Duration;

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{
    epoch_seconds, error_code, message, primary_container, str_field, Emulator, ACCOUNT,
};

/// A `RoleArn` matching the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`
/// (smithy_query operation=CreateInferenceExperiment).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/SageMakerShadowRole";

/// The endpoint every experiment below runs on, and the production variant it serves on.
const ENDPOINT: &str = "shadow-endpoint";
/// The endpoint configuration [`ENDPOINT`] is created from.
const ENDPOINT_CONFIG: &str = "shadow-endpoint-config";
/// The variant that keeps taking every inference request, i.e. the experiment's
/// `ShadowModeConfig$SourceModelVariantName`.
const SOURCE_VARIANT: &str = "primary";
/// The variant a shadow test replicates a share of the requests to.
const SHADOW_VARIANT: &str = "candidate";
/// The model [`SOURCE_VARIANT`] hosts.
const SOURCE_MODEL: &str = "ranker-v1";
/// The model [`SHADOW_VARIANT`] hosts.
const SHADOW_MODEL: &str = "ranker-v2";

/// The seven days `CreateInferenceExperiment$Schedule` documents an experiment created
/// without one running for, in seconds.
const DEFAULT_DURATION_SECONDS: f64 = 7.0 * 24.0 * 60.0 * 60.0;

/// Far longer than the spans the state gives an experiment's transitions, so a loaded host
/// still settles well inside it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
/// How often a poll looks again. Only the loop's condition decides when it stops.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One of the experiment's `ModelVariants`: a model deployed as `variant` on real-time
/// inference capacity.
fn model_variant(variant: &str, model: &str, instance_type: &str, count: u32) -> Value {
    json!({
        "ModelName": model,
        "VariantName": variant,
        "InfrastructureConfig": {
            // `ModelInfrastructureType`'s one member
            // (smithy_query shape=ModelInfrastructureType).
            "InfrastructureType": "RealTimeInference",
            "RealTimeInferenceConfig": {
                "InstanceType": instance_type,
                "InstanceCount": count,
            },
        },
    })
}

/// The two variants a shadow test compares: the production one and the shadow one.
fn both_variants() -> Value {
    json!([
        model_variant(SOURCE_VARIANT, SOURCE_MODEL, "ml.m5.large", 1),
        model_variant(SHADOW_VARIANT, SHADOW_MODEL, "ml.m5.xlarge", 2),
    ])
}

/// A `ShadowModeConfig` replicating `sampling` percent of the requests to the shadow
/// variant.
fn shadow_mode_config(sampling: u32) -> Value {
    json!({
        "SourceModelVariantName": SOURCE_VARIANT,
        "ShadowModelVariants": [{
            "ShadowModelVariantName": SHADOW_VARIANT,
            "SamplingPercentage": sampling,
        }],
    })
}

/// `Tags` with `count` distinct key/value pairs.
fn tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "Key": format!("k{index}"), "Value": format!("v{index}") }))
            .collect(),
    )
}

/// An instant `seconds` from now, as the epoch-seconds number a wire timestamp carries.
/// Whole seconds, so what a read reports back is exactly what the request sent.
fn at_offset(seconds: i32) -> f64 {
    epoch_seconds(std::time::SystemTime::now()).trunc() + f64::from(seconds)
}

/// A create request body: the experiment's required members plus whatever the row carries.
fn create_body(name: &str, members: &Value) -> Value {
    let mut body = json!({
        "Name": name,
        // `InferenceExperimentType`'s one member
        // (smithy_query shape=InferenceExperimentType).
        "Type": "ShadowMode",
        "RoleArn": ROLE_ARN,
        "EndpointName": ENDPOINT,
        "ModelVariants": both_variants(),
        "ShadowModeConfig": shadow_mode_config(10),
    });
    let object = body.as_object_mut().expect("the body is a JSON object");
    for (member, value) in members.as_object().expect("the row is a JSON object") {
        object.insert(member.clone(), value.clone());
    }
    body
}

/// Create the two models the experiments below compare, in `region`. Models are the
/// experiment's own configuration — the variants name them — so a create resolves them
/// whether or not the endpoint is there.
async fn seed_models(emulator: &Emulator, region: &str) {
    let bodies = [
        (
            "CreateModel",
            json!({
                "ModelName": SOURCE_MODEL,
                "PrimaryContainer": primary_container(
                    "000000000000.dkr.ecr.us-east-1.amazonaws.com/ranker:1",
                ),
                "ExecutionRoleArn": ROLE_ARN,
            }),
        ),
        (
            "CreateModel",
            json!({
                "ModelName": SHADOW_MODEL,
                "PrimaryContainer": primary_container(
                    "000000000000.dkr.ecr.us-east-1.amazonaws.com/ranker:2",
                ),
                "ExecutionRoleArn": ROLE_ARN,
            }),
        ),
    ];
    for (operation, body) in bodies {
        let (status, answered) = emulator.call_in(region, operation, &body).await;
        assert_eq!(
            status, 200,
            "case setup region={region}: expected {operation} to answer 200, got {status} \
             with {answered:?}"
        );
    }
}

/// Create the endpoint every experiment here runs on, in `region`: the two models its
/// variants host, the configuration naming the production one, and the endpoint itself.
async fn seed_endpoint(emulator: &Emulator, region: &str) {
    seed_models(emulator, region).await;
    let bodies = [
        (
            "CreateEndpointConfig",
            json!({
                "EndpointConfigName": ENDPOINT_CONFIG,
                "ProductionVariants": [{
                    "VariantName": SOURCE_VARIANT,
                    "ModelName": SOURCE_MODEL,
                    "InitialInstanceCount": 1,
                    "InstanceType": "ml.m5.large",
                }],
            }),
        ),
        (
            "CreateEndpoint",
            json!({ "EndpointName": ENDPOINT, "EndpointConfigName": ENDPOINT_CONFIG }),
        ),
    ];
    for (operation, body) in bodies {
        let (status, answered) = emulator.call_in(region, operation, &body).await;
        assert_eq!(
            status, 200,
            "case setup region={region}: expected {operation} to answer 200, got {status} \
             with {answered:?}"
        );
    }
}

/// `DescribeInferenceExperiment` for `name`, as the raw (status, body) pair, so a case can
/// assert on a refusal as well as on a stored experiment.
async fn describe(emulator: &Emulator, name: &str) -> (u16, Value) {
    emulator
        .call("DescribeInferenceExperiment", &json!({ "Name": name }))
        .await
}

/// Look again until the experiment's status is no longer `wait_for`, or until a deadline far
/// longer than the spans the state gives its transitions has passed.
///
/// The wait is on the CONDITION rather than on a span, so the case passes on a loaded host
/// as well as on an idle one.
async fn poll_until_status_leaves(emulator: &Emulator, case: &str, name: &str, wait_for: &str) -> Value {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) = describe(emulator, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeInferenceExperiment to answer 200, got {status} \
             with {described:?}"
        );
        if str_field(&described, "Status") != wait_for {
            return described;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the experiment {name} to leave {wait_for}, \
             last read {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the experiment reports `wanted`, or until the same deadline passes.
async fn poll_until_status(emulator: &Emulator, case: &str, name: &str, wanted: &str) -> Value {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) = describe(emulator, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeInferenceExperiment to answer 200, got {status} \
             with {described:?}"
        );
        if str_field(&described, "Status") == wanted {
            return described;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the experiment {name} to reach {wanted}, \
             last read {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row of the round-trip table: a case name and the members a create carries beyond the
/// required ones.
struct Row {
    case: &'static str,
    members: Value,
}

/// The round-trip table. Rows differ along the axes the round-trip rule generalises over:
/// which optional members are present (`Schedule`, `Description`, `KmsKey`,
/// `DataStorageConfig`, `Tags`), which ends a `Schedule` names, the share the shadow
/// variant takes (the modelled `Percentage` range is `0..100`, so both bounds are rows), and
/// how many tags there are (0, 1 and the modelled `TagList` maximum of 50).
fn round_trip_rows() -> Vec<Row> {
    vec![
        Row {
            case: "required members only",
            members: json!({}),
        },
        Row {
            case: "a schedule naming only its start",
            members: json!({ "Schedule": { "StartTime": at_offset(3_600) } }),
        },
        Row {
            case: "a schedule naming both ends",
            members: json!({
                "Schedule": { "StartTime": at_offset(3_600), "EndTime": at_offset(7_200) },
            }),
        },
        Row {
            case: "a description and a KMS key",
            members: json!({
                "Description": "compare ranker v1 against ranker v2",
                "KmsKey": "1234abcd-12ab-34cd-56ef-1234567890ab",
            }),
        },
        Row {
            case: "data capture to an s3 destination",
            members: json!({
                "DataStorageConfig": {
                    "Destination": "s3://bucket/shadow-tests/",
                    "KmsKey": "alias/ExampleAlias",
                    "ContentType": {
                        "CsvContentTypes": ["text/csv"],
                        "JsonContentTypes": ["application/json"],
                    },
                },
            }),
        },
        Row {
            case: "no tags at all",
            members: json!({ "Tags": tags(0) }),
        },
        Row {
            case: "one tag",
            members: json!({ "Tags": tags(1) }),
        },
        Row {
            case: "fifty tags (TagList maximum)",
            members: json!({ "Tags": tags(50) }),
        },
        Row {
            case: "a shadow variant taking no requests (Percentage minimum)",
            members: json!({ "ShadowModeConfig": shadow_mode_config(0) }),
        },
        Row {
            case: "a shadow variant taking every request (Percentage maximum)",
            members: json!({ "ShadowModeConfig": shadow_mode_config(100) }),
        },
        Row {
            case: "every member at once",
            members: json!({
                "Schedule": { "StartTime": at_offset(600), "EndTime": at_offset(1_200) },
                "Description": "all members",
                "KmsKey": "arn:aws:kms:us-east-1:000000000000:key/1234abcd",
                "DataStorageConfig": { "Destination": "https://bucket.s3.amazonaws.com/out/" },
                "ShadowModeConfig": shadow_mode_config(50),
                "Tags": tags(3),
            }),
        },
    ]
}

/// RULE: a created inference experiment is readable back under its own name, and the read
/// replays exactly the members the create stored — nothing invented, nothing dropped — plus
/// the ARN the create answered, the resolved schedule it is owed its statuses against, the
/// endpoint's current metadata, and the status an accepted experiment starts in.
#[tokio::test]
async fn describe_replays_every_member_the_create_stored() {
    for row in round_trip_rows() {
        let emulator = Emulator::new();
        seed_endpoint(&emulator, "us-east-1").await;
        let case = row.case;
        let name = "shadow-round-trip";
        let body = create_body(name, &row.members);

        let (status, created) = emulator.call("CreateInferenceExperiment", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateInferenceExperiment to answer 200, got {status} \
             with {created:?}"
        );
        let arn = str_field(&created, "InferenceExperimentArn");
        assert_eq!(
            arn,
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-experiment/{name}"),
            "case {case:?}: expected the minted ARN to name the resource kind and name, \
             got {created:?}"
        );

        let (status, described) = describe(&emulator, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeInferenceExperiment to answer 200, got {status} \
             with {described:?}"
        );
        assert_eq!(
            str_field(&described, "Arn"),
            arn,
            "case {case:?}: expected the same ARN the create answered, got {described:?}"
        );
        for member in ["Name", "Type", "RoleArn", "Description", "KmsKey"] {
            let sent = body.get(member);
            assert_eq!(
                described.get(member),
                sent,
                "case {case:?}: expected {member} to round-trip, got {:?}",
                described.get(member)
            );
        }
        for member in ["DataStorageConfig", "ShadowModeConfig"] {
            assert_eq!(
                described.get(member),
                body.get(member),
                "case {case:?}: expected {member} to round-trip, got {:?}",
                described.get(member)
            );
        }

        // An accepted experiment starts in `Creating` ("Amazon SageMaker is creating your
        // experiment") and the clock moves it to `Created` — never further, because every
        // row's window either opens in the future or has not been reached yet on this read.
        let status_read = str_field(&described, "Status");
        assert!(
            ["Creating", "Created"].contains(&status_read.as_str()),
            "case {case:?}: expected a freshly created experiment to be Creating or Created, \
             got {described:?}"
        );
        assert!(
            described.get("CompletionTime").is_none(),
            "case {case:?}: expected no completion instant before the experiment concludes, \
             got {described:?}"
        );
        assert!(
            described.get("CreationTime").is_some() && described.get("LastModifiedTime").is_some(),
            "case {case:?}: expected a creation and a last-modified instant, got {described:?}"
        );

        // The resolved schedule: the ends the request named, and otherwise the window
        // `CreateInferenceExperiment$Schedule` documents — "the experiment automatically
        // starts immediately upon creation and concludes after 7 days".
        let schedule = described
            .get("Schedule")
            .unwrap_or_else(|| panic!("case {case:?}: expected a Schedule in {described:?}"));
        let start = schedule
            .get("StartTime")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case:?}: expected a StartTime in {schedule:?}"));
        let end = schedule
            .get("EndTime")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case:?}: expected an EndTime in {schedule:?}"));
        let sent_schedule = body.get("Schedule");
        if let Some(sent_start) = sent_schedule
            .and_then(|sent| sent.get("StartTime"))
            .and_then(Value::as_f64)
        {
            assert!(
                (start - sent_start).abs() < 0.001,
                "case {case:?}: expected the scheduled start {sent_start} to round-trip, \
                 got {schedule:?}"
            );
        }
        match sent_schedule
            .and_then(|sent| sent.get("EndTime"))
            .and_then(Value::as_f64)
        {
            Some(sent_end) => assert!(
                (end - sent_end).abs() < 0.001,
                "case {case:?}: expected the scheduled end {sent_end} to round-trip, \
                 got {schedule:?}"
            ),
            // No end was named, so the documented default decides it.
            None => assert!(
                (end - start - DEFAULT_DURATION_SECONDS).abs() < 0.001,
                "case {case:?}: expected an experiment with no scheduled end to conclude after \
                 seven days, got {schedule:?}"
            ),
        }

        // Every variant the create declared comes back as a summary carrying what was sent
        // plus the variant's own status.
        let sent_variants = body
            .get("ModelVariants")
            .and_then(Value::as_array)
            .expect("the body carries ModelVariants");
        let read_variants = described
            .get("ModelVariants")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected ModelVariants in {described:?}"));
        assert_eq!(
            read_variants.len(),
            sent_variants.len(),
            "case {case:?}: expected one summary per declared variant, got {read_variants:?}"
        );
        for (sent, read) in sent_variants.iter().zip(read_variants) {
            for member in ["ModelName", "VariantName", "InfrastructureConfig"] {
                assert_eq!(
                    read.get(member),
                    sent.get(member),
                    "case {case:?}: expected the variant's {member} to round-trip, got {read:?}"
                );
            }
            // `ModelVariantStatus`'s members a variant of a created experiment carries
            // (smithy_query shape=ModelVariantStatus).
            let variant_status = str_field(read, "Status");
            assert!(
                ["Creating", "InService"].contains(&variant_status.as_str()),
                "case {case:?}: expected the variant to be Creating or InService, got {read:?}"
            );
        }

        // The endpoint's own metadata, read from the endpoint rather than invented.
        let endpoint_metadata = described
            .get("EndpointMetadata")
            .unwrap_or_else(|| panic!("case {case:?}: expected EndpointMetadata in {described:?}"));
        assert_eq!(
            str_field(endpoint_metadata, "EndpointName"),
            ENDPOINT,
            "case {case:?}: expected the endpoint the experiment runs on, \
             got {endpoint_metadata:?}"
        );
        assert_eq!(
            str_field(endpoint_metadata, "EndpointConfigName"),
            ENDPOINT_CONFIG,
            "case {case:?}: expected the endpoint's own configuration, \
             got {endpoint_metadata:?}"
        );
        let endpoint_status = str_field(endpoint_metadata, "EndpointStatus");
        assert!(
            ["Creating", "InService"].contains(&endpoint_status.as_str()),
            "case {case:?}: expected the endpoint's own status, got {endpoint_metadata:?}"
        );

        let sent_tags = body
            .get("Tags")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        // The experiment's own read declares no `Tags` member, so the tags the create stored
        // are not reported back here; what the read must not do is invent one.
        assert!(
            described.get("Tags").is_none(),
            "case {case:?}: expected no Tags member in the read ({} were sent), got {:?}",
            sent_tags.len(),
            described.get("Tags")
        );
    }
}

/// RULE: a shadow test stands its shadow variant up ON the endpoint beside the production
/// variant that keeps taking every request — the endpoint reports it from the moment the
/// experiment is created, with the model it hosts and the capacity its infrastructure
/// configuration asked for, and the production variants it was serving are untouched.
#[tokio::test]
async fn a_shadow_test_deploys_its_shadow_variant_on_the_endpoint() {
    // Rows differ along the capacity the shadow variant asks for, which is what the endpoint
    // then reports for it.
    let rows: [(&str, &str, u32); 3] = [
        ("one instance", "ml.m5.large", 1),
        ("several instances", "ml.m5.xlarge", 3),
        ("another instance type", "ml.c5.2xlarge", 2),
    ];
    for (case, instance_type, count) in rows {
        let emulator = Emulator::new();
        seed_endpoint(&emulator, "us-east-1").await;
        let body = json!({
            "Name": "shadow-deploys",
            "Type": "ShadowMode",
            "RoleArn": ROLE_ARN,
            "EndpointName": ENDPOINT,
            "ModelVariants": [
                model_variant(SOURCE_VARIANT, SOURCE_MODEL, "ml.m5.large", 1),
                model_variant(SHADOW_VARIANT, SHADOW_MODEL, instance_type, count),
            ],
            "ShadowModeConfig": shadow_mode_config(25),
        });
        let (status, created) = emulator.call("CreateInferenceExperiment", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateInferenceExperiment to answer 200, got {status} \
             with {created:?}"
        );

        let endpoint = emulator
            .ok("DescribeEndpoint", &json!({ "EndpointName": ENDPOINT }))
            .await;
        let production: Vec<String> = endpoint
            .get("ProductionVariants")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected ProductionVariants in {endpoint:?}"))
            .iter()
            .map(|variant| str_field(variant, "VariantName"))
            .collect();
        assert_eq!(
            production,
            vec![SOURCE_VARIANT.to_string()],
            "case {case:?}: expected the endpoint's own production variants to be untouched, \
             got {endpoint:?}"
        );
        let shadow = endpoint
            .get("ShadowProductionVariants")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected ShadowProductionVariants in {endpoint:?}")
            });
        assert_eq!(
            shadow.len(),
            1,
            "case {case:?}: expected exactly the one shadow variant the experiment deploys, \
             got {shadow:?}"
        );
        let deployed = &shadow[0];
        assert_eq!(
            str_field(deployed, "VariantName"),
            SHADOW_VARIANT,
            "case {case:?}: expected the shadow variant the experiment named, got {deployed:?}"
        );
        assert_eq!(
            deployed.get("CurrentInstanceCount").and_then(Value::as_i64),
            Some(i64::from(count)),
            "case {case:?}: expected the capacity the variant asked for, got {deployed:?}"
        );
        let images = deployed
            .get("DeployedImages")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected DeployedImages in {deployed:?}"));
        assert!(
            !images.is_empty(),
            "case {case:?}: expected the shadow model's own containers to be deployed, \
             got {deployed:?}"
        );
    }
}

/// RULE: every status an experiment reaches is owed by the CLOCK against the schedule it was
/// created with — a window that opens in the future settles at `Created` and waits there,
/// and a window that has already closed settles through to `Completed` with the instant it
/// concluded at.
#[tokio::test]
async fn the_schedule_decides_the_statuses_the_clock_owes() {
    let emulator = Emulator::new();
    seed_endpoint(&emulator, "us-east-1").await;

    // A window that has not opened yet: the experiment is created and then waits for its
    // scheduled start.
    let scheduled = create_body(
        "shadow-scheduled",
        &json!({ "Schedule": { "StartTime": at_offset(3_600), "EndTime": at_offset(7_200) } }),
    );
    let created = emulator.ok("CreateInferenceExperiment", &scheduled).await;
    assert!(
        !str_field(&created, "InferenceExperimentArn").is_empty(),
        "case scheduled: expected an ARN, got {created:?}"
    );
    let described =
        poll_until_status_leaves(&emulator, "scheduled", "shadow-scheduled", "Creating").await;
    assert_eq!(
        str_field(&described, "Status"),
        "Created",
        "case scheduled: expected an experiment whose window has not opened to wait at \
         Created, got {described:?}"
    );
    assert!(
        described.get("CompletionTime").is_none(),
        "case scheduled: expected no completion instant, got {described:?}"
    );

    // A window that has already closed: every status it owed is materialised, up to and
    // including the conclusion.
    let concluded = create_body(
        "shadow-concluded",
        &json!({ "Schedule": { "StartTime": at_offset(-7_200), "EndTime": at_offset(-3_600) } }),
    );
    emulator.ok("CreateInferenceExperiment", &concluded).await;
    let described =
        poll_until_status(&emulator, "concluded", "shadow-concluded", "Completed").await;
    let completion = described
        .get("CompletionTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case concluded: expected a CompletionTime in {described:?}"));
    let creation = described
        .get("CreationTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case concluded: expected a CreationTime in {described:?}"));
    assert!(
        completion >= creation,
        "case concluded: expected the experiment to conclude no earlier than it was created, \
         got {described:?}"
    );
    assert_eq!(
        described.get("LastModifiedTime").and_then(Value::as_f64),
        Some(completion),
        "case concluded: expected the last change to be the conclusion, got {described:?}"
    );
    // The report is stable: reading again at a later instant answers the same conclusion
    // rather than moving it.
    let (status, again) = describe(&emulator, "shadow-concluded").await;
    assert_eq!(
        status, 200,
        "case concluded: expected a second read to answer 200, got {status} with {again:?}"
    );
    assert_eq!(
        (
            again.get("Status"),
            again.get("CompletionTime"),
            again.get("LastModifiedTime")
        ),
        (
            described.get("Status"),
            described.get("CompletionTime"),
            described.get("LastModifiedTime")
        ),
        "case concluded: expected the same report on a second read, got {again:?}"
    );
}

/// RULE: deleting an experiment releases its metadata and NOTHING else — the endpoint it ran
/// on, its production variants and the shadow variant it stood up all survive the delete —
/// and the experiment itself is then unknown.
#[tokio::test]
async fn deleting_an_experiment_keeps_the_endpoint_and_its_variants() {
    let emulator = Emulator::new();
    seed_endpoint(&emulator, "us-east-1").await;
    let name = "shadow-deleted";
    let body = create_body(
        name,
        &json!({ "Schedule": { "StartTime": at_offset(3_600), "EndTime": at_offset(7_200) } }),
    );
    let created = emulator.ok("CreateInferenceExperiment", &body).await;
    let arn = str_field(&created, "InferenceExperimentArn");
    poll_until_status(&emulator, "deleted", name, "Created").await;

    let (status, deleted) = emulator
        .call("DeleteInferenceExperiment", &json!({ "Name": name }))
        .await;
    assert_eq!(
        status, 200,
        "case deleted: expected DeleteInferenceExperiment to answer 200, got {status} \
         with {deleted:?}"
    );
    assert_eq!(
        str_field(&deleted, "InferenceExperimentArn"),
        arn,
        "case deleted: expected the experiment's own ARN, got {deleted:?}"
    );

    let (status, read_back) = describe(&emulator, name).await;
    assert_eq!(
        status, 400,
        "case deleted: expected the released experiment to be unknown, got {status} \
         with {read_back:?}"
    );
    assert_eq!(
        error_code(&read_back),
        "ResourceNotFound",
        "case deleted: expected the modelled not-found failure, got {read_back:?}"
    );

    let endpoint = emulator
        .ok("DescribeEndpoint", &json!({ "EndpointName": ENDPOINT }))
        .await;
    let shadow_names: Vec<String> = endpoint
        .get("ShadowProductionVariants")
        .and_then(Value::as_array)
        .map(|variants| {
            variants
                .iter()
                .map(|variant| str_field(variant, "VariantName"))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        shadow_names,
        vec![SHADOW_VARIANT.to_string()],
        "case deleted: expected the delete to leave the endpoint's variants alone, \
         got {endpoint:?}"
    );
}

/// The WHOLE sentence a delete of an experiment the service is still moving answers. A
/// literal on purpose: this suite is what pins the wording. The fixed text is
/// `Cannot delete InferenceExperiment with status ` and the closing period, and the only
/// variable part is the `Status` the experiment is in.
fn experiment_not_deletable(status: &str) -> String {
    format!("Cannot delete InferenceExperiment with status {status}.")
}

/// RULE: an experiment the service is still moving cannot be released — a delete in a
/// non-terminal status is refused as a `ValidationException` naming the status it read, and
/// the experiment survives it; the refusal is a DIFFERENT answer from the one a name the
/// account holds nothing under gets.
#[tokio::test]
async fn an_experiment_the_service_is_still_moving_is_not_released() {
    // Rows differ along WHICH non-terminal status the experiment is in when the delete
    // arrives: the creation still in flight, and a window already being served.
    let rows: [(&str, &str, Value); 2] = [
        (
            "creating",
            "Creating",
            // No schedule at all: the delete arrives while the creation is still in flight.
            json!({}),
        ),
        (
            "running",
            "Running",
            // A window that is open now and closes far in the future, so the experiment
            // settles at `Running` and stays there.
            json!({ "Schedule": { "StartTime": at_offset(-60), "EndTime": at_offset(86_400) } }),
        ),
    ];
    for (case, expected_status, members) in rows {
        let emulator = Emulator::new();
        seed_endpoint(&emulator, "us-east-1").await;
        let name = "shadow-moving";
        emulator
            .ok("CreateInferenceExperiment", &create_body(name, &members))
            .await;
        if expected_status != "Creating" {
            poll_until_status(&emulator, case, name, expected_status).await;
        }
        // What the delete answers follows from the status the experiment is IN, so the case
        // reads that status rather than assuming one: `Creating` is a transient status the
        // clock leaves on its own, and a row that has already left it is a row about a
        // terminal experiment, which IS released.
        let (_, before) = describe(&emulator, name).await;
        let observed = str_field(&before, "Status");

        let (status, refused) = emulator
            .call("DeleteInferenceExperiment", &json!({ "Name": name }))
            .await;
        // The statuses `InferenceExperimentStatus` declares that nothing is moving out of
        // (smithy_query shape=InferenceExperimentStatus), i.e. the ones a delete is admitted
        // in.
        if ["Created", "Completed", "Cancelled"].contains(&observed.as_str()) {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete of a settled experiment to be admitted, \
                 got {status} with {refused:?}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the delete of a non-terminal experiment to be refused, \
             got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the refusal class a non-terminal status answers, \
             got {refused:?}"
        );
        let expected = experiment_not_deletable(&observed);
        assert_eq!(
            message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&refused)
        );
        let (status, surviving) = describe(&emulator, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the refused delete to keep the experiment, got {status} \
             with {surviving:?}"
        );
    }
}

/// The WHOLE sentence a creation whose endpoint-runtime lookup gave up reports as its
/// `StatusReason`. A literal on purpose: this suite is what pins the wording, so it does not
/// ask the implementation what it is.
const ENDPOINT_RUNTIME_TIMED_OUT: &str =
    "Failed to fetch endpoint runtime details with reason: timed out after maximum retries";

/// What a case seeds before it creates the experiment: the endpoint and its models, the
/// models alone, or nothing at all.
#[derive(Clone, Copy)]
enum Seeded {
    EndpointAndModels,
    ModelsOnly,
    Nothing,
}

/// RULE: the resources an inference experiment references are NOT preconditions of the
/// create — a well-formed create is admitted with the experiment's ARN whatever those
/// resources are doing, the experiment is readable from then on, and whether the endpoint's
/// runtime details could be fetched is reported as the status the experiment SETTLES in:
/// `Cancelled` with the reason the lookup gave up with where they could not be, and the
/// experiment's own schedule where they could.
#[tokio::test]
async fn an_experiment_created_against_references_that_do_not_resolve_is_cancelled() {
    // Rows differ along WHICH references resolve when the creation falls due — none of them,
    // the models but not the endpoint, and both — and along the schedule the create named,
    // since the lookup is owed whatever window follows it.
    let rows: [(&str, Seeded, Value, &str); 4] = [
        (
            "neither the endpoint nor the models",
            Seeded::Nothing,
            json!({}),
            "Cancelled",
        ),
        (
            "the models but no endpoint",
            Seeded::ModelsOnly,
            json!({}),
            "Cancelled",
        ),
        (
            "no endpoint, with a window of its own",
            Seeded::ModelsOnly,
            json!({ "Schedule": { "StartTime": at_offset(3_600), "EndTime": at_offset(7_200) } }),
            "Cancelled",
        ),
        (
            "an endpoint that is still coming up",
            Seeded::EndpointAndModels,
            json!({ "Schedule": { "StartTime": at_offset(3_600), "EndTime": at_offset(7_200) } }),
            "Created",
        ),
    ];
    for (case, seeded, members, expected) in rows {
        let emulator = Emulator::new();
        match seeded {
            Seeded::EndpointAndModels => seed_endpoint(&emulator, "us-east-1").await,
            Seeded::ModelsOnly => seed_models(&emulator, "us-east-1").await,
            Seeded::Nothing => {}
        }
        let name = "shadow-deferred";
        let body = create_body(name, &members);

        let (status, created) = emulator.call("CreateInferenceExperiment", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be admitted, got {status} with {created:?}"
        );
        let arn = str_field(&created, "InferenceExperimentArn");
        assert_eq!(
            arn,
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-experiment/{name}"),
            "case {case:?}: expected the minted ARN, got {created:?}"
        );

        let described = poll_until_status(&emulator, case, name, expected).await;
        assert_eq!(
            described.get("StatusReason").and_then(Value::as_str),
            (expected == "Cancelled").then_some(ENDPOINT_RUNTIME_TIMED_OUT),
            "case {case:?}: expected the reason only for a creation that gave up, \
             got {described:?}"
        );
        // Every member the read is required to carry is there, whatever the endpoint did:
        // the record is the experiment's own (smithy_query
        // operation=DescribeInferenceExperiment).
        for member in ["Arn", "Name", "Type", "Status", "EndpointMetadata", "ModelVariants"] {
            assert!(
                described.get(member).is_some(),
                "case {case:?}: expected the required {member}, got {described:?}"
            );
        }
        assert_eq!(
            described
                .get("EndpointMetadata")
                .map(|metadata| str_field(metadata, "EndpointName")),
            Some(ENDPOINT.to_string()),
            "case {case:?}: expected the endpoint the create named, got {described:?}"
        );
        // The variants the create submitted, with the infrastructure each asked for.
        let variants = described
            .get("ModelVariants")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected ModelVariants in {described:?}"));
        let submitted = both_variants();
        let submitted = submitted.as_array().expect("the submitted variants");
        assert_eq!(
            variants.len(),
            submitted.len(),
            "case {case:?}: expected one summary per submitted variant, got {variants:?}"
        );
        for (summary, sent) in variants.iter().zip(submitted) {
            for member in ["ModelName", "VariantName", "InfrastructureConfig"] {
                assert_eq!(
                    summary.get(member),
                    sent.get(member),
                    "case {case:?}: expected {member} to be echoed, got {summary:?}"
                );
            }
        }
        assert_eq!(
            described.get("RoleArn").and_then(Value::as_str),
            Some(ROLE_ARN),
            "case {case:?}: expected the role the create named, got {described:?}"
        );
        for member in ["Schedule", "CreationTime", "LastModifiedTime", "ShadowModeConfig"] {
            assert!(
                described.get(member).is_some(),
                "case {case:?}: expected {member}, got {described:?}"
            );
        }

        // A settled experiment is released, and answers the ARN the create minted.
        let (status, deleted) = emulator
            .call("DeleteInferenceExperiment", &json!({ "Name": name }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the settled experiment to be released, got {status} \
             with {deleted:?}"
        );
        assert_eq!(
            str_field(&deleted, "InferenceExperimentArn"),
            arn,
            "case {case:?}: expected the experiment's own ARN, got {deleted:?}"
        );
        let (status, read_back) = describe(&emulator, name).await;
        assert_eq!(
            (status, error_code(&read_back).as_str()),
            (400, "ResourceNotFound"),
            "case {case:?}: expected the released experiment to be unknown, got {status} \
             with {read_back:?}"
        );
    }
}

/// RULE: a create is admitted only from a request the service itself can satisfy — a shadow
/// configuration selecting nothing to compare and a schedule that is no window the service
/// admits are refused and store nothing.
#[tokio::test]
async fn a_request_the_account_cannot_satisfy_is_refused() {
    let emulator = Emulator::new();
    seed_endpoint(&emulator, "us-east-1").await;
    // Rows differ along WHAT the request cannot satisfy: a shadow-mode configuration naming a
    // variant the experiment does not declare, a window that never opens, and one longer than
    // the documented maximum. (The ENDPOINT the experiment runs on and the MODELS its variants
    // host are not among them: they are resolved by the experiment's own state machine, not by
    // the create — see
    // `an_experiment_created_against_references_that_do_not_resolve_is_cancelled`.)
    let rows: [(&str, Value, u16, &str); 4] = [
        (
            "a source variant the experiment does not declare",
            json!({
                "ShadowModeConfig": {
                    "SourceModelVariantName": "not-declared",
                    "ShadowModelVariants": [{
                        "ShadowModelVariantName": SHADOW_VARIANT,
                        "SamplingPercentage": 10,
                    }],
                },
            }),
            400,
            "ValidationException",
        ),
        (
            "a shadow variant the experiment does not declare",
            json!({
                "ShadowModeConfig": {
                    "SourceModelVariantName": SOURCE_VARIANT,
                    "ShadowModelVariants": [{
                        "ShadowModelVariantName": "not-declared",
                        "SamplingPercentage": 10,
                    }],
                },
            }),
            400,
            "ValidationException",
        ),
        (
            "a window that closes before it opens",
            json!({
                "Schedule": { "StartTime": at_offset(7_200), "EndTime": at_offset(3_600) },
            }),
            400,
            "ValidationException",
        ),
        (
            "a window longer than the documented maximum of thirty days",
            json!({
                "Schedule": { "StartTime": at_offset(0), "EndTime": at_offset(31 * 86_400) },
            }),
            400,
            "ValidationException",
        ),
    ];
    for (case, members, expected_status, expected_code) in rows {
        let name = "shadow-refused";
        let body = create_body(name, &members);
        let (status, refused) = emulator.call("CreateInferenceExperiment", &body).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected the create to be refused, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            expected_code,
            "case {case:?}: expected {expected_code}, got {refused:?}"
        );
        let (status, read_back) = describe(&emulator, name).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the refused create to store nothing, got {status} \
             with {read_back:?}"
        );
    }
}

/// RULE: the tags a create stored are the experiment's own tag set, reachable through the
/// service's tag surface under the experiment's ARN — `ListTags` reports exactly what was
/// stored, and `AddTags` adds to that same set.
#[tokio::test]
async fn the_tags_a_create_stored_are_reachable_under_the_experiment_arn() {
    // Rows differ along how many tags the create carried: none, one, and several. (The
    // modelled `TagList` maximum of 50 is a row of the round-trip table above; `ListTags`
    // reports at most one page of 50, so the row that then ADDS one stays inside it.)
    for count in [0_usize, 1, 10] {
        let emulator = Emulator::new();
        seed_endpoint(&emulator, "us-east-1").await;
        let name = "shadow-tagged";
        let body = create_body(name, &json!({ "Tags": tags(count) }));
        let created = emulator.ok("CreateInferenceExperiment", &body).await;
        let arn = str_field(&created, "InferenceExperimentArn");

        let listed = emulator
            .ok("ListTags", &json!({ "ResourceArn": arn }))
            .await;
        assert_eq!(
            listed.get("Tags"),
            body.get("Tags"),
            "case {count} tags: expected ListTags to report the stored tag set, got {listed:?}"
        );

        let added = json!({ "Key": "added", "Value": "later" });
        let (status, answered) = emulator
            .call(
                "AddTags",
                &json!({ "ResourceArn": arn, "Tags": [added.clone()] }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {count} tags: expected AddTags on the experiment to answer 200, got {status} \
             with {answered:?}"
        );
        let listed = emulator
            .ok("ListTags", &json!({ "ResourceArn": arn }))
            .await;
        let read_tags = listed
            .get("Tags")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {count} tags: expected Tags in {listed:?}"));
        assert_eq!(
            read_tags.len(),
            count + 1,
            "case {count} tags: expected the added tag beside the stored ones, got {listed:?}"
        );
        assert!(
            read_tags.contains(&added),
            "case {count} tags: expected the added tag to be reachable, got {listed:?}"
        );
    }
}

/// The WHOLE sentence a call addressing an inference experiment this account does not hold
/// answers. A literal on purpose: this suite is what pins the wording, so it does not ask
/// the implementation what it is. The fixed text is `InferenceExperiment ` and
/// ` not found for account ` — the name UNQUOTED and no closing period — and the variable
/// parts are the `Name` the request sent and the account it was looked for in.
fn experiment_absent(name: &str) -> String {
    format!("InferenceExperiment {name} not found for account {ACCOUNT}")
}

/// RULE: every operation that resolves an inference experiment `Name` this account holds no
/// record under words that one fact the same way — the resource kind, the name as the caller
/// sent it, and the account the experiment was looked for in — whichever call resolved it and
/// whether the name was never created or has just been released.
#[tokio::test]
async fn an_unknown_inference_experiment_is_refused_by_its_name_and_account() {
    let emulator = Emulator::new();
    seed_endpoint(&emulator, "us-east-1").await;

    // One experiment is created and then RELEASED, so a row covers a name the account held a
    // moment ago as well as names nothing was ever stored under.
    let released = "shadow-released";
    emulator
        .ok(
            "CreateInferenceExperiment",
            &create_body(
                released,
                &json!({ "Schedule": { "StartTime": at_offset(3_600), "EndTime": at_offset(7_200) } }),
            ),
        )
        .await;
    poll_until_status(&emulator, "released", released, "Created").await;
    emulator
        .ok("DeleteInferenceExperiment", &json!({ "Name": released }))
        .await;

    // Rows differ along what the rule generalises over: the shape, case and length of the
    // name — the shortest and the longest `Name` admits (len 1..120, pattern
    // ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,119}$, `smithy_query` operation=CreateInferenceExperiment)
    // — and whether the name was never created or has just been released.
    let longest = format!("z{}", "y".repeat(119));
    let names: [(&str, &str); 6] = [
        ("never created", "never-created"),
        ("just released", released),
        ("the shortest name", "a"),
        ("the longest name", longest.as_str()),
        ("a case variant of a released name", "Shadow-Released"),
        ("a name of digits only", "20260101"),
    ];
    for (case, name) in names {
        for operation in [
            "DescribeInferenceExperiment",
            "DeleteInferenceExperiment",
        ] {
            let (status, refused) = emulator.call(operation, &json!({ "Name": name })).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ResourceNotFound"),
                "case {case:?}/{operation}: expected 400 ResourceNotFound, got {status} \
                 with {refused}"
            );
            let expected = experiment_absent(name);
            assert_eq!(
                message(&refused),
                expected,
                "case {case:?}/{operation}: expected {expected:?}, got {:?}",
                message(&refused)
            );
        }
    }
}

/// RULE: a name already in use is refused with the modelled `ResourceInUse` and the stored
/// experiment is kept, and a read or a delete of a name nothing was created under is refused
/// with the modelled `ResourceNotFound`.
#[tokio::test]
async fn a_name_in_use_is_refused_and_an_unknown_name_is_not_found() {
    let emulator = Emulator::new();
    seed_endpoint(&emulator, "us-east-1").await;
    let name = "shadow-twice";
    let first = create_body(name, &json!({ "Description": "the stored one" }));
    emulator.ok("CreateInferenceExperiment", &first).await;

    let second = create_body(name, &json!({ "Description": "the second one" }));
    let (status, refused) = emulator.call("CreateInferenceExperiment", &second).await;
    assert_eq!(
        status, 400,
        "case in use: expected the second create to be refused, got {status} with {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceInUse",
        "case in use: expected the modelled in-use failure, got {refused:?}"
    );
    let (_, described) = describe(&emulator, name).await;
    assert_eq!(
        described.get("Description"),
        first.get("Description"),
        "case in use: expected the stored experiment to survive, got {described:?}"
    );

    for (case, operation) in [
        ("read", "DescribeInferenceExperiment"),
        ("delete", "DeleteInferenceExperiment"),
    ] {
        let (status, refused) = emulator
            .call(operation, &json!({ "Name": "never-created" }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {operation} of an unknown name to be refused, got {status} \
             with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFound",
            "case {case:?}: expected the modelled not-found failure, got {refused:?}"
        );
        assert!(
            message(&refused).contains("never-created"),
            "case {case:?}: expected the refusal to quote the name the request sent, \
             got {refused:?}"
        );
    }
}
