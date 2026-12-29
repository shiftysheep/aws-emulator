Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Commit: 77963a982db5658190dae7f6a2cb4779b86b38db

# Deduplicate the write-path refusal-to-error-class mapping the two update handlers each re-implement

_Filed: 2026-12-29T01:21:39Z_
_Operation: UpdateRoutingControlState | Class: maintainability_

> _Note: this issue was identified against the code base at commit `77963a982db5658190dae7f6a2cb4779b86b38db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::service::handler_refusal` is this crate's stated single place for deciding the MODELLED CLASS of any refusal more than one handler answers, with the per-operation handler meant to do nothing but lift the already-shaped refusal into its own generated error enum. The mapping from `crate::state::RoutingControlUpdateRefusal` (the write path's two refusals) to a modelled class is nevertheless written out twice — once in `src/ops/update_routing_control_state.rs` and once, byte-for-byte identically apart from the enum type name, in `src/ops/update_routing_control_states.rs`. Both copies encode the same two-arm rule: `RoutingControlNotFound` -> `ResourceNotFoundException(handler_refusal::routing_control_not_found(..))`, `SafetyRule` -> `ValidationException(handler_refusal::safety_rule_violation(..))`. Each copy's own doc comment even asserts that "only the wrap into this operation's error enum is local", which is not true of the code under it: the CLASS choice is local too, in both files, so the two copies can drift and the single update and the batch can come to answer one write-path refusal with two different modelled classes — the exact thing `handler_refusal`'s module doc says is decided "here and nowhere else". The class decision belongs beside the other shared refusal constructors (e.g. a `handler_refusal` function answering the shared `crate::ops::types` structure per `RoutingControlUpdateRefusal` variant), leaving each handler with only the lift into its own enum. No response and no existing test changes.

## Evidence

The stated rule — `src/service/handler_refusal.rs:5-12`:
```
//! A refusal that more than one handler answers is one refusal of this API, so its modelled
//! class, its `Reason`, which members it reports in `Fields` and the words it carries are
//! decided here and nowhere else — the same way the invalid-ARN refusal is decided in
//! [`super::resource_arn::invalid_resource_arn`] and the sentences themselves in
//! [`crate::state`]. Each constructor answers the SHARED `crate::ops::types` structure, and
//! a handler only lifts it into its own generated error enum
//! (`…ErrorModeled::ValidationException`, `…ErrorModeled::ResourceNotFoundException`), which
//! is the one part of the answer that is per operation.
```

Copy 1 — `src/ops/update_routing_control_state.rs:281-301`:
```
/// This operation's channel for the refusals this API's write path answers
/// ([`crate::state::RoutingControlUpdateRefusal`]): the refusals themselves are the ones
/// [`crate::service::handler_refusal`] states for every handler, and only the wrap into
/// this operation's error enum is local.
fn update_refused(
    refusal: crate::state::RoutingControlUpdateRefusal,
) -> UpdateRoutingControlStateError {
    match refusal {
        crate::state::RoutingControlUpdateRefusal::RoutingControlNotFound(
            routing_control_arn,
        ) => UpdateRoutingControlStateErrorModeled::ResourceNotFoundException(
            crate::service::handler_refusal::routing_control_not_found(&routing_control_arn),
        ),
        crate::state::RoutingControlUpdateRefusal::SafetyRule(violation) => {
            UpdateRoutingControlStateErrorModeled::ValidationException(
                crate::service::handler_refusal::safety_rule_violation(violation),
            )
        }
    }
    .into()
}
```

Copy 2 — `src/ops/update_routing_control_states.rs:366-386`, the same doc comment and the same two arms with `UpdateRoutingControlStatesErrorModeled` substituted:
```
/// This operation's channel for the refusals this API's write path answers
/// ([`crate::state::RoutingControlUpdateRefusal`]): the refusals themselves are the ones
/// [`crate::service::handler_refusal`] states for every handler, and only the wrap into
/// this operation's error enum is local.
fn update_refused(
    refusal: crate::state::RoutingControlUpdateRefusal,
) -> UpdateRoutingControlStatesError {
    match refusal {
        crate::state::RoutingControlUpdateRefusal::RoutingControlNotFound(
            routing_control_arn,
        ) => UpdateRoutingControlStatesErrorModeled::ResourceNotFoundException(
            crate::service::handler_refusal::routing_control_not_found(&routing_control_arn),
        ),
        crate::state::RoutingControlUpdateRefusal::SafetyRule(violation) => {
            UpdateRoutingControlStatesErrorModeled::ValidationException(
                crate::service::handler_refusal::safety_rule_violation(violation),
            )
        }
    }
    .into()
}
```

`src/state.rs:34-37` names the same expectation from the write path's side: "Both update operations drive that one sequence and differ only in how they resolve their input and which generated error enum they lift its refusal into ([`RoutingControlUpdateRefusal`])."

Test coverage that must stay green and unchanged: `tests/all/one_refusal_per_class.rs` (module doc: "a refusal more than one operation of this API can answer is ONE refusal — same modelled class, same status, same named members and the same words"; the two RULE tests at lines 115 and 238 cover the safety-rule refusal across both updates and the routing-control not-found refusal across the read and both updates), `tests/all/safety_rule_enforcement.rs`, `tests/all/safety_rule_refusal_message.rs`, `tests/all/cluster_scoped_state_updates.rs`, and the unit tests in `src/service/handler_refusal.rs:210-489`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/service/handler_refusal.rs` and read lines 3-12: the modelled class of a refusal more than one handler answers is "decided here and nowhere else", and the handler is to do only the lift into its own generated enum.
2. Open `src/ops/update_routing_control_state.rs:281-301` and note the local `update_refused`, which makes the class decision (`ResourceNotFoundException` vs `ValidationException`) for the two `RoutingControlUpdateRefusal` variants.
3. Open `src/ops/update_routing_control_states.rs:366-386` and compare: the same doc comment and the same two-arm class decision, differing only in the generated enum's name.
4. Change one arm in only one of the two copies (e.g. answer `SafetyRule` differently in the single update): the crate still compiles, and the two sibling updates now answer one write-path refusal with two modelled classes — the drift `handler_refusal`'s module doc exists to prevent.
5. Fix: hoist the variant-to-modelled-class decision into `handler_refusal` (answering the shared `crate::ops::types` structures, as its other constructors do) and leave each handler with only the lift into its own enum; `cargo test -p service-com-amazonaws-route53recoverycluster-togglecustomerapi` must pass unchanged.
