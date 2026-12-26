Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 4cce2fc0a9f92f46c5a969c9c46a40ece64fed10

# CreateSafetyRule answers the store-full condition with ValidationException while the sibling creates answer ServiceQuotaExceededException

_Filed: 2026-12-18T10:42:03Z_
_Operation: CreateSafetyRule | Class: error-response_

> _Note: this issue was identified against the code base at commit `4cce2fc0a9f92f46c5a969c9c46a40ece64fed10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All four create handlers in this crate enforce the same per-kind store ceiling, but three of them answer the refusal with the service's `ServiceQuotaExceededException` (HTTP 402) while `CreateSafetyRule` answers it with `ValidationException` (HTTP 400). The divergence is not a consequence of what the model allows this operation to raise: the SAME file already demonstrates that a shape this service models but this operation's error list omits is widened in through `extra_errors`, and it states that rule explicitly for `AccessDeniedException` — "rather than letting this create answer that class differently from the rest of the surface". `ServiceQuotaExceededException` is a shape this service models (CreateCluster/CreateControlPanel/CreateRoutingControl all declare it), so a client that hits the safety-rule ceiling is told its INPUT was wrong (400) where the same client hitting any other ceiling of the same service is told it exceeded a quota (402). No comment, test or doc in the crate justifies the class for this one operation.

## Evidence

The rule the file itself states, src/ops/create_safety_rule.rs:114-126:
```
#[smithy_macros::operation_error(
    "com.amazonaws.route53recoverycontrolconfig#CreateSafetyRule",
    extra_errors = ["AccessDeniedException"]
)]
...
    // Widened in through `extra_errors`: this SERVICE models the shape, and every operation
    // of it that takes a caller-supplied resource ARN refuses one naming ANOTHER account
    // with it (`crate::state::read_resource_arn`), the two other creates that reference a
    // parent included. This operation's own error list omits it, so it is widened in here
    // rather than letting this create answer that class differently from the rest of the
    // surface.
```
The class this operation actually answers for the ceiling, src/ops/create_safety_rule.rs:352-358:
```
        // The store is bounded, so a repeated create cannot grow it without limit.
        if guard.safety_rules_full() {
            return Err(invalid(format!(
                "this account may hold at most {} safety rules",
                crate::state::MAX_SAFETY_RULES
            )));
```
where `invalid` is defined at src/ops/create_safety_rule.rs:149-151 as `CreateSafetyRuleErrorModeled::ValidationException(...)`.
The class its siblings answer for the same condition:
- src/ops/create_cluster.rs:260-271: `if guard.clusters_full() || guard.control_panels_full() { return Err(CreateClusterErrorModeled::ServiceQuotaExceededException(...` 
- src/ops/create_control_panel.rs:271-281: `if guard.control_panels_full() { return Err(CreateControlPanelErrorModeled::ServiceQuotaExceededException(...`
- src/ops/create_routing_control.rs:315-325: `if guard.routing_controls_full() { return Err(CreateRoutingControlErrorModeled::ServiceQuotaExceededException(...`
Test coverage: tests/all/safety_rules.rs and tests/all/rejection_error_classes.rs exercise CreateSafetyRule's refusals; no test pins the store-full class for safety rules.

## Steps to Reproduce

1. Create a cluster and a control panel, then create safety rules until `crate::state::MAX_SAFETY_RULES` (src/state.rs:102) rules are stored.
2. POST /safetyrule with one more valid assertion rule.
3. Observe HTTP 400 `ValidationException` with message "this account may hold at most 10000 safety rules".
4. Do the same for routing controls (fill `MAX_ROUTING_CONTROLS`) and observe HTTP 402 `ServiceQuotaExceededException` for the identical condition.
