Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 4cce2fc0a9f92f46c5a969c9c46a40ece64fed10

# DescribeSafetyRule reports an unavailable store as ValidationException (400) on the strength of a reason its own file disproves

_Filed: 2026-12-18T10:42:03Z_
_Operation: DescribeSafetyRule | Class: error-response_

> _Note: this issue was identified against the code base at commit `4cce2fc0a9f92f46c5a969c9c46a40ece64fed10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other handler of this crate reports "the store is unavailable on this engine" as `InternalServerException` (HTTP 500). `DescribeSafetyRule` reports the same server-side condition as `ValidationException` (HTTP 400) — a client error — and justifies it with "This operation models no server error, so the only way it can report an engine that carries no store for this service ... is as a refusal". That stated reason is contradicted by the same file ten lines earlier: `AccessDeniedException` is not in this operation's modelled error list either, and it is widened in through `extra_errors` precisely so this read does not "answer that class differently from the rest of the surface". So widening is demonstrably available here, and `InternalServerException` is a shape this service models (23 of the 25 operations declare it); the 400 is therefore not forced by the model, it is this one handler answering a server condition in the client-error class.

## Evidence

The widening the same file performs for another undeclared shape, src/ops/describe_safety_rule.rs:86-97:
```
#[smithy_macros::operation_error(
    "com.amazonaws.route53recoverycontrolconfig#DescribeSafetyRule",
    extra_errors = ["AccessDeniedException"]
)]
...
    // Widened in through `extra_errors`: this SERVICE models the shape, and every operation
    // of it that takes a caller-supplied resource ARN refuses one naming ANOTHER account
    // with it (`crate::state::read_resource_arn_naming`). This operation's own error list
    // omits it, so it is widened in here rather than letting this ARN-addressed read answer
    // that class differently from the rest of the surface.
```
The branch that contradicts it, src/ops/describe_safety_rule.rs:170-182:
```
        // This operation models no server error, so the only way it can report an engine
        // that carries no store for this service — unreachable through the router, which
        // mounts the service on the shared in-memory engine — is as a refusal.
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(DescribeSafetyRuleErrorModeled::ValidationException(
                ValidationException {
                    message: "the route53-recovery-control-config store is unavailable on this \
                              engine"
```
The class every sibling read answers, e.g. src/ops/describe_routing_control.rs:172-181:
```
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(DescribeRoutingControlErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the route53-recovery-control-config store is unavailable on this \
                              engine"
```
(the same shape is used in src/ops/get_resource_policy.rs:172-181, which also widens two shapes its model omits — its enum at src/ops/get_resource_policy.rs:100-105 carries `AccessDeniedException` and `ValidationException`, neither of which the model declares for GetResourcePolicy.)
Test coverage: tests/all/safety_rules.rs covers DescribeSafetyRule's 404/400 paths; no test exercises the store-unavailable branch.

## Steps to Reproduce

1. Read src/ops/describe_safety_rule.rs:86-97 — `extra_errors = ["AccessDeniedException"]` widens a shape the operation's modelled error list omits.
2. Read src/ops/describe_safety_rule.rs:170-182 — the store-unavailable branch claims "the only way it can report" the condition is a refusal, and answers `ValidationException` (400).
3. Compare with src/ops/describe_routing_control.rs:172-181 and src/ops/get_resource_policy.rs:172-181, which answer the identical condition with `InternalServerException` (500).
4. Mount the service on an engine that vends no store for it (e.g. call the handler directly with a non-`InMemoryEngine`): DescribeSafetyRule answers 400, every sibling answers 500.
