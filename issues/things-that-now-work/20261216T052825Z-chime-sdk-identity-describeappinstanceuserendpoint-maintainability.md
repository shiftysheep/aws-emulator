Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 39abbcd1be6cd93157b8bb0e4b4a85f765819659

# State the "EndpointId a live user does not hold" refusal once, as the crate states its other cross-handler refusal rules

_Filed: 2026-12-16T05:28:25Z_
_Operation: DescribeAppInstanceUserEndpoint | Class: maintainability_

> _Note: this issue was identified against the code base at commit `39abbcd1be6cd93157b8bb0e4b4a85f765819659`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states every cross-handler refusal rule ONCE, in a `state/` sub-module that answers a class the handler then wraps in the variant of its own generated error enum — the unresolved-ARN rule (`state/unresolved_arn.rs`), the tagging-ARN rule (`state/tagging_arn.rs`) and the unissued-page-token rule (`state/page_token.rs`) all say so in their headers, each giving the same justification ("What those handlers cannot share is the error ENUM … so the decision is stated here once and each handler only wraps it in the variant of its own enum. A change to the rule is then made in one place and the answers … cannot drift apart").

One refusal rule of this crate is NOT stated that way: "an `EndpointId` a LIVE `AppInstanceUser` does not hold is refused with the modelled permanent `ForbiddenException`". It is written out three times — in `describe_app_instance_user_endpoint.rs`, `update_app_instance_user_endpoint.rs` and `deregister_app_instance_user_endpoint.rs` — each copy re-stating the class, the `Code` and the `Message`, and each carrying its own near-identical justifying comment.

The three copies have ALREADY drifted in exactly the way the one-statement convention exists to prevent: all three spell the `Code` as the string literal `"Forbidden"`, while the two other handlers that serve this same permanent refusal (`describe_app_instance_bot.rs`, `describe_app_instance_admin.rs`) read the crate's own `crate::state::FORBIDDEN_CODE` constant for it — the constant whose doc names it as "The `Code` of the modelled permanent refusal (`ForbiddenException`)" and which `state.rs:164` calls the member "a client branches on".

The fix is a statement of the rule beside the crate's other three (a function answering the class/code/message, each handler wrapping it in its own enum variant). Every response stays byte-for-byte identical — same 403, same `Code` `Forbidden`, same `FORBIDDEN_REQUEST_MESSAGE` — so no existing test changes.

## Evidence

The convention this crate states for exactly this situation — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:6-13:
```
//! Every resource of this service hangs off exactly one `AppInstance`, so the question a
//! handler has to answer before it can serve a call addressed by an ARN is always the same
//! one: … What those handlers cannot share is the error ENUM —
//! each operation's generated enum is its own type — so the decision is stated here once and
//! each handler only wraps it in the variant of its own enum. A change to the rule is then
//! made in one place and the answers of the many operations that make this distinction
//! cannot drift apart.
```
and the same words for the tagging routes — src/state/tagging_arn.rs:5-11 ("the question they each have to answer first is the same one … so the decision is stated here once and each handler only wraps it in the variant of its own enum … and the three answers cannot drift apart") and for the listings — src/state/page_token.rs:7-12.

COPY 1 — src/ops/describe_app_instance_user_endpoint.rs:192-207:
```
        let Some(record) = state.endpoint(&input.app_instance_user_arn, &input.endpoint_id) else {
            // An `EndpointId` is minted by the service and opaque to the caller, so an
            // endpoint this live user does not hold — deregistered, or never
            // registered — is nothing this caller may read, and the refusal is the
            // modelled permanent one rather than a report on whether that endpoint ever
            // existed.
            return Err(
                DescribeAppInstanceUserEndpointErrorModeled::ForbiddenException(
                    ForbiddenException {
                        code: Some("Forbidden".to_string()),
                        message: Some(crate::state::FORBIDDEN_REQUEST_MESSAGE.to_string()),
                    },
                )
                .into(),
            );
        };
```
COPY 2 — src/ops/update_app_instance_user_endpoint.rs:202-218:
```
        let Some(endpoint) =
            state.endpoint_mut(&input.app_instance_user_arn, &input.endpoint_id)
        else {
            // An `EndpointId` is minted by the service and opaque to the caller, so an
            // endpoint this live user does not hold — deregistered, or never
            // registered — is nothing this caller may write to, and the refusal is the
            // modelled permanent one rather than a report on whether it ever existed.
            return Err(
                UpdateAppInstanceUserEndpointErrorModeled::ForbiddenException(
                    ForbiddenException {
                        code: Some("Forbidden".to_string()),
                        message: Some(crate::state::FORBIDDEN_REQUEST_MESSAGE.to_string()),
                    },
                )
                .into(),
            );
        };
```
COPY 3 — src/ops/deregister_app_instance_user_endpoint.rs:212-229:
```
        if state
            .remove_endpoint(&input.app_instance_user_arn, &input.endpoint_id)
            .is_none()
        {
            // An `EndpointId` is minted by the service and opaque to the caller, so an
            // endpoint this live user does not hold — already deregistered, or never
            // registered — is nothing this caller may act on, and the refusal is the
            // modelled permanent one rather than a report on whether it ever existed.
            return Err(
                DeregisterAppInstanceUserEndpointErrorModeled::ForbiddenException(
                    ForbiddenException {
                        code: Some("Forbidden".to_string()),
                        message: Some(crate::state::FORBIDDEN_REQUEST_MESSAGE.to_string()),
                    },
                )
                .into(),
            );
        }
```
The drift already present — the crate's own constant for that `Code`, src/state/unresolved_arn.rs:65-66:
```
/// The `Code` of the modelled permanent refusal (`ForbiddenException`).
pub const FORBIDDEN_CODE: &str = "Forbidden";
```
read by the two handlers that serve the same permanent refusal — src/ops/describe_app_instance_bot.rs:139-143:
```
fn unresolved_bot_refusal() -> DescribeAppInstanceBotErrorModeled {
    DescribeAppInstanceBotErrorModeled::ForbiddenException(ForbiddenException {
        code: Some(crate::state::FORBIDDEN_CODE.to_string()),
        message: Some(crate::state::FORBIDDEN_REQUEST_MESSAGE.to_string()),
    })
}
```
and src/ops/describe_app_instance_admin.rs:186-187 and :209-210 (`code: Some(crate::state::FORBIDDEN_CODE.to_string())`), against the three copies above, which hardcode the literal instead.

Test coverage that pins the behaviour the refactor must not change — tests/all/user_endpoint_registration.rs:921-923:
```
/// RULE: a deregister removes the endpoint, and every endpoint-keyed call addressed to
/// an endpoint a LIVE user does not hold — deregistered, never registered, or registered
/// under another user — is refused with the modelled `ForbiddenException`.
```
with the table at tests/all/user_endpoint_registration.rs:958-979, whose own comment states the rule the source states three times:
```
    for (label, user_arn, endpoint) in rows {
        // Every endpoint-keyed operation refuses the same way.
        let (status, answer) = describe_endpoint(&emulator, user_arn, &endpoint).await;
        assert_eq!(
            (status, answer["Code"].as_str(), answer["Message"].as_str()),
            (403, Some("Forbidden"), Some(FORBIDDEN_MESSAGE)),
```
(and the identical assertions for Update at :969-974 and Deregister at :976-979), plus tests/all/user_endpoint_registration.rs:1345-1352 (`an_endpoint_keyed_call_resolves_its_user_before_the_endpoint_id`, asserting the same triple for all three operations at :1498, :1531, :1539, :1546).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:6-13`, `src/state/tagging_arn.rs:5-11` and `src/state/page_token.rs:7-12` and read the crate's stated convention: a refusal rule several handlers share is stated ONCE in `state/`, with each handler only wrapping the class in the variant of its own generated error enum.
2. Grep the crate for the endpoint refusal: `rg -n 'FORBIDDEN_REQUEST_MESSAGE|\"Forbidden\"' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src`.
3. Observe three copies of the same rule — describe_app_instance_user_endpoint.rs:201-202, update_app_instance_user_endpoint.rs:212-213, deregister_app_instance_user_endpoint.rs:223-224 — each stating the class, the `Code` and the `Message`, and no `state/` module stating it.
4. Observe that all three spell the `Code` as the literal `"Forbidden"`, while describe_app_instance_bot.rs:141 and describe_app_instance_admin.rs:186,209 read `crate::state::FORBIDDEN_CODE` for the same `Code` — the drift the one-statement convention exists to prevent.
5. Run `cargo test -p service-com-amazonaws-chimesdkidentity-chimeidentityservice` and note that `a_deregister_removes_the_endpoint...` and `an_endpoint_keyed_call_resolves_its_user_before_the_endpoint_id` pin 403 / `Forbidden` / the fixed forbidden sentence for all three operations, so folding the three copies into one statement must leave every response and both tests unchanged.
