// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the DELETION of a SageMaker AI inference router: what
//! `DeleteInferenceRouter` takes out of the service's state, and what every later reader sees.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! * a delete really removes the router it names — the record is parked in `Deleting` while the
//!   removal the clock owes it is outstanding, and past that instant `DescribeInferenceRouter`
//!   resolves nothing and is refused with the modelled `ResourceNotFound`, naming the
//!   `InferenceRouterName` the request carried;
//! * the name a removed router held is free again, so the same name can be created afresh;
//! * a delete takes out that router and nothing else: the other routers of the account and
//!   "the endpoints and inference components that the router sends requests to aren't deleted";
//! * a router the account does not hold in the Region signed for is refused with the same
//!   modelled `ResourceNotFound` rather than reported as deleted;
//! * "If the router is being created, updated, or deleted, you get a ConflictException", of
//!   which a repeat of the delete itself is the modelled-`@idempotent` exception: it answers
//!   the same empty response and does not restart the window.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`] and the router fixtures in
//! [`crate::inference_router_lifecycle`]. Every wait below looks again for the CONDITION under
//! a deadline far longer than the span this state gives a transition, so the suite does not
//! depend on how fast the host runs.

use std::time::Instant;

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use crate::inference_router_lifecycle::{
    routing_target, serving_endpoint, SETTLE_DEADLINE, SETTLE_POLL,
};

/// `InferenceRouterStatus`'s members this suite reaches.
const STATUS_IN_SERVICE: &str = "InService";
/// See [`STATUS_IN_SERVICE`]: the status a router carries while the removal a delete started is
/// still outstanding.
const STATUS_DELETING: &str = "Deleting";
/// See [`STATUS_IN_SERVICE`]: "the router's status is Creating until it's ready to use".
const STATUS_CREATING: &str = "Creating";

/// The sentence this family refuses a router the account does not hold with.
fn not_found(name: &str) -> String {
    format!("No inference router named {name} exists.")
}

/// Describe `name` in `region` and keep looking until it reports `InService`, which the clock
/// owes it; answers the describe that saw it.
pub(crate) async fn poll_until_in_service(
    emulator: &Emulator,
    case: &str,
    region: &str,
    name: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = emulator
            .call_in(
                region,
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: the router must be describable while it is being created, got \
             {status} with {body}"
        );
        if str_field(&body, "Status") == STATUS_IN_SERVICE {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the router must reach {STATUS_IN_SERVICE}, last saw {body}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// Describe `name` in `region` and keep looking until it stops resolving, which the removal a
/// delete started owes it; answers the refusal that saw it gone.
///
/// While the removal is outstanding the router must still be describable and must report
/// `Deleting` — the status the delete parked it in — so this also pins what a caller polling
/// through the window observes.
pub(crate) async fn poll_until_gone(
    emulator: &Emulator,
    case: &str,
    region: &str,
    name: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = emulator
            .call_in(
                region,
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        if status != 200 {
            return body;
        }
        assert_eq!(
            str_field(&body, "Status"),
            STATUS_DELETING,
            "case {case}: while the removal is outstanding the router must report \
             {STATUS_DELETING}, got {body}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case}: the router must stop resolving once its removal falls due, last saw \
             {body}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// Require that `name` is refused in `region` with the modelled `ResourceNotFound` and the
/// sentence that names the requested router.
pub(crate) fn assert_not_found(case: &str, name: &str, status: u16, body: &Value) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (400, "ResourceNotFound"),
        "case {case}: expected a 400 ResourceNotFound, got {status} with {body}"
    );
    assert_eq!(
        message(body),
        not_found(name),
        "case {case}: the refusal must name the router the request asked for"
    );
}

/// RULE: a delete REMOVES the router it names — the record is held in `Deleting` only until the
/// removal the clock owes it falls due, past which the describe of that name resolves nothing
/// and is refused with the modelled `ResourceNotFound` naming the requested name, whatever the
/// name's shape, the Region signed for or the routing targets the router carried.
#[tokio::test]
async fn a_deleted_router_stops_resolving_and_is_refused_as_not_found() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "deleted-router", false).await;
    let other_destination = serving_endpoint(&emulator, "deleted-router-2", false).await;
    // Rows differ along the axes the rule generalises over: the Region signed for, the name's
    // shape (one character, digits and hyphens, and the 63-character modelled maximum
    // `InferenceRouterName` allows), and the number of routing targets and destinations the
    // router held.
    let long_name = format!("d{}", "r".repeat(62));
    let cases: Vec<(&str, &str, String)> = vec![
        ("one target in the default Region", "us-east-1", "d".to_string()),
        ("a digits-and-hyphens name", "us-east-1", "router-7-fleet".to_string()),
        ("the longest name the model allows", "us-east-1", long_name),
        ("another signed Region", "eu-west-1", "elsewhere-router".to_string()),
    ];
    for (case, region, name) in cases {
        let created = emulator
            .call_in(
                region,
                "CreateInferenceRouter",
                &json!({
                    "InferenceRouterName": name,
                    "RoutingTargets": [
                        routing_target("primary", std::slice::from_ref(&destination), false),
                        routing_target(
                            "secondary",
                            &[destination.clone(), other_destination.clone()],
                            false,
                        ),
                    ],
                }),
            )
            .await;
        assert_eq!(
            created.0, 200,
            "case {case}: the router must be created first, got {:?}",
            created.1
        );
        poll_until_in_service(&emulator, case, region, &name).await;

        let (status, body) = emulator
            .call_in(
                region,
                "DeleteInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_eq!(
            (status, body.clone()),
            (200, json!({})),
            "case {case}: the delete must be accepted with the modelled empty response, got \
             {status} with {body}"
        );

        let refusal = poll_until_gone(&emulator, case, region, &name).await;
        assert_not_found(case, &name, 400, &refusal);
        // And the removal is not a report the next reader undoes: the router stays gone.
        let (again_status, again) = emulator
            .call_in(
                region,
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_not_found(case, &name, again_status, &again);
    }
}

/// RULE: a delete takes out the router it named and nothing else — every other router of the
/// account survives it, and "the endpoints and inference components that the router sends
/// requests to aren't deleted", so the destinations it routed to are still there. The name the
/// removed router held is free again, so the same name can be created afresh.
#[tokio::test]
async fn deleting_a_router_leaves_its_destinations_and_every_other_router_in_place() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "kept", false).await;
    let endpoint_name = "kept-ep";
    for name in ["doomed", "kept-router"] {
        emulator
            .ok(
                "CreateInferenceRouter",
                &json!({
                    "InferenceRouterName": name,
                    "RoutingTargets": [
                        routing_target("primary", std::slice::from_ref(&destination), false),
                    ],
                }),
            )
            .await;
        poll_until_in_service(&emulator, name, "us-east-1", name).await;
    }

    emulator
        .ok(
            "DeleteInferenceRouter",
            &json!({ "InferenceRouterName": "doomed" }),
        )
        .await;
    poll_until_gone(&emulator, "the deleted router", "us-east-1", "doomed").await;

    let kept = emulator
        .ok(
            "DescribeInferenceRouter",
            &json!({ "InferenceRouterName": "kept-router" }),
        )
        .await;
    assert_eq!(
        str_field(&kept, "Status"),
        STATUS_IN_SERVICE,
        "case the other router: it must survive the delete untouched, got {kept}"
    );
    // The deleted router is gone from EVERY reader of this slice, not only from the describe.
    let listed = emulator.ok("ListInferenceRouters", &json!({})).await;
    let reported: Vec<String> = listed
        .get("InferenceRouters")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("InferenceRouters must be reported in {listed}"))
        .iter()
        .map(|summary| str_field(summary, "InferenceRouterName"))
        .collect();
    assert_eq!(
        reported,
        vec!["kept-router".to_string()],
        "case the listing: a removed router must be listed by nothing, got {reported:?}"
    );
    let endpoint = emulator
        .ok("DescribeEndpoint", &json!({ "EndpointName": endpoint_name }))
        .await;
    assert_eq!(
        (
            str_field(&endpoint, "EndpointArn"),
            str_field(&endpoint, "EndpointStatus")
        ),
        (destination.clone(), STATUS_IN_SERVICE.to_string()),
        "case the destination: the endpoint the router routed to must not be deleted, got \
         {endpoint}"
    );

    // The name the removed router held is free again, so the same name names a NEW router.
    let recreated = emulator
        .ok(
            "CreateInferenceRouter",
            &json!({
                "InferenceRouterName": "doomed",
                "RoutingTargets": [
                    routing_target("rebuilt", std::slice::from_ref(&destination), false),
                ],
            }),
        )
        .await;
    assert_eq!(
        str_field(&recreated, "InferenceRouterArn"),
        format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-router/doomed"),
        "case re-creating the removed name: expected the router's ARN, got {recreated}"
    );
    let described = emulator
        .ok(
            "DescribeInferenceRouter",
            &json!({ "InferenceRouterName": "doomed" }),
        )
        .await;
    assert_eq!(
        described
            .get("RoutingTargets")
            .and_then(Value::as_array)
            .and_then(|targets| targets.first())
            .map(|target| str_field(target, "Name")),
        Some("rebuilt".to_string()),
        "case re-creating the removed name: the new router must be the one described, got \
         {described}"
    );
}

/// RULE: a delete of an inference router the account does not hold in the Region signed for is
/// refused with the modelled `ResourceNotFound` naming the requested name — never reported as a
/// deletion that happened, which a caller cannot tell from one that did.
#[tokio::test]
async fn deleting_a_router_the_account_does_not_hold_is_refused_as_not_found() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "absent", false).await;
    emulator
        .ok(
            "CreateInferenceRouter",
            &json!({
                "InferenceRouterName": "held-here",
                "RoutingTargets": [
                    routing_target("primary", std::slice::from_ref(&destination), false),
                ],
            }),
        )
        .await;
    poll_until_in_service(&emulator, "the router of this Region", "us-east-1", "held-here").await;

    // Rows differ along why the account holds no such router there: never created at all, a
    // name of another Region, and the name's shape.
    for (case, region, name) in [
        ("never created", "us-east-1", "never-created"),
        ("a one-character name", "us-east-1", "n"),
        ("a name of another shape", "us-east-1", "n-7"),
        ("a router of another Region", "eu-west-1", "held-here"),
    ] {
        let (status, body) = emulator
            .call_in(
                region,
                "DeleteInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_not_found(case, name, status, &body);
    }

    // And the refused deletes removed nothing: the router the account does hold is still there.
    let described = emulator
        .ok(
            "DescribeInferenceRouter",
            &json!({ "InferenceRouterName": "held-here" }),
        )
        .await;
    assert_eq!(
        str_field(&described, "Status"),
        STATUS_IN_SERVICE,
        "case the router of this Region: a refused delete must store nothing, got {described}"
    );
}

/// RULE: "If the router is being created, updated, or deleted, you get a ConflictException" —
/// a router whose creation is still in flight is not deleted mid-change, and the refusal names
/// the status that stands in the way. A repeat of the delete ITSELF is the modelled
/// `@idempotent` exception: it answers the same empty response, does not restart the window,
/// and once the removal is over the name is refused as not found.
#[tokio::test]
async fn a_router_being_created_is_refused_and_a_repeat_delete_is_idempotent() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "in-flight", false).await;
    let name = "in-flight-router";
    emulator
        .ok(
            "CreateInferenceRouter",
            &json!({
                "InferenceRouterName": name,
                "RoutingTargets": [
                    routing_target("primary", std::slice::from_ref(&destination), false),
                ],
            }),
        )
        .await;

    // Straight after the create the router is still being created, which is one of the states
    // the delete reports a conflict for.
    let (status, body) = emulator
        .call(
            "DeleteInferenceRouter",
            &json!({ "InferenceRouterName": name }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ConflictException"),
        "case a router still being created: expected a 400 ConflictException, got {status} with \
         {body}"
    );
    assert_eq!(
        message(&body),
        format!(
            "Cannot delete inference router {name} while its status is {STATUS_CREATING}. Wait \
             until its latest change has been applied and retry."
        ),
        "case a router still being created: the refusal must name the router and the status \
         that stands in the way"
    );

    poll_until_in_service(&emulator, "waiting out the create", "us-east-1", name).await;
    for attempt in ["the first delete", "a repeat of the delete"] {
        let (status, body) = emulator
            .call(
                "DeleteInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_eq!(
            (status, body.clone()),
            (200, json!({})),
            "case {attempt}: an in-flight deletion must answer the same empty response, got \
             {status} with {body}"
        );
    }

    poll_until_gone(&emulator, "waiting out the removal", "us-east-1", name).await;
    // Past the removal there is nothing left to delete, so the delete is refused like any
    // other name the account does not hold.
    let (status, body) = emulator
        .call(
            "DeleteInferenceRouter",
            &json!({ "InferenceRouterName": name }),
        )
        .await;
    assert_not_found("a delete past the removal", name, status, &body);
}
