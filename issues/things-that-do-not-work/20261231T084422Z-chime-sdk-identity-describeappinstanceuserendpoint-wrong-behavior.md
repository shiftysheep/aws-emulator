Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 0bed19ba344df1ee592eabaaada36f4bc2edebc9

# The user-ARN non-disclosure suite's census says "Every operation ADDRESSED BY an AppInstanceUserArn" but lists 6 of the 9 the model binds, leaving the absence arm unpinned for the three endpoint-id-keyed operations

_Filed: 2026-12-31T08:44:22Z_
_Operation: DescribeAppInstanceUserEndpoint | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0bed19ba344df1ee592eabaaada36f4bc2edebc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/undisclosed_user_arns.rs` is the suite that pins the crate's two-arm rule for an `AppInstanceUserArn` this service holds no live user under: the permanent `ForbiddenException` (403 `Forbidden`) for an ARN in an instance's `…/user/…` space, and the `BadRequestException` (400 `NotFound`, "AppInstanceUser <arn> does not exist") for an ARN naming no `AppInstanceUser` at all. Both of its tests iterate ONE census function, `user_addressed_operations()`, whose doc declares itself exhaustive — "Every operation ADDRESSED BY an `AppInstanceUserArn`" — and sources that claim from `smithy_query(query="digest")`.

The vector under that doc lists six operations. The digest it cites binds NINE operations with `AppInstanceUserArn` as an `@httpLabel`: the six listed, plus `DescribeAppInstanceUserEndpoint`, `UpdateAppInstanceUserEndpoint` and `DeregisterAppInstanceUserEndpoint` on `/app-instance-users/{AppInstanceUserArn}/endpoints/{EndpointId}`. The doc's own enumeration of the bindings walks the path space and stops at the `/endpoints` collection, never naming the `/endpoints/{EndpointId}` sub-resource at all.

The three omitted operations are not outside the rule: each one resolves that very ARN first through the crate's one unresolved-ARN rule and each says so in a comment that names this suite's rule verbatim ("resolved FIRST and reported absent exactly as every other user-keyed operation of this service reports it"), and `src/state/endpoint_id.rs` states the same split for them as a group.

The FORBIDDEN arm happens to be pinned for the trio by another suite (`tests/all/user_endpoint_registration.rs:1373-1430`), but the ABSENCE arm is not: that file's rows are all user-space ARNs, and it contains no `NotFound` / "does not exist" assertion anywhere (`grep -n 'NotFound|does not exist'` matches nothing in it). So `an_arn_naming_no_user_at_all_is_reported_absent_by_each_user_operation` — the test that pins the 400 `NotFound` arm "by each user operation" — never reaches three of the nine operations it claims to span, and a reader auditing "where is this rule pinned?" is told by the census doc that the list is complete.

## Evidence

The census that declares itself exhaustive, services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/undisclosed_user_arns.rs:50-61:
```
/// Every operation ADDRESSED BY an `AppInstanceUserArn`: its name, the verb it answers on, the
/// path suffix under `/app-instance-users/{AppInstanceUserArn}` and the body it requires.
///
/// Source: `smithy_query(query="digest")` — `DescribeAppInstanceUser`,
/// `UpdateAppInstanceUser` and `DeleteAppInstanceUser` are bound to
/// `/app-instance-users/{AppInstanceUserArn}`, `PutAppInstanceUserExpirationSettings` to its
/// `/expiration-settings` sub-resource, and `RegisterAppInstanceUserEndpoint` /
/// `ListAppInstanceUserEndpoints` to its `/endpoints` collection. All of them declare
/// `ForbiddenException` (403) and `BadRequestException` (400).
fn user_addressed_operations() -> Vec<(&'static str, &'static str, &'static str, Option<Value>)> {
```
The six rows it returns (same file, :60-95): `DescribeAppInstanceUser`, `UpdateAppInstanceUser`, `DeleteAppInstanceUser`, `PutAppInstanceUserExpirationSettings`, `RegisterAppInstanceUserEndpoint`, `ListAppInstanceUserEndpoints`.

The model it cites binds three more on the same `@httpLabel` — `smithy_query(query="digest")`:
```
"DescribeAppInstanceUserEndpoint": { "http": {"method": "GET", "uri": "/app-instance-users/{AppInstanceUserArn}/endpoints/{EndpointId}"} }
"UpdateAppInstanceUserEndpoint":   { "http": {"method": "PUT", "uri": "/app-instance-users/{AppInstanceUserArn}/endpoints/{EndpointId}"} }
"DeregisterAppInstanceUserEndpoint": { "http": {"method": "DELETE", "uri": "/app-instance-users/{AppInstanceUserArn}/endpoints/{EndpointId}", "code": 204} }
```
and `smithy_query(query="operation",operation="UpdateAppInstanceUserEndpoint")` shows `"AppInstanceUserArn": {"target": "ChimeArn", "httpLabel": true, "required": true, ...}`.

The omitted handlers implement exactly the rule the suite pins — src/ops/describe_app_instance_user_endpoint.rs:157-168:
```
        // An endpoint exists only under an `AppInstanceUser`, and that ARN is the
        // caller's own choice rather than anything this service minted, so it is
        // resolved FIRST and reported absent exactly as every other user-keyed
        // operation of this service reports it.
        if state.user(&input.app_instance_user_arn).is_none() {
            // Which class an ARN this service holds no resource under earns, and the `Code`
            // and sentence it carries, is the crate's ONE unresolved-ARN rule
            // ([`crate::state::unresolved_user_arn_refusal`]); all this handler adds is the
            // variant of its OWN error enum for each class.
            return Err(match crate::state::unresolved_user_arn_refusal(
```
the byte-identical comment and call in src/ops/update_app_instance_user_endpoint.rs:168-179 and src/ops/deregister_app_instance_user_endpoint.rs:175-186, and the crate's own statement that the three belong to this rule — src/state/endpoint_id.rs:29-32:
```
//! The rule covers the `EndpointId` and nothing before it: the owning `AppInstanceUserArn`
//! is the caller's own choice rather than anything this service minted, so each of the three
//! operations resolves that ARN FIRST, through the crate's unresolved-ARN rule
//! ([`super::unresolved_arn`]), and reaches this one only for a user it does hold.
```

The arm that is left unpinned for the trio: tests/all/undisclosed_user_arns.rs:394-474 (`an_arn_naming_no_user_at_all_is_reported_absent_by_each_user_operation`) loops `for (operation, method, suffix, body) in user_addressed_operations()` over rows such as `("the parent AppInstance's own ARN", instance.clone())` and `("a live AppInstanceBot's ARN", bot.clone())`, asserting `400` / `BadRequestException` / `NotFound` / `"AppInstanceUser {arn} does not exist"`. Test coverage that DOES exist for the trio, and that must not change: tests/all/user_endpoint_registration.rs:1373-1430 pins only the 403 arm (all five of its rows are `…/user/…` ARNs), and that file contains no `NotFound` or "does not exist" assertion at all; tests/all/unheld_endpoint_refusal.rs:6-15 pins only the `EndpointId` arm for a user the store DOES hold.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/undisclosed_user_arns.rs:50-95 — the doc declares the vector to be "Every operation ADDRESSED BY an `AppInstanceUserArn`", sourced from `smithy_query(query="digest")`, and the vector returns six rows
2. Run `smithy_query(query="digest")` on the model and list every operation whose URI contains `{AppInstanceUserArn}`: nine, the six above plus `DescribeAppInstanceUserEndpoint`, `UpdateAppInstanceUserEndpoint` and `DeregisterAppInstanceUserEndpoint` under `/endpoints/{EndpointId}` — a sub-resource the census doc's enumeration never mentions
3. Read src/ops/describe_app_instance_user_endpoint.rs:157-168, src/ops/update_app_instance_user_endpoint.rs:168-179 and src/ops/deregister_app_instance_user_endpoint.rs:175-186 — each resolves `AppInstanceUserArn` first through `crate::state::unresolved_user_arn_refusal`, the exact rule this suite pins, and says so in a comment naming "every other user-keyed operation of this service"
4. Read tests/all/undisclosed_user_arns.rs:449-474 — the 400 `NotFound` arm is asserted only `for (operation, method, suffix, body) in user_addressed_operations()`, so it never reaches the three endpoint-id-keyed operations
5. grep -n 'NotFound\|does not exist' tests/all/user_endpoint_registration.rs — no match, so the absence arm is pinned for those three operations nowhere in the crate
