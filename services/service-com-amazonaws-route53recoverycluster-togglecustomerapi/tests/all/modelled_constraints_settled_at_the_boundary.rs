// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints on this API's input members are settled BEFORE any handler of it
//! runs, and answered in one wording.
//!
//! THE RULE UNDER TEST: **a value outside a constraint the model declares on an input member
//! is refused by the constraint walk the framework runs over the request before `handle`, so
//! no handler of this API re-checks one — and because this crate rewords only its ARN-bearing
//! members ([`crate::malformed_arn_refusal`] is the table for those), every other constrained
//! member is answered with the framework's own constraint report: the value the request sent,
//! the member path it sat at, and the requirement it failed, and nothing of this API's
//! member-level `Reason`/`Fields` shape.**
//!
//! That is the one path a `MaxResults` below its `@range(min: 1)` travels — the bound
//! `ListRoutingControls` used to re-check by hand on its way to a page size — and the same
//! path a `RoutingControlState` outside its enum travels through the state updates, so the
//! rows here drive it through an operation on each side: the listing and both updates.
//!
//! The rows span what the rule generalises over: the KIND of constraint (`@range`, `@pattern`,
//! `@length`, an enum's value set), the member that carries it, the operation the member
//! belongs to, whether the value sits on the input itself or inside a batch entry, and —
//! because the boundary runs before the handler's own lookups — a refused value sent beside a
//! filter the registry does not hold, which the handler would have answered differently.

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

/// The requirement clause each modelled constraint of this API states, one per kind the rows
/// below cover.
///
/// Sources — the shapes the refused members target
/// (`smithy_query(query="shape", shape="MaxResults,PageToken,RoutingControlState", model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`):
/// `MaxResults` is an integer with `range {min: 1}`, `PageToken` a string of
/// `length {min: 1, max: 8096}` matching `^[\S]*$`, and `RoutingControlState` an enum of
/// `On` and `Off`.
const BELOW_THE_PAGE_SIZE_RANGE: &str = "Member must have value greater than or equal to 1";
const OUTSIDE_THE_TOKEN_PATTERN: &str =
    r"Member must satisfy regular expression pattern: ^[\S]*$";
const SHORTER_THAN_THE_TOKEN_LENGTH: &str =
    "Member must have length greater than or equal to 1";
const OUTSIDE_THE_STATE_VALUE_SET: &str = "Member must satisfy enum value set: [On, Off]";

/// RULE: a modelled constraint on an input member is enforced at the boundary, before any
/// handler of this API runs, and the refusal is the framework's own constraint report —
/// whichever member, whichever operation, and whatever else about the request a handler would
/// have refused.
#[tokio::test]
async fn a_modelled_constraint_is_answered_at_the_boundary_in_the_frameworks_wording() {
    let router = emulator();
    let fleet = fleet(&router).await;
    let control = fleet.controls().first().cloned().expect("the fleet has controls");
    // A well-formed control panel ARN the registry holds nothing for: a filter the LISTING's
    // own handler answers `ResourceNotFoundException` for, which is what a row pairing it
    // with a refused page size shows the boundary settles first.
    let unknown_panel = unknown_arn_like(&control.panel_arn);

    // (case, operation, the request, the value the report echoes, the member path it
    // addresses, the requirement that value failed)
    let rows: Vec<(&str, &str, Value, String, &str, &str)> = vec![
        (
            "a page size one below the modelled minimum",
            "ListRoutingControls",
            json!({ "MaxResults": 0 }),
            "0".to_string(),
            "maxResults",
            BELOW_THE_PAGE_SIZE_RANGE,
        ),
        (
            "a negative page size",
            "ListRoutingControls",
            json!({ "MaxResults": -1 }),
            "-1".to_string(),
            "maxResults",
            BELOW_THE_PAGE_SIZE_RANGE,
        ),
        (
            "the smallest page size an integer member can carry",
            "ListRoutingControls",
            json!({ "MaxResults": i32::MIN }),
            i32::MIN.to_string(),
            "maxResults",
            BELOW_THE_PAGE_SIZE_RANGE,
        ),
        (
            "a page size below the minimum beside a filter the registry does not hold",
            "ListRoutingControls",
            json!({ "MaxResults": 0, "ControlPanelArn": unknown_panel }),
            "0".to_string(),
            "maxResults",
            BELOW_THE_PAGE_SIZE_RANGE,
        ),
        (
            "a page token carrying whitespace",
            "ListRoutingControls",
            json!({ "NextToken": "not a token" }),
            "not a token".to_string(),
            "nextToken",
            OUTSIDE_THE_TOKEN_PATTERN,
        ),
        (
            "an empty page token",
            "ListRoutingControls",
            json!({ "NextToken": "" }),
            String::new(),
            "nextToken",
            SHORTER_THAN_THE_TOKEN_LENGTH,
        ),
        (
            "a state outside the modelled value set",
            "UpdateRoutingControlState",
            json!({ "RoutingControlArn": control.arn, "RoutingControlState": "ON" }),
            "ON".to_string(),
            "routingControlState",
            OUTSIDE_THE_STATE_VALUE_SET,
        ),
        (
            "a state outside the modelled value set, inside a batch entry",
            "UpdateRoutingControlStates",
            json!({
                "UpdateRoutingControlStateEntries": [
                    { "RoutingControlArn": control.arn, "RoutingControlState": "ON" },
                ],
            }),
            "ON".to_string(),
            // The walk numbers a collection's positions from one, so the first entry of the
            // batch is `.1`.
            "updateRoutingControlStateEntries.1.member.routingControlState",
            OUTSIDE_THE_STATE_VALUE_SET,
        ),
    ];

    for (case, operation, request, value, path, requirement) in &rows {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (REFUSAL_STATUS, VALIDATION_EXCEPTION),
            "case {case:?} {operation}: expected {REFUSAL_STATUS} {VALIDATION_EXCEPTION}, got \
             {status} with {body}"
        );
        let expected = constraint_report(value, path, requirement);
        let actual = error_message(&body);
        assert_eq!(
            actual, expected,
            "case {case:?} {operation}: expected the framework's constraint report \
             {expected:?}, got {actual:?}"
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
