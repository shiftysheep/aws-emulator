// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP cover for how long the EC2 instance an image build runs on LIVES.
//!
//! Every case drives the real wire path (the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers) with the emulator's own Amazon
//! EC2 mounted beside imagebuilder on one engine, exactly the way the assembled emulator runs
//! them — because the build instance is EC2's resource, so what is asserted about it is what EC2
//! itself answers, read back through `ec2:DescribeInstances`.
//!
//! THE RULE: an infrastructure configuration is "the environment in which your image will be
//! built and tested", so the instance it describes exists for as long as that image creation
//! does: "Image Builder terminates build and test instances when image creation ENDS"
//! (`terminateInstanceOnCompletion`), not when one stage of the creation is behind the build.
//! WHETHER it is terminated then is the configuration's to state, one answer per way a build can
//! end: a build that ends without a failure answers to `terminateInstanceOnCompletion`, and one
//! whose work could not be done to `terminateInstanceOnFailure`, whose own documentation says
//! what retaining it is for — "When `false`, Image Builder retains the instance so that you can
//! debug it."
//!
//! The rows span what the rule generalises over: whether the configuration states that member at
//! all, each value it admits, and how the build ENDS — one that runs every stage to its available
//! status and one something cancels part way through, both of which end "without a failure".

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The Region every case signs for; the resources it creates carry it.
const REGION: &str = "us-west-2";

/// How long a case waits for a condition it polls for before giving up. Generous: a build passes
/// through several spans (`crate::state::IMAGE_BUILD_SPAN`) and what a case asserts is the
/// CONDITION it polls for, never how fast the host reached it.
const CONDITION_DEADLINE: Duration = Duration::from_secs(120);

/// How long a case waits between two reads while polling for that condition.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The tag Image Builder files the ARN of the build that produced a resource under, which is how
/// the instance one build runs on is told from any other instance of the account.
const EC2_IMAGE_BUILDER_ARN_TAG: &str = "Ec2ImageBuilderArn";

/// The root device type an AMI a build can be made of reports (`ec2:Image`'s `RootDeviceType`).
const EBS_ROOT_DEVICE_TYPE: &str = "ebs";

/// A build component document: one `build` phase, which is all a recipe these cases reference
/// needs.
const BUILD_DOCUMENT: &str = "name: HelloWorld\nschemaVersion: 1.0\nphases:\n  - name: build\n    steps:\n      - name: Greet\n        action: ExecuteBash\n        inputs:\n          commands:\n            - echo hello\n";

/// The end states a build ends in ("ends in the AVAILABLE, FAILED, or CANCELLED state", the
/// modelled `ImageState`'s `status`), which is what "image creation ends" means.
const END_STATUSES: &[&str] = &["AVAILABLE", "FAILED", "CANCELLED"];

/// The status a build that ran every stage ends in.
const AVAILABLE_STATUS: &str = "AVAILABLE";

/// The status a build something stopped ends in.
const CANCELLED_STATUS: &str = "CANCELLED";

/// The instance states an instance that has been GIVEN BACK is in (`ec2:InstanceState`'s `Name`):
/// one on its way out and one already gone.
const GIVEN_BACK_STATES: &[&str] = &["shutting-down", "terminated"];

/// One emulator: imagebuilder and Amazon EC2 on a single shared engine behind the production
/// router — what `build_router` assembles, narrowed to the two services under test.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// An EC2 client over the router's own in-process callback: no socket is opened and nothing
/// leaves the process, and the endpoint below is only the address that transport routes on.
fn ec2_client(router: &MultiServiceRouter) -> ::aws_sdk_ec2::Client {
    let callback = EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

/// One Amazon-published Amazon EBS-backed image of the account's own catalog, read from EC2
/// rather than written here: the published images a fresh account already has are the ones it can
/// build from.
async fn published_base_image(router: &MultiServiceRouter) -> String {
    let answered = ec2_client(router)
        .describe_images()
        .owners("amazon")
        .send()
        .await
        .expect("ec2:DescribeImages answers");
    answered
        .images()
        .iter()
        .find(|image| {
            image.root_device_type().map(|value| value.as_str()) == Some(EBS_ROOT_DEVICE_TYPE)
        })
        .and_then(|image| image.image_id())
        .expect("the account's catalog holds an Amazon EBS-backed image")
        .to_string()
}

/// A request signed for `imagebuilder` in [`REGION`]: the signal the router routes on and the
/// handlers read the Region from.
fn request(method: &str, uri: &str, body: Option<&Value>) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one imagebuilder call.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(method, uri, body)).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed)
}

/// Assert one call succeeded and answer the member `name` of its body.
async fn created(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: &Value,
    name: &str,
) -> String {
    let (status, answer) = call(router, method, uri, Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {answer}"
    );
    answer
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected text in {name} of {answer}"))
        .to_string()
}

/// `CreateComponent` for `name`, answering its build version ARN.
async fn create_component(router: &MultiServiceRouter, name: &str) -> String {
    let body = json!({
        "name": name,
        "semanticVersion": "1.0.0",
        "platform": "Linux",
        "clientToken": format!("component-{name}"),
        "data": BUILD_DOCUMENT,
    });
    created(
        router,
        &format!("create the component {name}"),
        "PUT",
        "/CreateComponent",
        &body,
        "componentBuildVersionArn",
    )
    .await
}

/// `CreateImageRecipe` for `name` over `base_image`, answering the recipe's ARN.
async fn create_recipe(
    router: &MultiServiceRouter,
    name: &str,
    base_image: &str,
    component_arn: &str,
) -> String {
    let body = json!({
        "name": name,
        "semanticVersion": "1.0.0",
        "parentImage": base_image,
        "clientToken": format!("recipe-{name}"),
        "components": [{ "componentArn": component_arn }],
    });
    created(
        router,
        &format!("create the image recipe {name}"),
        "PUT",
        "/CreateImageRecipe",
        &body,
        "imageRecipeArn",
    )
    .await
}

/// `CreateInfrastructureConfiguration` for `name`, carrying `terminate_on_completion` where the
/// row states that member at all, and answering its ARN.
async fn create_configuration(
    router: &MultiServiceRouter,
    name: &str,
    terminate_on_completion: Option<bool>,
) -> String {
    let mut body = json!({
        "name": name,
        "clientToken": format!("configuration-{name}"),
        "instanceProfileName": "EC2InstanceProfileForImageBuilder",
    });
    if let Some(stated) = terminate_on_completion {
        body["terminateInstanceOnCompletion"] = json!(stated);
    }
    created(
        router,
        &format!("create the infrastructure configuration {name}"),
        "PUT",
        "/CreateInfrastructureConfiguration",
        &body,
        "infrastructureConfigurationArn",
    )
    .await
}

/// `CreateImage` of `recipe_arn` under `configuration_arn`, answering the build version ARN it
/// queued.
async fn create_image(
    router: &MultiServiceRouter,
    recipe_arn: &str,
    configuration_arn: &str,
    token: &str,
) -> String {
    let body = json!({
        "imageRecipeArn": recipe_arn,
        "infrastructureConfigurationArn": configuration_arn,
        "clientToken": token,
    });
    created(
        router,
        &format!("queue the build {token}"),
        "PUT",
        "/CreateImage",
        &body,
        "imageBuildVersionArn",
    )
    .await
}

/// The ARN `reference` as it rides in a `@httpQuery` member of a signed request.
fn encoded(reference: &str) -> String {
    percent_encoding::utf8_percent_encode(reference, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The status the build version `reference` reports now, read through `GetImage`.
async fn build_status(router: &MultiServiceRouter, case: &str, reference: &str) -> String {
    let uri = format!("/GetImage?imageBuildVersionArn={}", encoded(reference));
    let (status, answer) = call(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetImage, got {status} with {answer}"
    );
    answer
        .get("image")
        .and_then(|image| image.get("state"))
        .and_then(|state| state.get("status"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected the build's status in {answer}"))
        .to_string()
}

/// The state EC2 reports for the instance the build `reference` runs on — the one carrying the
/// service's own tag for that build — and `None` while the account holds no such instance.
async fn build_instance_state(router: &MultiServiceRouter, reference: &str) -> Option<String> {
    let answered = ec2_client(router)
        .describe_instances()
        .send()
        .await
        .expect("ec2:DescribeInstances answers");
    answered
        .reservations()
        .iter()
        .flat_map(::aws_sdk_ec2::types::Reservation::instances)
        .find(|instance| {
            instance.tags().iter().any(|tag| {
                tag.key() == Some(EC2_IMAGE_BUILDER_ARN_TAG) && tag.value() == Some(reference)
            })
        })
        .and_then(|instance| instance.state())
        .and_then(|state| state.name())
        .map(|name| name.as_str().to_string())
}

/// Whether `state` is one an instance that has been given back is in.
fn given_back(state: &str) -> bool {
    GIVEN_BACK_STATES.contains(&state)
}

/// Wait until the build `reference` runs on an instance EC2 holds, and answer the state that
/// instance is in — polling for the CONDITION, never waiting out a fixed time.
async fn poll_for_build_instance(router: &MultiServiceRouter, case: &str, reference: &str) -> String {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        if let Some(state) = build_instance_state(router, reference).await {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the build launched no instance before the deadline"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until the build `reference` reports one of the end states a build ends in, and answer
/// the one it ended in.
async fn poll_for_build_end(router: &MultiServiceRouter, case: &str, reference: &str) -> String {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let status = build_status(router, case, reference).await;
        if END_STATUSES.contains(&status.as_str()) {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the build had not ended before the deadline, last status {status:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until the instance the build `reference` ran on has been given back.
async fn poll_for_given_back_instance(router: &MultiServiceRouter, case: &str, reference: &str) {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let state = build_instance_state(router, reference).await;
        if state.as_deref().is_none_or(given_back) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the build instance was still {state:?} after the build ended"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: what the build's configuration states about terminating its instances, and whether
/// the instance is expected to be given back when that build ends.
struct Row {
    /// The case name every assertion of the row names.
    case: &'static str,
    /// The `terminateInstanceOnCompletion` the configuration carries, and `None` for one that
    /// states the member not at all.
    terminate_on_completion: Option<bool>,
    /// Whether the instance is given back once image creation ends.
    given_back_at_the_end: bool,
}

/// RULE: the instance an image build runs on lives for as long as that image creation does — it
/// is not given back while the build has not ended — and it is terminated when the build ends
/// only where the infrastructure configuration it ran under asks for that.
#[tokio::test]
async fn a_build_instance_lives_until_its_image_creation_ends() {
    let router = emulator();
    let base_image = published_base_image(&router).await;
    let component = create_component(&router, "greet").await;
    let recipe = create_recipe(&router, "built-image", &base_image, &component).await;

    let rows: &[Row] = &[
        Row {
            case: "a configuration that states nothing about terminating its instances",
            terminate_on_completion: None,
            given_back_at_the_end: true,
        },
        Row {
            case: "a configuration that asks for them to be terminated",
            terminate_on_completion: Some(true),
            given_back_at_the_end: true,
        },
        Row {
            case: "a configuration that asks for them to be retained",
            terminate_on_completion: Some(false),
            given_back_at_the_end: false,
        },
    ];

    // Every build is queued first and polled for afterwards: the builds are independent, and the
    // row that RETAINS its instance is told apart from one whose termination has merely not
    // happened yet by a row that does terminate having terminated its own.
    let mut queued: Vec<(&Row, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let configuration =
            create_configuration(&router, &format!("infra-{index}"), row.terminate_on_completion)
                .await;
        let build = create_image(
            &router,
            &recipe,
            &configuration,
            &format!("queue-build-{index}"),
        )
        .await;
        queued.push((row, build));
    }

    // While a build has NOT ended, the instance it runs on is one EC2 still holds: the build
    // instance outlives the AMI the build makes of it, which is one stage of the creation rather
    // than its end.
    for (row, build) in &queued {
        let case = row.case;
        poll_for_build_instance(&router, case, build).await;
        let deadline = Instant::now() + CONDITION_DEADLINE;
        let mut observed_while_running = 0_u32;
        loop {
            // The instance is read FIRST and the build's status AFTERWARDS, so a status that
            // reports the build still running was read after the instance was looked at: an
            // instance given back at the END of a build cannot be read as gone before that end
            // was observed.
            let state = build_instance_state(&router, build).await;
            let status = build_status(&router, case, build).await;
            let ended = END_STATUSES.contains(&status.as_str());
            if !ended {
                let state = state.unwrap_or_else(|| {
                    panic!("case {case:?}: expected the build instance while the build reported {status:?}")
                });
                assert!(
                    !given_back(&state),
                    "case {case:?}: expected the build instance to live while the build reported \
                     {status:?}, got {state:?}"
                );
                observed_while_running += 1;
            }
            if ended {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the build had not ended before the deadline, last status \
                 {status:?}"
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
        assert!(
            observed_while_running > 0,
            "case {case:?}: expected at least one read of the build instance while the build was \
             still running, got {observed_while_running}"
        );
        let ended = build_status(&router, case, build).await;
        assert_eq!(
            ended, AVAILABLE_STATUS,
            "case {case:?}: expected the build that ran every stage to end {AVAILABLE_STATUS}, \
             got {ended:?}"
        );
    }

    // Once a build has ended, the instance is given back exactly where the configuration asks
    // for it. The rows that terminate are waited for first, so the row that retains its instance
    // is asserted against a clock that has already given another build's instance back.
    for (row, build) in &queued {
        if row.given_back_at_the_end {
            poll_for_given_back_instance(&router, row.case, build).await;
        }
    }
    for (row, build) in &queued {
        if !row.given_back_at_the_end {
            let state = build_instance_state(&router, build).await.unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected EC2 to still hold the retained build instance",
                    row.case
                )
            });
            assert!(
                !given_back(&state),
                "case {:?}: expected the build instance to be retained after the build ended, \
                 got {state:?}",
                row.case
            );
        }
    }
}

/// RULE's other ending: a build something CANCELS also ends "without a failure", so the instance
/// it ran on is given back on the same terms — once that cancellation has stopped the build, not
/// when the call that asked for it answered.
#[tokio::test]
async fn a_cancelled_builds_instance_is_given_back_when_the_cancellation_has_stopped_it() {
    let case = "a build a caller cancels part way through";
    let router = emulator();
    let base_image = published_base_image(&router).await;
    let component = create_component(&router, "greet").await;
    let recipe = create_recipe(&router, "cancelled-image", &base_image, &component).await;
    let configuration = create_configuration(&router, "infra-cancelled", None).await;
    let build = create_image(&router, &recipe, &configuration, "queue-cancelled-build").await;

    let state = poll_for_build_instance(&router, case, &build).await;
    assert!(
        !given_back(&state),
        "case {case:?}: expected the build to be running on its instance, got {state:?}"
    );

    let cancelled = created(
        &router,
        case,
        "PUT",
        "/CancelImageCreation",
        &json!({ "imageBuildVersionArn": build, "clientToken": "cancel-the-build" }),
        "imageBuildVersionArn",
    )
    .await;
    assert_eq!(
        cancelled, build,
        "case {case:?}: expected the cancellation to answer for the build it stopped"
    );

    let ended = poll_for_build_end(&router, case, &build).await;
    assert_eq!(
        ended, CANCELLED_STATUS,
        "case {case:?}: expected the cancelled build to end {CANCELLED_STATUS}, got {ended:?}"
    );
    poll_for_given_back_instance(&router, case, &build).await;
}
