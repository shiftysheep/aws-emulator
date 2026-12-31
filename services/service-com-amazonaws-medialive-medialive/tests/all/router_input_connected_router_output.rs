// SPDX-License-Identifier: CC0-1.0

//! WHICH MediaConnect Router output feeds a router input of this service, across the two
//! services the answer spans — MediaLive and MediaConnect, mounted on ONE engine in this
//! crate's own test binary.
//!
//! RULE: `RouterDestination$RouterOutputArn` is "ARN of the output from MediaConnect Router
//! currently connected to this input"
//! (`smithy_query(query="shape",shape="RouterDestination")`), and no request of this service
//! can set it — `CreateInput`'s `RouterSettings` carries `RouterDestinationSettings`, whose
//! only member is an Availability Zone. The connection is made on the MediaConnect side, by a
//! router output whose configuration names both `mediaLiveInputArn` and
//! `mediaLivePipelineId`, and broken by the update that omits that pair
//! (`smithy_query(query="shape",shape="MediaLiveInputRouterOutputConfiguration",
//! model_path="services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json")`).
//! So every read of the input reports, on the destination of the pipeline a router output
//! names, that output's ARN — and reports none once the output is disconnected or gone.
//!
//! The same connection decides what each service refuses while it stands: MediaLive refuses
//! `DeleteInput` with `ConflictException` (409) naming the connected output, MediaConnect
//! refuses `DeleteRouterOutput` with `BadRequestException` (400), both resources survive the
//! refusal, and both deletes are accepted once the disconnecting update has run.
//!
//! The rows vary what the rule generalises over: how many destinations the input has (a
//! single-pipeline input and a standard two-pipeline one), WHICH pipeline a router output
//! names, how many router outputs the account holds, which read reports the destination
//! (`DescribeInput` and `ListInputs`), and whether the connection has been broken yet.
//!
//! Why the suite mounts two services: the input and its destinations are MediaLive's, the
//! connection and the router output are MediaConnect's, so the rule is observable only where
//! both answer on one engine. It is mounted in THIS crate's test binary rather than the
//! router's, because that one target links every service crate of the workspace and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every call below is signed for, and so the region both services mint their
/// ARNs in.
const REGION: &str = "us-west-2";

/// The collection URI `CreateInput` and `ListInputs` are bound to
/// (`smithy_query(query="operation",operation="CreateInput,ListInputs")`: POST and GET
/// /prod/inputs).
const INPUTS: &str = "/prod/inputs";

/// The collection URI `CreateRouterOutput` is bound to
/// (`smithy_query(query="operation",operation="CreateRouterOutput")`: POST /v1/routerOutput).
const ROUTER_OUTPUTS: &str = "/v1/routerOutput";

/// The two services this rule spans, over ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These suites exercise service behaviour, not request signing.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_mediaconnect_mediaconnect::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_medialive_medialive::EmulatedService::new(
        engine,
    ));
    router
}

/// Dispatch one restJson1 request signed for `signing_name`, which is what the router picks
/// the service from, and read back its status, its error code and its JSON body.
async fn dispatch(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Option<String>, Value) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    let bytes = response.into_body().to_vec();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, code, parsed)
}

/// One MediaLive call.
async fn medialive(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Option<String>, Value) {
    dispatch(router, "medialive", method, path, body).await
}

/// One MediaConnect call.
async fn mediaconnect(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Option<String>, Value) {
    dispatch(router, "mediaconnect", method, path, body).await
}

/// Create one MEDIACONNECT_ROUTER input with one destination per `zones` entry and answer
/// `(id, arn)`.
///
/// "Destinations for the input from MediaConnect Router. Provide one for a single-pipeline
/// input and two for a standard input"
/// (`smithy_query(query="shape",shape="RouterSettings",member="Destinations")`), which is why
/// the rows below create one of each.
async fn create_router_input(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    zones: &[&str],
) -> (String, String) {
    let (status, code, created) = medialive(
        router,
        "POST",
        INPUTS,
        Some(json!({
            "name": name,
            "type": "MEDIACONNECT_ROUTER",
            "requestId": format!("{name}-token"),
            "routerSettings": {
                "destinations": zones
                    .iter()
                    .map(|zone| json!({ "availabilityZoneName": zone }))
                    .collect::<Vec<Value>>(),
                "encryptionType": "AUTOMATIC",
            },
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "case {case:?}: CreateInput expected 201, got {status} {code:?}: {created}"
    );
    let input = &created["input"];
    (
        input["id"].as_str().unwrap_or_default().to_string(),
        input["arn"].as_str().unwrap_or_default().to_string(),
    )
}

/// Create one router output connected to `pipeline_id` of the MediaLive input `input_arn`,
/// and answer its ARN. `connected` false creates the same output with NEITHER connecting
/// member, which is the disconnected form of the same configuration.
async fn create_router_output(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    connection: Option<(&str, &str)>,
) -> String {
    let mut media_live = json!({
        "destinationTransitEncryption": {
            "encryptionKeyType": "AUTOMATIC",
            "encryptionKeyConfiguration": { "automatic": {} },
        },
    });
    if let Some((input_arn, pipeline_id)) = connection {
        media_live["mediaLiveInputArn"] = json!(input_arn);
        media_live["mediaLivePipelineId"] = json!(pipeline_id);
    }
    let (status, code, created) = mediaconnect(
        router,
        "POST",
        ROUTER_OUTPUTS,
        Some(json!({
            "name": name,
            "configuration": { "mediaLiveInput": media_live },
            "maximumBitrate": 10_000_000_i64,
            "routingScope": "REGIONAL",
            "tier": "OUTPUT_20",
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "case {case:?}: CreateRouterOutput expected 201, got {status} {code:?}: {created}"
    );
    created["routerOutput"]["arn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Disconnect the router output `arn` from the MediaLive input, the way the model documents
/// ("to disconnect it, call the update operation and omit both fields while keeping this
/// configuration object").
async fn disconnect_router_output(router: &MultiServiceRouter, case: &str, arn: &str) {
    let (status, code, updated) = mediaconnect(
        router,
        "PUT",
        &format!("{ROUTER_OUTPUTS}/{arn}"),
        Some(json!({
            "configuration": { "mediaLiveInput": {
                "destinationTransitEncryption": {
                    "encryptionKeyType": "AUTOMATIC",
                    "encryptionKeyConfiguration": { "automatic": {} },
                },
            }},
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (202, None),
        "case {case:?}: the disconnecting UpdateRouterOutput expected 202, got {status} \
         {code:?}: {updated}"
    );
}

/// The `routerOutputArn` of each destination `DescribeInput` reports for `id`, in the order
/// the list carries them — `None` for a destination no router output feeds.
async fn described_destinations(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
) -> Vec<Option<String>> {
    let (status, code, described) =
        medialive(router, "GET", &format!("{INPUTS}/{id}"), None).await;
    assert_eq!(
        (status, code.as_deref()),
        (200, None),
        "case {case:?}: DescribeInput expected 200, got {status} {code:?}: {described}"
    );
    destinations_of(&described)
}

/// The same reading, off one input's projection.
fn destinations_of(input: &Value) -> Vec<Option<String>> {
    input["routerSettings"]["destinations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|destination| {
            destination["routerOutputArn"]
                .as_str()
                .map(ToString::to_string)
        })
        .collect()
}

/// The Availability Zones each row's destinations name. Any zone name is accepted by the
/// member ("the Availability Zone (AZ) names of the AZs this destination is created in"), and
/// these are published zones of [`REGION`].
const ZONES: [&str; 2] = ["us-west-2a", "us-west-2b"];

/// Every read of a router input names the router output connected to each of its pipelines,
/// and names none once the connection is broken.
#[tokio::test]
async fn a_router_input_names_the_router_output_connected_to_each_pipeline() {
    let router = emulator();

    // A standard two-pipeline input and a single-pipeline one, so the per-pipeline mapping is
    // observable rather than assumed.
    let (standard_id, standard_arn) =
        create_router_input(&router, "two destinations", "rtrin-standard", &ZONES).await;
    let (single_id, single_arn) =
        create_router_input(&router, "one destination", "rtrin-single", &ZONES[..1]).await;

    // Nothing is connected to a new input, whatever its pipeline count.
    for (case, id, count) in [
        ("two destinations", &standard_id, 2),
        ("one destination", &single_id, 1),
    ] {
        let destinations = described_destinations(&router, case, id).await;
        assert_eq!(
            destinations,
            vec![None; count],
            "case {case:?}: a new router input names no connected output, got {destinations:?}"
        );
    }

    // One output per pipeline of the standard input, one for the single-pipeline input, and
    // one connected to NOTHING, so the reads below have to pick the outputs by the input and
    // the pipeline they name rather than by what the store happens to hold.
    let second_pipeline =
        create_router_output(&router, "pipeline 1", "rtrout-1", Some((&standard_arn, "PIPELINE_1")))
            .await;
    let first_pipeline =
        create_router_output(&router, "pipeline 0", "rtrout-0", Some((&standard_arn, "PIPELINE_0")))
            .await;
    let single_pipeline = create_router_output(
        &router,
        "single pipeline",
        "rtrout-single",
        Some((&single_arn, "PIPELINE_0")),
    )
    .await;
    let unconnected = create_router_output(&router, "connected to nothing", "rtrout-free", None)
        .await;

    let expected_standard = vec![
        Some(first_pipeline.clone()),
        Some(second_pipeline.clone()),
    ];
    let expected_single = vec![Some(single_pipeline.clone())];
    assert_ne!(
        unconnected, first_pipeline,
        "setup: the unconnected output is a router output of its own, got {unconnected}"
    );

    // Every read of the input reports the connection: the describe and the listing alike.
    for read in 1..=2 {
        let described = described_destinations(&router, "two destinations", &standard_id).await;
        assert_eq!(
            described, expected_standard,
            "case \"two destinations\" (read {read}): each destination names the output \
             connected to its pipeline, got {described:?}"
        );
        let described = described_destinations(&router, "one destination", &single_id).await;
        assert_eq!(
            described, expected_single,
            "case \"one destination\" (read {read}): the destination names the output \
             connected to it, got {described:?}"
        );
    }

    let (status, code, listed) = medialive(&router, "GET", INPUTS, None).await;
    assert_eq!(
        (status, code.as_deref()),
        (200, None),
        "ListInputs expected 200, got {status} {code:?}: {listed}"
    );
    for (case, id, expected) in [
        ("two destinations", &standard_id, &expected_standard),
        ("one destination", &single_id, &expected_single),
    ] {
        let entry = listed["inputs"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|input| input["id"].as_str() == Some(id.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the listing holds the input: {listed}"));
        assert_eq!(
            &destinations_of(&entry),
            expected,
            "case {case:?}: the listing reports the same connection the describe does, got \
             {entry}"
        );
    }

    // The disconnecting update clears the destination it was connected to, and only that one.
    disconnect_router_output(&router, "two destinations", &first_pipeline).await;
    let described = described_destinations(&router, "two destinations", &standard_id).await;
    assert_eq!(
        described,
        vec![None, Some(second_pipeline.clone())],
        "a disconnected output leaves its destination and the other one keeps its output, got \
         {described:?}"
    );
    let described = described_destinations(&router, "one destination", &single_id).await;
    assert_eq!(
        described, expected_single,
        "another input's connection is untouched by the disconnect, got {described:?}"
    );
}

/// While a router output feeds an input, neither end can be deleted: MediaLive refuses the
/// input's delete naming the output, MediaConnect refuses the output's delete, both survive,
/// and both deletes are accepted once the connection is broken.
#[tokio::test]
async fn neither_end_of_a_connected_pair_is_deletable_until_it_is_disconnected() {
    let router = emulator();
    let case = "a connected pair";
    let (id, arn) = create_router_input(&router, case, "rtrin-guarded", &ZONES).await;
    let output_arn =
        create_router_output(&router, case, "rtrout-guarded", Some((&arn, "PIPELINE_0"))).await;

    // MediaLive's end: the input's delete is the modelled conflict, and the sentence names the
    // output the caller must disconnect — a value read out of state, not out of the request.
    let (status, code, refused) =
        medialive(&router, "DELETE", &format!("{INPUTS}/{id}"), None).await;
    assert_eq!(
        (status, code.as_deref(), refused["message"].as_str()),
        (
            409,
            Some("ConflictException"),
            Some(
                format!(
                    "The MediaConnect Router output {output_arn} is still connected to this \
                     input. Disconnect the output and try again."
                )
                .as_str()
            ),
        ),
        "case {case:?}: DeleteInput is refused while the output is connected, got {status} \
         {code:?}: {refused}"
    );
    let destinations = described_destinations(&router, case, &id).await;
    assert_eq!(
        destinations,
        vec![Some(output_arn.clone()), None],
        "case {case:?}: the refused delete left the input and its connection alone, got \
         {destinations:?}"
    );

    // MediaConnect's end: the output's delete is that service's validation refusal.
    let (status, code, refused) = mediaconnect(
        &router,
        "DELETE",
        &format!("{ROUTER_OUTPUTS}/{output_arn}"),
        None,
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (400, Some("BadRequestException")),
        "case {case:?}: DeleteRouterOutput is refused while the input is connected, got \
         {status} {code:?}: {refused}"
    );
    let (status, code, read) = mediaconnect(
        &router,
        "GET",
        &format!("{ROUTER_OUTPUTS}/{output_arn}"),
        None,
    )
    .await;
    assert_eq!(
        (status, code.as_deref(), read["routerOutput"]["arn"].as_str()),
        (200, None, Some(output_arn.as_str())),
        "case {case:?}: the refused delete left the router output in the account, got {status} \
         {code:?}: {read}"
    );

    // Once the connection is broken, the SAME two deletes are accepted.
    disconnect_router_output(&router, case, &output_arn).await;
    let destinations = described_destinations(&router, case, &id).await;
    assert_eq!(
        destinations,
        vec![None, None],
        "case {case:?}: the input names no output once it is disconnected, got {destinations:?}"
    );

    let (status, code, deleted) =
        medialive(&router, "DELETE", &format!("{INPUTS}/{id}"), None).await;
    assert_eq!(
        (status, code.as_deref()),
        (200, None),
        "case {case:?}: DeleteInput is accepted once the output is disconnected, got {status} \
         {code:?}: {deleted}"
    );
    let (status, code, deleted) = mediaconnect(
        &router,
        "DELETE",
        &format!("{ROUTER_OUTPUTS}/{output_arn}"),
        None,
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (202, None),
        "case {case:?}: DeleteRouterOutput is accepted once the input is disconnected, got \
         {status} {code:?}: {deleted}"
    );
}
