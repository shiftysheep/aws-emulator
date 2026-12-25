// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests pinning that `DeleteInferenceRouter` is SERVED from this service's
//! stored record, for every status a change still in flight leaves the router in.
//!
//! The rule under test, asserted over a TABLE of the in-flight changes rather than one recorded
//! call: a delete is answered from the router the store holds — it is refused with the modelled
//! `ConflictException` naming the router and the status that stands in the way while that
//! router's latest change is still in flight ("If the router is being created, updated, or
//! deleted, you get a ConflictException"), and once no change is in flight it parks the record
//! in `Deleting`, so the removal the clock then owes really takes the record out of the store
//! and every later reader is refused with the modelled `ResourceNotFound`. No answer of this
//! family comes from the unimplemented channel: none is an HTTP 501 `NotImplemented`.
//!
//! The sibling suite [`crate::inference_router_deletion`] covers the delete over the shapes of
//! the request (the name, the Region, the targets); this one covers the STATE the delete is
//! weighed against, including the `Updating` one an update in flight leaves behind, and reuses
//! that suite's polls so the two cannot drift apart.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`] and the router fixtures in
//! [`crate::inference_router_lifecycle`]. Every wait below looks again for the CONDITION under
//! a deadline far longer than the span this state gives a transition, so the suite does not
//! depend on how fast the host runs.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};
use crate::inference_router_deletion::{assert_not_found, poll_until_gone, poll_until_in_service};
use crate::inference_router_lifecycle::{routing_target, serving_endpoint};

/// The Region every case below signs for.
const REGION: &str = "us-east-1";

/// `InferenceRouterStatus`'s members this suite reaches: "The inference router is being
/// created", "the inference router is being updated" and the one a router carries while the
/// removal a delete started is outstanding.
const STATUS_CREATING: &str = "Creating";
/// See [`STATUS_CREATING`].
const STATUS_UPDATING: &str = "Updating";
/// See [`STATUS_CREATING`].
const STATUS_DELETING: &str = "Deleting";

/// The sentence this family refuses a delete of a router whose latest change is still in flight
/// with: the router the request addressed and the status that stands in the way.
fn not_deletable(name: &str, status: &str) -> String {
    format!(
        "Cannot delete inference router {name} while its status is {status}. Wait until its \
         latest change has been applied and retry."
    )
}

/// Require that an answer to this operation came from a handler at all, rather than from the
/// channel an unimplemented operation answers on (HTTP 501 `NotImplemented`).
fn assert_served(case: &str, status: u16, body: &Value) {
    assert!(
        status != 501 && error_code(body) != "NotImplemented",
        "case {case}: the operation must be served from the store, got {status} with {body}"
    );
}

/// Which change the case leaves in flight before the delete is attempted.
#[derive(Debug, Clone, Copy)]
enum InFlight {
    /// The create itself: "the router's status is Creating until it's ready to use".
    Create,
    /// An update applied to a router that had already reached `InService`.
    Update,
}

/// RULE: a delete is answered from the stored router — refused with the modelled
/// `ConflictException` naming the router and the status that stands in the way while its latest
/// change is in flight, and once nothing is in flight it parks the record in `Deleting` so the
/// removal the clock owes it really takes the router out of the store.
#[tokio::test]
async fn a_delete_is_weighed_against_the_stored_status_and_then_removes_the_router() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "in-flight-delete", false).await;
    let other = serving_endpoint(&emulator, "in-flight-delete-b", false).await;
    // Rows differ along the change that is in flight when the delete arrives, which is what the
    // rule generalises over: the create of the router and an update of one already in service.
    let cases = [
        ("a create in flight", InFlight::Create, STATUS_CREATING),
        ("an update in flight", InFlight::Update, STATUS_UPDATING),
    ];
    for (index, (case, in_flight, blocking_status)) in cases.into_iter().enumerate() {
        let name = format!("in-flight-{index}");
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
        if matches!(in_flight, InFlight::Update) {
            poll_until_in_service(&emulator, case, REGION, &name).await;
            emulator
                .ok(
                    "UpdateInferenceRouter",
                    &json!({
                        "InferenceRouterName": name,
                        "RoutingTargets": [
                            routing_target("replaced", std::slice::from_ref(&other), false),
                        ],
                    }),
                )
                .await;
        }

        let (status, body) = emulator
            .call_in(
                REGION,
                "DeleteInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_served(case, status, &body);
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ConflictException"),
            "case {case}: expected a 400 ConflictException, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            not_deletable(&name, blocking_status),
            "case {case}: the refusal must name the router and the status that stands in the way"
        );

        // The refused delete stored nothing: once the change the clock owed has been applied the
        // router is still there, in service, and now deletable.
        poll_until_in_service(&emulator, case, REGION, &name).await;
        let (status, body) = emulator
            .call_in(
                REGION,
                "DeleteInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_served(case, status, &body);
        assert_eq!(
            (status, body.clone()),
            (200, json!({})),
            "case {case}: the delete must be accepted with the modelled empty response, got \
             {status} with {body}"
        );

        // The delete WROTE to the store: the router it named is parked in `Deleting` while the
        // removal is outstanding, and is gone from every reader once that removal falls due.
        let parked = emulator
            .ok(
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_eq!(
            str_field(&parked, "Status"),
            STATUS_DELETING,
            "case {case}: the delete must park the router in {STATUS_DELETING}, got {parked}"
        );
        let refusal = poll_until_gone(&emulator, case, REGION, &name).await;
        assert_not_found(case, &name, 400, &refusal);
    }
}
