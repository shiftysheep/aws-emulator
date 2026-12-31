// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints on this API's input members are settled BEFORE any handler of it
//! runs, and answered in this API's own wording for the member that failed.
//!
//! THE RULE UNDER TEST: **a value outside a constraint the model declares on an input member
//! is refused by the constraint walk the framework runs over the request before `handle`, so
//! no handler of this API re-checks one — and the sentence it is refused with is the one
//! Route 53 ARC's cluster API states for THAT member, carrying only the token that sentence
//! names: the fixed page-size sentence for a `MaxResults` outside its range, `Unexpected
//! state <token>` for a `RoutingControlState` outside its value set (the token exactly as the
//! request wrote it, with no member path and no value set), and `Invalid <Resource> arn` for
//! an ARN-bearing member ([`crate::malformed_arn_refusal`] is the table for those). A member
//! this API is not observed to word itself — the `NextToken` — keeps the framework's own
//! constraint report.**
//!
//! That is the one path a `MaxResults` below its `@range(min: 1)` travels — the bound
//! `ListRoutingControls` used to re-check by hand on its way to a page size — and the same
//! path a `RoutingControlState` outside its enum travels through the state updates, so the
//! rows here drive it through an operation on each side: the listing and both updates.
//!
//! The rows span what the rule generalises over: the KIND of constraint (`@range`, `@pattern`,
//! `@length`, an enum's value set), the member that carries it, the operation the member
//! belongs to, whether the value sits on the input itself or inside a batch entry (and which
//! entry), the token a refused state carries, and — because the boundary runs before the
//! handler's own lookups — a refused value sent beside a filter the registry does not hold,
//! which the handler would have answered differently.

use serde_json::{json, Value};

use super::common::{call, emulator, error_code, error_message, fleet, unknown_arn_like};

/// The HTTP status this API states a validation refusal in, and the modelled class it
/// carries.
///
/// Spelled out here independently of the emulator's own constants, so a change to those has
/// to agree with these rather than redefine them.
const REFUSAL_STATUS: u16 = 400;
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The framework's constraint report for one failing member: the clause it states, with the
/// count of violations it detected ahead of it.
///
/// Spelled out here independently of the framework's own renderer, so a change to it has to
/// agree with this sentence rather than redefine it.
fn constraint_report(value: &str, path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement clause the framework states for each constraint whose member this API
/// states no wording of — the `PageToken` shape's `@length` and `@pattern`
/// (`smithy_query(query="shape", shape="PageToken", model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`:
/// a string of `length {min: 1, max: 8096}` matching `^[\S]*$`).
const OUTSIDE_THE_TOKEN_PATTERN: &str =
    r"Member must satisfy regular expression pattern: ^[\S]*$";
const SHORTER_THAN_THE_TOKEN_LENGTH: &str =
    "Member must have length greater than or equal to 1";

/// How this API words a `MaxResults` outside the range the model declares on it
/// (`smithy_query(query="shape", shape="MaxResults", model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`:
/// an integer with `range {min: 1}`, so the admitted values are the positive integers). The
/// WHOLE sentence is fixed text, including the member named as the model spells it.
///
/// Spelled out here independently of the emulator's own builder, so a change to that builder
/// has to agree with this sentence rather than redefine it.
const BELOW_THE_PAGE_SIZE_RANGE: &str =
    "The number of objects specified for MaxResults must be a positive integer.";

/// How this API words a `RoutingControlState` outside the modelled value set
/// (`smithy_query(query="shape", shape="RoutingControlState", …)`: an enum of `On` and
/// `Off`): fixed text and the rejected token, verbatim.
fn unexpected_state(value: &str) -> String {
    format!("Unexpected state {value}")
}

/// RULE: a modelled constraint on an input member is enforced at the boundary, before any
/// handler of this API runs, and the refusal is this API's own sentence for that member —
/// whichever member, whichever operation, and whatever else about the request a handler would
/// have refused.
#[tokio::test]
async fn a_modelled_constraint_is_answered_at_the_boundary_in_this_apis_wording() {
    let router = emulator();
    let fleet = fleet(&router).await;
    let control = fleet.controls().first().cloned().expect("the fleet has controls");
    // A well-formed control panel ARN the registry holds nothing for: a filter the LISTING's
    // own handler answers `ResourceNotFoundException` for, which is what a row pairing it
    // with a refused page size shows the boundary settles first.
    let unknown_panel = unknown_arn_like(&control.panel_arn);

    // (case, operation, the request, the sentence this API answers it with)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a page size one below the modelled minimum",
            "ListRoutingControls",
            json!({ "MaxResults": 0 }),
            BELOW_THE_PAGE_SIZE_RANGE.to_string(),
        ),
        (
            "a negative page size",
            "ListRoutingControls",
            json!({ "MaxResults": -1 }),
            BELOW_THE_PAGE_SIZE_RANGE.to_string(),
        ),
        (
            "the smallest page size an integer member can carry",
            "ListRoutingControls",
            json!({ "MaxResults": i32::MIN }),
            BELOW_THE_PAGE_SIZE_RANGE.to_string(),
        ),
        (
            "a page size below the minimum beside a filter the registry does not hold",
            "ListRoutingControls",
            json!({ "MaxResults": 0, "ControlPanelArn": unknown_panel }),
            BELOW_THE_PAGE_SIZE_RANGE.to_string(),
        ),
        (
            "a page token carrying whitespace",
            "ListRoutingControls",
            json!({ "NextToken": "not a token" }),
            constraint_report("not a token", "nextToken", OUTSIDE_THE_TOKEN_PATTERN),
        ),
        (
            "an empty page token",
            "ListRoutingControls",
            json!({ "NextToken": "" }),
            constraint_report("", "nextToken", SHORTER_THAN_THE_TOKEN_LENGTH),
        ),
        (
            "a state outside the modelled value set",
            "UpdateRoutingControlState",
            json!({ "RoutingControlArn": control.arn, "RoutingControlState": "ON" }),
            unexpected_state("ON"),
        ),
        (
            "a declared value in the wrong case, the other value",
            "UpdateRoutingControlState",
            json!({ "RoutingControlArn": control.arn, "RoutingControlState": "off" }),
            unexpected_state("off"),
        ),
        (
            "a state the model declares nothing like",
            "UpdateRoutingControlState",
            json!({ "RoutingControlArn": control.arn, "RoutingControlState": "ENABLED" }),
            unexpected_state("ENABLED"),
        ),
        (
            "a state outside the modelled value set, inside a batch entry",
            "UpdateRoutingControlStates",
            json!({
                "UpdateRoutingControlStateEntries": [
                    { "RoutingControlArn": control.arn, "RoutingControlState": "ON" },
                ],
            }),
            unexpected_state("ON"),
        ),
        (
            // The sentence names no entry position, so a batch refused on its SECOND entry
            // reads exactly as one refused on its first.
            "a state outside the value set in the second entry of a batch",
            "UpdateRoutingControlStates",
            json!({
                "UpdateRoutingControlStateEntries": [
                    { "RoutingControlArn": control.arn, "RoutingControlState": "On" },
                    { "RoutingControlArn": control.arn, "RoutingControlState": "ON" },
                ],
            }),
            unexpected_state("ON"),
        ),
    ];

    for (case, operation, request, expected) in &rows {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (REFUSAL_STATUS, VALIDATION_EXCEPTION),
            "case {case:?} {operation}: expected {REFUSAL_STATUS} {VALIDATION_EXCEPTION}, got \
             {status} with {body}"
        );
        let actual = error_message(&body);
        assert_eq!(
            &actual, expected,
            "case {case:?} {operation}: expected message {expected:?}, got {actual:?}"
        );
        // The boundary's refusal is not this API's member-level shape: it names no member and
        // carries no reason, so a handler answering the same rule a second way would show up
        // here as well as in the sentence above.
        for member in ["Fields", "fields", "Reason", "reason"] {
            assert!(
                body.get(member).is_none(),
                "case {case:?} {operation}: the boundary's refusal carries no {member:?}, got \
                 {body}"
            );
        }
    }

    // The positive controls: the smallest page size the bound admits is served, and the state
    // values the model declares are served — so every row above is refused by the constraint
    // it names and not by the operation it was sent to.
    let (status, body) = call(&router, "ListRoutingControls", &json!({ "MaxResults": 1 })).await;
    let page = body
        .get("RoutingControls")
        .and_then(Value::as_array)
        .map(Vec::len);
    assert_eq!(
        (status, page),
        (200, Some(1)),
        "case \"the smallest page size the bound admits\": expected 200 with one control, got \
         {status} with {body}"
    );
    for state in ["On", "Off"] {
        let (status, body) = call(
            &router,
            "UpdateRoutingControlState",
            &json!({ "RoutingControlArn": control.arn, "RoutingControlState": state }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"the state {state:?} the model declares\": expected 200, got {status} with \
             {body}"
        );
    }
}
