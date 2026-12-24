// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateInferenceRouter`: the call that REPLACES the routing
//! targets of an inference router.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! * "The routing targets that you specify replace all of the router's existing routing
//!   targets" — whatever the router held before, a describe after the update reports exactly
//!   the targets the update sent, and the ARN the update answers is the router's own;
//! * the router reports `Updating` until the change has been applied, which the CLOCK owes, so
//!   a caller reading straight after the update still observes it and one that keeps looking
//!   observes `InService` again;
//! * the rules a `RoutingTargetList` has to satisfy are the SAME ones the create weighs — two
//!   routing targets of one name, one destination twice in a target, a routing preference only
//!   an asynchronous target may ask for, and a destination of the wrong inference mode — and a
//!   refused update applies nothing: the router keeps the targets it had;
//! * "If the router is being created, updated, or deleted … you get a ConflictException", and a
//!   router this account does not hold in the Region signed for is refused with the modelled
//!   `ResourceNotFound`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harnesses in
//! [`crate::inference_deployment_lifecycle`] and [`crate::inference_router_lifecycle`], so what
//! these tests exercise is what a real SDK client gets. Every wait below looks again for the
//! CONDITION under a deadline far longer than the span this state gives the transition, so the
//! suite does not depend on how fast the host runs.

use std::time::Instant;

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use crate::inference_router_lifecycle::{
    routing_target, serving_endpoint, SETTLE_DEADLINE, SETTLE_POLL,
};

/// `InferenceRouterStatus`'s members this suite reaches.
const STATUS_IN_SERVICE: &str = "InService";
/// See [`STATUS_IN_SERVICE`]: "the inference router is being updated".
const STATUS_UPDATING: &str = "Updating";

/// The member of `InferenceRouterRoutingPreference` that "is supported only for asynchronous
/// routing targets".
const INSTANCE_POOL_ORDER: &str = "InstancePoolOrder";

/// The Region every case below signs for unless it says otherwise.
const REGION: &str = "us-east-1";

/// The ARN form every inference router carries.
fn router_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:inference-router/{name}")
}

/// The routing targets a describe reported, as `(name, destination ARNs)` pairs in the order
/// the router lists them.
fn reported_targets(described: &Value) -> Vec<(String, Vec<String>)> {
    described
        .get("RoutingTargets")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("RoutingTargets must be reported in {described}"))
        .iter()
        .map(|target| {
            let destinations = target
                .get("Destinations")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("Destinations must be reported in {target}"))
                .iter()
                .map(|destination| str_field(destination, "ResourceArn"))
                .collect();
            (str_field(target, "Name"), destinations)
        })
        .collect()
}

/// Describe `name` and keep looking until it reports `InService`, which the clock owes it,
/// answering the description that reported it.
async fn poll_until_in_service(emulator: &Emulator, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .ok(
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        if str_field(&described, "Status") == STATUS_IN_SERVICE {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the router must reach {STATUS_IN_SERVICE}, last saw {described}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// Create the router `name` around `targets` and wait until the clock has made it `InService`,
/// which is the only status an update is weighed against.
async fn router_ready(emulator: &Emulator, case: &str, name: &str, targets: &[Value]) {
    emulator
        .ok(
            "CreateInferenceRouter",
            &json!({ "InferenceRouterName": name, "RoutingTargets": targets }),
        )
        .await;
    poll_until_in_service(emulator, case, name).await;
}

/// RULE: the routing targets an update specifies REPLACE all of the router's existing routing
/// targets — so a describe after the update reports exactly what the update sent, whatever the
/// router held before.
#[tokio::test]
async fn an_update_replaces_every_routing_target_the_router_held() {
    let emulator = Emulator::new();
    let first = serving_endpoint(&emulator, "replace-a", false).await;
    let second = serving_endpoint(&emulator, "replace-b", false).await;
    let asynchronous = serving_endpoint(&emulator, "replace-async", true).await;
    let unchecked = "arn:aws:sagemaker:eu-west-1:111122223333:endpoint/elsewhere".to_string();
    // Rows differ along what the rule generalises over: how many targets the router held and
    // how many the update sends, whether the target NAMES are kept or replaced, which
    // destinations each lists, and the inference mode of a target.
    let cases: Vec<(&str, Vec<Value>, Vec<Value>)> = vec![
        (
            "one target replaced by another name",
            vec![routing_target(
                "before",
                std::slice::from_ref(&first),
                false,
            )],
            vec![routing_target("after", std::slice::from_ref(&second), false)],
        ),
        (
            "one target whose destinations change under the same name",
            vec![routing_target("kept", std::slice::from_ref(&first), false)],
            vec![routing_target(
                "kept",
                &[second.clone(), unchecked.clone()],
                false,
            )],
        ),
        (
            "two targets collapsed into one",
            vec![
                routing_target("left", std::slice::from_ref(&first), false),
                routing_target("right", std::slice::from_ref(&second), false),
            ],
            vec![routing_target("only", std::slice::from_ref(&first), false)],
        ),
        (
            "one target grown into three",
            vec![routing_target("solo", std::slice::from_ref(&first), false)],
            vec![
                routing_target("one", std::slice::from_ref(&first), false),
                routing_target("two", std::slice::from_ref(&second), false),
                routing_target("three", std::slice::from_ref(&unchecked), false),
            ],
        ),
        (
            "a real-time target replaced by an asynchronous one",
            vec![routing_target(
                "sync",
                std::slice::from_ref(&first),
                false,
            )],
            vec![routing_target(
                "async",
                std::slice::from_ref(&asynchronous),
                true,
            )],
        ),
    ];

    for (index, (case, before, after)) in cases.into_iter().enumerate() {
        let name = format!("replace-{index}");
        router_ready(&emulator, case, &name, &before).await;
        let updated = emulator
            .ok(
                "UpdateInferenceRouter",
                &json!({ "InferenceRouterName": name, "RoutingTargets": after }),
            )
            .await;
        assert_eq!(
            str_field(&updated, "InferenceRouterArn"),
            router_arn(&name),
            "case {case:?}: the update must answer the router's own ARN, got {updated}"
        );
        let described = poll_until_in_service(&emulator, case, &name).await;
        let expected: Vec<(String, Vec<String>)> = after
            .iter()
            .map(|target| {
                (
                    str_field(target, "Name"),
                    target
                        .get("Destinations")
                        .and_then(Value::as_array)
                        .unwrap_or_else(|| panic!("case {case:?}: the request lists destinations"))
                        .iter()
                        .map(|destination| str_field(destination, "ResourceArn"))
                        .collect(),
                )
            })
            .collect();
        let reported = reported_targets(&described);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected exactly the targets the update sent, got {reported:?}"
        );
    }
}

/// RULE: the router reports `Updating` until the change has been applied, which the clock owes
/// it, so a caller reading straight after the update still observes `Updating` and one that
/// keeps looking observes `InService` again with the replaced targets.
#[tokio::test]
async fn an_updated_router_returns_to_in_service_once_the_clock_owes_it() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "clock-update", false).await;
    let other = serving_endpoint(&emulator, "clock-update-b", false).await;
    let name = "clock-update-router";
    router_ready(
        &emulator,
        "the clock",
        name,
        &[routing_target("before", std::slice::from_ref(&destination), false)],
    )
    .await;
    emulator
        .ok(
            "UpdateInferenceRouter",
            &json!({
                "InferenceRouterName": name,
                "RoutingTargets": [routing_target("after", std::slice::from_ref(&other), false)],
            }),
        )
        .await;
    let straight_after = emulator
        .ok(
            "DescribeInferenceRouter",
            &json!({ "InferenceRouterName": name }),
        )
        .await;
    assert_eq!(
        str_field(&straight_after, "Status"),
        STATUS_UPDATING,
        "case straight after the update: expected {STATUS_UPDATING}, got {straight_after}"
    );
    // The replacement is applied in full by the update itself; only the STATUS is owed.
    assert_eq!(
        reported_targets(&straight_after)
            .iter()
            .map(|(target, _)| target.clone())
            .collect::<Vec<String>>(),
        vec!["after".to_string()],
        "case straight after the update: the targets are replaced at once, got {straight_after}"
    );
    let settled = poll_until_in_service(&emulator, "the clock", name).await;
    assert_eq!(
        reported_targets(&settled),
        vec![("after".to_string(), vec![other.clone()])],
        "case once the clock owes it: the router keeps the targets the update sent, got {settled}"
    );
}

/// RULE: an update is held to the SAME rules on its `RoutingTargets` as a create, and a refused
/// update applies nothing — the router keeps the targets it had.
#[tokio::test]
async fn an_update_the_service_cannot_satisfy_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let real_time = serving_endpoint(&emulator, "update-refusal", false).await;
    let asynchronous = serving_endpoint(&emulator, "update-refusal-async", true).await;
    let name = "update-refused-router";
    let held = routing_target("held", std::slice::from_ref(&real_time), false);
    router_ready(
        &emulator,
        "a refused update",
        name,
        std::slice::from_ref(&held),
    )
    .await;
    // Rows differ along which rule the request breaks: the uniqueness of a target name, the
    // uniqueness of a destination within a target, the routing preference a real-time target
    // may ask for, and the inference mode a target's destinations must serve.
    let refused: Vec<(&str, Value, String)> = vec![
        (
            "two routing targets of one name",
            json!([
                routing_target("same", std::slice::from_ref(&real_time), false),
                routing_target("same", std::slice::from_ref(&real_time), false),
            ]),
            "Inference router lists the routing target same more than once. Each routing \
             target name may appear at most once within an inference router."
                .to_string(),
        ),
        (
            "one destination named twice in a target",
            json!([routing_target(
                "t1",
                &[real_time.clone(), real_time.clone()],
                false
            )]),
            format!(
                "Routing target t1 lists the destination {real_time} more than once. Each \
                 destination may appear at most once within a routing target."
            ),
        ),
        (
            "a real-time destination in an asynchronous target",
            json!([routing_target("t1", std::slice::from_ref(&real_time), true)]),
            "is not an asynchronous inference endpoint.".to_string(),
        ),
        (
            "an asynchronous destination in a real-time target",
            json!([routing_target(
                "t1",
                std::slice::from_ref(&asynchronous),
                false
            )]),
            "is an asynchronous inference endpoint.".to_string(),
        ),
        (
            "a real-time target asking for the asynchronous-only routing preference",
            json!([{
                "Name": "t1",
                "Destinations": [{ "ResourceArn": real_time.clone() }],
                "RoutingPreference": INSTANCE_POOL_ORDER,
            }]),
            "supported only for asynchronous routing targets.".to_string(),
        ),
    ];

    for (case, targets, clause) in refused {
        let (status, body) = emulator
            .call(
                "UpdateInferenceRouter",
                &json!({ "InferenceRouterName": name, "RoutingTargets": targets }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
        assert!(
            message(&body).contains(clause.as_str()),
            "case {case:?}: the refusal must state the rule, got {:?}",
            message(&body)
        );
        let described = emulator
            .ok(
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_eq!(
            reported_targets(&described),
            vec![("held".to_string(), vec![real_time.clone()])],
            "case {case:?}: a refused update must apply nothing, got {described}"
        );
        assert_eq!(
            str_field(&described, "Status"),
            STATUS_IN_SERVICE,
            "case {case:?}: a refused update must leave the status alone, got {described}"
        );
    }
}

/// RULE: a router this account does not hold in the Region signed for is refused with the
/// modelled `ResourceNotFound`, quoting the `InferenceRouterName` the request carried; and "if
/// the router is being created, updated, or deleted … you get a ConflictException".
#[tokio::test]
async fn an_update_of_a_router_that_is_absent_or_still_changing_is_refused() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "update-absent", false).await;
    let targets = json!([routing_target(
        "t1",
        std::slice::from_ref(&destination),
        false
    )]);
    // Rows differ along the name's shape and the Region signed for: a name nothing created, a
    // one-character name, and the name of a router another Region holds.
    emulator
        .ok(
            "CreateInferenceRouter",
            &json!({ "InferenceRouterName": "elsewhere-only", "RoutingTargets": targets }),
        )
        .await;
    for (region, name) in [
        (REGION, "never-created"),
        (REGION, "a"),
        ("eu-west-1", "elsewhere-only"),
    ] {
        let (status, body) = emulator
            .call_in(
                region,
                "UpdateInferenceRouter",
                &json!({ "InferenceRouterName": name, "RoutingTargets": targets }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFound"),
            "case {region} {name}: expected a 400 ResourceNotFound, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            format!("No inference router named {name} exists."),
            "case {region} {name}: the refusal must quote the name the request carried"
        );
    }

    // A router whose creation is still in flight is not changed mid-change: the span is never
    // zero, so the update that arrives straight after the create observes it.
    let changing = "still-creating";
    emulator
        .ok(
            "CreateInferenceRouter",
            &json!({ "InferenceRouterName": changing, "RoutingTargets": targets }),
        )
        .await;
    let (status, body) = emulator
        .call(
            "UpdateInferenceRouter",
            &json!({ "InferenceRouterName": changing, "RoutingTargets": targets }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ConflictException"),
        "case a router still being created: expected a 400 ConflictException, got {status} with \
         {body}"
    );
    assert!(
        message(&body).contains("while its status is Creating"),
        "case a router still being created: the refusal must name the status that stands in the \
         way, got {:?}",
        message(&body)
    );
}
