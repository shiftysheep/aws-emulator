// SPDX-License-Identifier: CC0-1.0

//! What `CreateModel` resolves about a container's MODEL DATA depends on how that container
//! hosts its models — driven end to end over the real wire path (SageMaker, Amazon S3 and IAM
//! mounted on ONE shared engine, the harness [`crate::model_artifact_admission`] owns), so
//! what is asserted is what a client with a bucket sees.
//!
//! THE RULE UNDER TEST: `ContainerDefinition$ModelDataUrl` "must point to a single gzip
//! compressed tar archive" for a container hosting ONE model, so a location holding no object
//! names no artifact and the create is refused for it; a container whose `Mode` says it "hosts
//! … multiple models" loads each model out of that location ON DEMAND, so the value is a
//! prefix the caller fills on its own terms and a prefix holding nothing yet backs a valid
//! container — the create accepts it and the endpoint hosting it comes into service. What
//! refuses either kind is what Amazon S3 and the stored documents ANSWERED about the
//! AUTHORIZATION of the read, which no mode changes.
//!
//! The table spans what the rule generalises over: the container's `Mode` (named `MultiModel`,
//! named `SingleModel`, and named not at all), whether the location holds an object, which
//! member carries it, and which container of the model declares it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::model_artifact_admission::{
    error_code, message, role_arn, str_field, trust_for, Emulator, ACCOUNT, REGION,
};

/// The service principal a SageMaker execution role's trust document admits.
const SERVICE_PRINCIPAL: &str = service_com_amazonaws_sagemaker_sagemaker::state::SERVICE_PRINCIPAL;

/// The bucket every case's model data lives in.
const BUCKET: &str = "sagemaker-multi-model";

/// The prefix the cases that hold an object stage it under.
const FILLED_PREFIX: &str = "filled/";

/// The prefix nothing is ever stored under: the one a caller creates its multi-model model
/// against before it adds any artifact.
const EMPTY_PREFIX: &str = "models/";

/// Far longer than the span this state gives an endpoint's `Creating` status, so the deadline
/// bounds a deployment that never settles rather than the condition the case waits for.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again.
const SETTLE_POLL: Duration = Duration::from_millis(20);

/// The `EndpointStatus` members a create settles in
/// (`smithy_query(query="shape", shape="EndpointStatus")`).
const SETTLED_ENDPOINT_STATUSES: [&str; 2] = ["InService", "Failed"];

/// A container naming the model's inference image, the location its model data lives at and —
/// when the row names one — the `ContainerMode` it hosts its models in.
fn container(model_data: &str, mode: Option<&str>) -> Value {
    let mut container = json!({
        "Image": format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/knn:1"),
        "ModelDataUrl": model_data,
    });
    if let Some(mode) = mode {
        container["Mode"] = json!(mode);
    }
    container
}

/// An emulator holding the bucket, one object under [`FILLED_PREFIX`], and an execution role
/// IAM holds that may read the bucket's objects.
async fn emulator_with_model_data(role_name: &str) -> (Emulator, String) {
    let emulator = Emulator::new();
    emulator.given_bucket(BUCKET).await;
    emulator
        .given_object(BUCKET, &format!("{FILLED_PREFIX}model.tar.gz"), "an archive")
        .await;
    let role = emulator
        .given_role(role_name, &trust_for(SERVICE_PRINCIPAL))
        .await;
    emulator.given_s3_read_grant(role_name).await;
    (emulator, role)
}

/// RULE: a container that hosts MULTIPLE models is registered against the location it loads
/// them out of whether or not that location holds an object yet, while a container that hosts
/// ONE model is refused when its model data names no object — the mode is what decides, not the
/// listing.
#[tokio::test]
async fn a_multi_model_container_is_registered_against_a_prefix_that_is_still_empty() {
    let (emulator, role) = emulator_with_model_data("multi-model-reader").await;
    let empty = format!("s3://{BUCKET}/{EMPTY_PREFIX}");
    let filled = format!("s3://{BUCKET}/{FILLED_PREFIX}");

    // (case, the members laid over the create, the location the refusal must name — `None`
    // for a row the create accepts)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a multi-model container over a prefix holding nothing",
            json!({ "PrimaryContainer": container(&empty, Some("MultiModel")) }),
            None,
        ),
        (
            "a multi-model container over a prefix holding an object",
            json!({ "PrimaryContainer": container(&filled, Some("MultiModel")) }),
            None,
        ),
        (
            "a multi-model container whose model data source names an empty prefix",
            json!({
                "PrimaryContainer": {
                    "Image": format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/knn:1"),
                    "Mode": "MultiModel",
                    "ModelDataSource": {
                        "S3DataSource": {
                            "S3Uri": empty,
                            "S3DataType": "S3Prefix",
                            "CompressionType": "None",
                        },
                    },
                },
            }),
            None,
        ),
        (
            "a multi-model container of the inference pipeline",
            json!({
                "Containers": [
                    container(&filled, Some("SingleModel")),
                    container(&empty, Some("MultiModel")),
                ],
            }),
            None,
        ),
        (
            "a single-model container over a prefix holding nothing",
            json!({ "PrimaryContainer": container(&empty, Some("SingleModel")) }),
            Some(&empty),
        ),
        (
            "a container naming no mode at all over a prefix holding nothing",
            json!({ "PrimaryContainer": container(&empty, None) }),
            Some(&empty),
        ),
        (
            "a single-model container of the pipeline beside a multi-model one",
            json!({
                "Containers": [
                    container(&empty, Some("MultiModel")),
                    container(&empty, Some("SingleModel")),
                ],
            }),
            Some(&empty),
        ),
    ];

    for (index, (case, members, refused_uri)) in rows.into_iter().enumerate() {
        let name = format!("multimodel{index}");
        let mut body = json!({ "ModelName": name, "ExecutionRoleArn": role });
        for (member, value) in members.as_object().expect("the row's members are an object") {
            body[member] = value.clone();
        }
        let (status, answered) = emulator.sagemaker("CreateModel", &body).await;
        let (read_status, read) = emulator
            .sagemaker("DescribeModel", &json!({ "ModelName": name }))
            .await;

        let Some(refused_uri) = refused_uri else {
            assert_eq!(
                status, 200,
                "case {case:?}: a multi-model container's prefix backs a valid model, got \
                 {status} with {answered}"
            );
            assert_eq!(
                read_status, 200,
                "case {case:?}: the accepted create must store the model, got {read_status} \
                 with {read}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: a single model's archive must be there, got {status} with {answered}"
        );
        assert_eq!(
            message(&answered),
            format!("Could not find model data at {refused_uri}."),
            "case {case:?}: the refusal must name the location, got {:?}",
            message(&answered)
        );
        assert_eq!(
            read_status, 400,
            "case {case:?}: a refused create must store nothing, got {read_status} with {read}"
        );
    }
}

/// RULE: the deployment resolves what the create resolved, so an endpoint hosting a
/// multi-model container whose prefix is still empty comes into service — the documented order
/// (create the model against the prefix, deploy it, then add artifacts) reaches a serving
/// endpoint — while the same prefix behind a single-model container is refused at the create
/// and never reaches a deployment at all.
#[tokio::test]
async fn an_endpoint_over_an_empty_multi_model_prefix_comes_into_service() {
    let (emulator, role) = emulator_with_model_data("multi-model-hosting").await;
    let empty = format!("s3://{BUCKET}/{EMPTY_PREFIX}");
    let case = "an endpoint over an empty multi-model prefix";

    emulator
        .sagemaker_ok(
            case,
            "CreateModel",
            &json!({
                "ModelName": "multi-model-hosted",
                "PrimaryContainer": container(&empty, Some("MultiModel")),
                "ExecutionRoleArn": role,
            }),
        )
        .await;
    emulator
        .sagemaker_ok(
            case,
            "CreateEndpointConfig",
            &json!({
                "EndpointConfigName": "multi-model-config",
                "ProductionVariants": [{
                    "VariantName": "AllTraffic",
                    "ModelName": "multi-model-hosted",
                    "InstanceType": "ml.m5.large",
                    "InitialInstanceCount": 1,
                }],
            }),
        )
        .await;
    emulator
        .sagemaker_ok(
            case,
            "CreateEndpoint",
            &json!({
                "EndpointName": "multi-model-endpoint",
                "EndpointConfigName": "multi-model-config",
            }),
        )
        .await;

    // Wait for the CONDITION the clock owes — the endpoint leaving `Creating` — rather than
    // for a span of this host's time.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let settled = loop {
        let read = emulator
            .sagemaker_ok(
                case,
                "DescribeEndpoint",
                &json!({ "EndpointName": "multi-model-endpoint" }),
            )
            .await;
        if SETTLED_ENDPOINT_STATUSES.contains(&str_field(&read, "EndpointStatus").as_str()) {
            break read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the endpoint never settled; last read {read}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    };
    assert_eq!(
        str_field(&settled, "EndpointStatus"),
        "InService",
        "case {case:?}: a multi-model prefix that is still empty must serve, got {settled}"
    );
    assert!(
        settled.get("FailureReason").is_none(),
        "case {case:?}: nothing failed, got {settled}"
    );
    assert_eq!(
        role,
        role_arn("multi-model-hosting"),
        "case {case:?}: the role of this account carries its own ARN"
    );
}
