// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the IN-FLIGHT window of a build a pipeline execution queued over
//! infrastructure that CAN be realised, and for the cancellation that lands inside it.
//!
//! Every case drives the real wire path (the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers), with the emulator's own
//! Amazon EC2 mounted beside imagebuilder on one engine, exactly the way the assembled emulator
//! runs them — so every security group and subnet a case names is one EC2 itself answers for,
//! and the network each configuration names is one EC2 holds.
//!
//! The rules under test:
//!
//! * `StartImagePipelineExecution` "returns as soon as Image Builder creates the new image
//!   resource and queues the build. Use the returned imageBuildVersionArn with GetImage to
//!   track build progress"
//!   (`smithy_query(query="doc",shape="StartImagePipelineExecution")`), and `ImageState`'s
//!   `status` is "the status of the image. A new image moves through build, test, and
//!   distribution statuses during creation, and ends in the `AVAILABLE`, `FAILED`, or
//!   `CANCELLED` state" (`smithy_query(query="shape",shape="ImageState")`). So a build a
//!   pipeline execution queued is OBSERVABLY running whether or not its infrastructure can be
//!   realised: it reports a status that is not an end state from the instant it is queued, and
//!   reaches the BUILDING stage — the stage the image itself is built in, which every build
//!   passes through — before it ends.
//! * `CancelImageCreation` "can only be used on images in a non-terminal state. Cancellation is
//!   asynchronous: the request returns immediately, then Image Builder stops the running build
//!   and moves the image to the CANCELLED state"
//!   (`smithy_query(query="doc",shape="CancelImageCreation")`). So a cancellation asked for
//!   inside that window is accepted (HTTP 200, naming the build version it stopped) and the
//!   build settles on the terminal `CANCELLED` status — never on `AVAILABLE`, however
//!   realisable the infrastructure it was told to build on was.
//!
//! The rows span what those rules generalise over: which parts of the network the configuration
//! names (a security group with a subnet, a security group alone, none at all — every id one
//! EC2 holds, so every row is a build whose work CAN be done) and whether the build runs its
//! tests, which is what decides whether a test stage runs between the build and distribution
//! stages.
//!
//! The harness is the sibling suite [`super::image_build_lifecycle`]'s: one emulator with EC2
//! beside imagebuilder, one signed call, and one reader of an answer — borrowed rather than kept
//! a second time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::image_build_lifecycle::{
    assert_ok, call, create_component, create_configuration, create_pipeline, create_recipe,
    emulator, encode, held_ami_id, held_security_group_id, held_subnet_id, image_status,
    start_pipeline, text, AVAILABLE_STATUS, FAILED_STATUS, IN_FLIGHT_STATUSES,
};

/// The stage the image itself is built in, which every build passes through: the modelled
/// `ImageStatus` value a client watching a queued build waits for
/// (`smithy_query(query="shape",shape="ImageStatus")`).
const BUILDING_STATUS: &str = "BUILDING";

/// The terminal status a build something stopped settles on, which `CancelImageCreation`
/// "moves the image to".
const CANCELLED_STATUS: &str = "CANCELLED";

/// The three statuses a build ENDS in ("ends in the `AVAILABLE`, `FAILED`, or `CANCELLED`
/// state"), which is what a case polling for a settled build waits for.
const END_STATUSES: &[&str] = &[AVAILABLE_STATUS, FAILED_STATUS, CANCELLED_STATUS];

/// How long a case waits for a condition it polls for before giving up. Generous: a build's own
/// stages take a few seconds each (`crate::state::IMAGE_BUILD_SPAN`) and its cancellation its
/// own span (`crate::state::IMAGE_CANCELLATION_SPAN`), and what a case asserts is the CONDITION
/// it polls for, never how fast the host reached it.
const CONDITION_DEADLINE: Duration = Duration::from_secs(120);

/// How long a case waits between two reads while polling for that condition.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `image` a successful `GetImage` of `reference` answered.
async fn read_image(router: &MultiServiceRouter, case: &str, reference: &str) -> Value {
    let uri = format!("/GetImage?imageBuildVersionArn={}", encode(reference));
    let (status, answer) = call(router, "GET", &uri, None).await;
    let answer = assert_ok(case, status, answer);
    answer
        .get("image")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an image in {answer}"))
}

/// `CancelImageCreation` of `reference` under `token`.
async fn cancel_image_creation(
    router: &MultiServiceRouter,
    reference: &str,
    token: &str,
) -> (u16, Value) {
    let body = json!({ "imageBuildVersionArn": reference, "clientToken": token });
    call(router, "PUT", "/CancelImageCreation", Some(&body)).await
}

/// Read `reference` until it reports `status`, answering every DISTINCT status it reported up to
/// and including that one, in the order it reported them.
///
/// The condition is polled for — never waited out by a fixed sleep, and never asserted against
/// the wall clock — so what a case asserts is the status the build reached.
async fn poll_until_status(
    router: &MultiServiceRouter,
    case: &str,
    reference: &str,
    status: &str,
) -> Vec<String> {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    let mut observed: Vec<String> = Vec::new();
    loop {
        let image = read_image(router, case, reference).await;
        let reported = image_status(case, &image);
        if observed.last() != Some(&reported) {
            observed.push(reported.clone());
        }
        if reported == status {
            return observed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {status:?} before the deadline, observed {observed:?}, \
             last read {image}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the network the infrastructure configuration its pipeline's builds reference names,
/// and the test settings those builds run under.
struct Row<'row> {
    /// What this row is.
    case: &'row str,
    /// The name the row's recipe, configuration and pipeline are created under.
    name: &'row str,
    /// "The security group IDs to associate with the instance used to customize your Amazon EC2
    /// AMI", as the configuration names them — each one EC2 holds.
    security_group_ids: Vec<String>,
    /// "The subnet ID in which to place the instance used to customize your Amazon EC2 AMI",
    /// when the configuration names one — one EC2 holds.
    subnet_id: Option<String>,
    /// Whether the builds run their tests, when the pipeline says.
    tests_enabled: Option<bool>,
}

/// RULE: a build a pipeline execution queues over infrastructure that can be realised is
/// observably running — it reports a status that is not an end state and reaches the BUILDING
/// stage before it ends — and a cancellation asked for inside that window is accepted, naming
/// the build version it stopped, after which the build settles on the terminal CANCELLED status
/// and on no other.
#[tokio::test]
async fn a_build_over_a_realisable_network_is_observably_building_and_cancellable() {
    let router = emulator();
    let parent_image = held_ami_id(&router).await;
    let group = held_security_group_id(&router).await;
    let subnet = held_subnet_id(&router).await;
    let component = create_component(&router, "cancellable-build-component").await;

    let rows = vec![
        Row {
            case: "a configuration naming a security group and a subnet EC2 holds, tests \
                   switched off",
            name: "cancellable-group-and-subnet",
            security_group_ids: vec![group.clone()],
            subnet_id: Some(subnet.clone()),
            tests_enabled: Some(false),
        },
        Row {
            case: "a configuration naming only a security group EC2 holds, tests run",
            name: "cancellable-group-only",
            security_group_ids: vec![group.clone()],
            subnet_id: None,
            tests_enabled: Some(true),
        },
        Row {
            case: "a configuration naming no network at all, tests left to their default",
            name: "cancellable-default-network",
            security_group_ids: Vec::new(),
            subnet_id: None,
            tests_enabled: None,
        },
    ];

    for row in &rows {
        let case = row.case;
        let recipe = create_recipe(&router, row.name, "1.0.0", &parent_image, &component).await;
        let security_group_ids: Vec<&str> =
            row.security_group_ids.iter().map(String::as_str).collect();
        let configuration = create_configuration(
            &router,
            row.name,
            &security_group_ids,
            row.subnet_id.as_deref(),
        )
        .await;
        let pipeline = create_pipeline(
            &router,
            row.name,
            &recipe,
            &configuration,
            row.tests_enabled,
        )
        .await;

        // "The response returns as soon as Image Builder creates the new image resource and
        // queues the build": the very first read of the build version the start answered
        // reports a stage of the image creation process, not an end state.
        let build = start_pipeline(&router, &pipeline, &format!("start-{}", row.name)).await;
        let queued = read_image(&router, case, &build).await;
        let first = image_status(case, &queued);
        assert!(
            IN_FLIGHT_STATUSES.contains(&first.as_str()),
            "case {case:?}: expected the first read of {build} to report one of \
             {IN_FLIGHT_STATUSES:?}, got {first:?}"
        );

        // The build reaches the stage the image is built in, which is what a client tracking
        // build progress watches for.
        let reached = poll_until_status(&router, case, &build, BUILDING_STATUS).await;
        assert!(
            reached.contains(&BUILDING_STATUS.to_string()),
            "case {case:?}: expected {build} to report {BUILDING_STATUS:?}, observed {reached:?}"
        );
        assert!(
            !reached
                .iter()
                .any(|status| END_STATUSES.contains(&status.as_str())),
            "case {case:?}: expected {build} to reach {BUILDING_STATUS:?} before it ended, \
             observed {reached:?}"
        );

        // "Cancellation is asynchronous: the request returns immediately": the call is
        // accepted and names the build version whose creation it cancelled.
        let token = format!("cancel-{}", row.name);
        let (status, answer) = cancel_image_creation(&router, &build, &token).await;
        let answer = assert_ok(case, status, answer);
        let cancelled_arn = text(case, &answer, "imageBuildVersionArn");
        assert_eq!(
            cancelled_arn, build,
            "case {case:?}: expected the cancellation to name {build}, got {cancelled_arn:?}"
        );

        // "Then Image Builder stops the running build and moves the image to the CANCELLED
        // state": the build settles on that terminal status, and on no other — a build a
        // cancellation stopped never becomes the available image its run was heading for.
        let settled = poll_until_status(&router, case, &build, CANCELLED_STATUS).await;
        let ended: Vec<&String> = settled
            .iter()
            .filter(|status| END_STATUSES.contains(&status.as_str()))
            .collect();
        assert_eq!(
            ended,
            vec![&CANCELLED_STATUS.to_string()],
            "case {case:?}: expected {build} to end {CANCELLED_STATUS:?} and in no other \
             terminal status, observed {settled:?}"
        );

        // The settled status is what a later read reports too: nothing moves a build out of the
        // status its cancellation left it in.
        let kept = read_image(&router, case, &build).await;
        let still = image_status(case, &kept);
        assert_eq!(
            still, CANCELLED_STATUS,
            "case {case:?}: expected {build} to keep reporting {CANCELLED_STATUS:?}, got \
             {still:?}"
        );
    }
}
