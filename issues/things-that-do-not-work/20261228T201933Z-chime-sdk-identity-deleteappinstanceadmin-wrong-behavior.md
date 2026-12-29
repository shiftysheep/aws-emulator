Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 073a12ac6dd4dd142d66c4efdf58e9560f0baf0a

# The deleted-AppInstance suite's census says "every other operation keyed by an AppInstanceArn is a row" and names one exclusion, while four such operations have no row

_Filed: 2026-12-28T20:19:33Z_
_Operation: DeleteAppInstanceAdmin | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `073a12ac6dd4dd142d66c4efdf58e9560f0baf0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/token_reuse_and_deleted_refusals.rs` builds the table that pins how a request addressed to a deleted `AppInstance` (403 `Forbidden`) and to an ARN that never named anything (400 `NotFound`) is refused. The doc on `calls_addressed_to` states the table's scope as a CENSUS with exactly one documented exclusion: every operation addressed to an app instance, to one of its users or to one of its bots is a row, `DescribeAppInstanceAdmin` alone is out (with a reason that is specific to it), and "Every other operation keyed by an `AppInstanceArn` is a row, including the ones that address a SUB-RESOURCE of the instance (its administrators, its retention settings)".

The vector under that doc does not match the census. `DeleteAppInstanceAdmin` is keyed by an `AppInstanceArn` (`DELETE /app-instances/{AppInstanceArn}/admins/{AppInstanceAdminArn}`), it addresses the sub-resource the doc names explicitly ("its administrators"), it is not the one excluded operation, and it answers exactly the refusal the table pins — yet it is not a row. Its two administrator siblings `CreateAppInstanceAdmin` and `ListAppInstanceAdmins` ARE rows, so the omission is not a rule the doc states. The same census also claims the operations addressed to "one of its users", while the three endpoint-keyed operations (`DescribeAppInstanceUserEndpoint`, `UpdateAppInstanceUserEndpoint`, `DeregisterAppInstanceUserEndpoint`) — each addressed by `AppInstanceUserArn` as an `@httpLabel`, each resolving that ARN through the same crate rule — have no row either, while their two user-keyed siblings `RegisterAppInstanceUserEndpoint` and `ListAppInstanceUserEndpoints` do.

The defect is the census, not the answers: the four omitted operations do serve the right refusals and are pinned by OTHER suites (see evidence). But a reader auditing "which operations is the deleted-instance refusal pinned over?" is told by the doc attached to the table that the table is exhaustive for every `AppInstanceArn`-keyed operation bar one, and acts on a list that is missing four — so the next operation added to one of those spaces is believed covered by a table it was never added to.

## Evidence

The census, services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/token_reuse_and_deleted_refusals.rs:432-443:
```
/// Every operation of this service that is ADDRESSED to an app instance, to one of its
/// users or to one of its bots, built over the three ARNs given — each with the refusal it
/// answers an ARN of that shape which never named a resource of this service with.
///
/// `DescribeAppInstanceAdmin` is out: the grant it addresses is the resource it resolves, so
/// it answers the permanent refusal for any pair of ARNs it holds no promotion for, with no
/// unknown-ARN answer of its own to carry here.
///
/// Every other operation keyed by an `AppInstanceArn` is a row, including the ones that
/// address a SUB-RESOURCE of the instance (its administrators, its retention settings):
/// the ARN they are scoped by is the instance's, so the instance's absence is what they
/// answer about.
fn calls_addressed_to(instance: &str, user: &str, bot: &str) -> Vec<AddressedCall> {
```
The rows it returns (same file, lines 454-627), by `label`: `DescribeAppInstance`, `UpdateAppInstance`, `DeleteAppInstance`, `ListAppInstanceUsers`, `ListAppInstanceBots`, `ListAppInstanceAdmins`, `GetAppInstanceRetentionSettings`, `PutAppInstanceRetentionSettings`, `CreateAppInstanceUser`, `CreateAppInstanceBot`, `CreateAppInstanceAdmin`, `DescribeAppInstanceUser`, `UpdateAppInstanceUser`, `DeleteAppInstanceUser`, `PutAppInstanceUserExpirationSettings`, `RegisterAppInstanceUserEndpoint`, `ListAppInstanceUserEndpoints`, `DeleteAppInstanceBot`, `DescribeAppInstanceBot`, `UpdateAppInstanceBot`, `ListTagsForResource`, `TagResource`, `UntagResource` — 23 rows, with no `DeleteAppInstanceAdmin` and none of the three endpoint-keyed operations.

That `DeleteAppInstanceAdmin` is keyed by an `AppInstanceArn` and answers the very refusal the table pins — src/ops/delete_app_instance_admin.rs:208-231:
```
        let store = state.lock();
        if !store.app_instances.contains_key(&input.app_instance_arn) {
            // Which class the refusal belongs to, and the `Code` and sentence it carries,
            // is the crate's ONE unresolved-ARN rule; all this handler adds is the variant
            // of its OWN error enum for each class.
            return Err(match crate::state::unresolved_arn_refusal(
                &store,
                crate::state::AddressedResource::AppInstance,
                &input.app_instance_arn,
            ) {
```
and the model binds it on the instance's own path: `smithy_query(query="digest")` — `"DeleteAppInstanceAdmin": { ... "http": {"method": "DELETE", "uri": "/app-instances/{AppInstanceArn}/admins/{AppInstanceAdminArn}", "code": 204} }`.

That the three endpoint-keyed operations resolve the SAME ARN through the same rule — src/state/endpoint_id.rs:29-32:
```
//! The rule covers the `EndpointId` and nothing before it: the owning `AppInstanceUserArn`
//! is the caller's own choice rather than anything this service minted, so each of the three
//! operations resolves that ARN FIRST, through the crate's unresolved-ARN rule
//! ([`super::unresolved_arn`]), and reaches this one only for a user it does hold.
```
and src/ops/describe_app_instance_user_endpoint.rs:161-169 (`if state.user(&input.app_instance_user_arn).is_none() { ... unresolved_arn_refusal(&state, AddressedResource::AppInstanceUser, ...) }`).

Test coverage of the behaviour that is correct and must not change (which is why this is a census defect, not a behavioural one): `DeleteAppInstanceAdmin`'s two refusals are pinned by `every_unresolved_arn_is_refused_by_one_shared_decision` (tests/all/token_reuse_and_deleted_refusals.rs:1274-1287 row, test at :1362), and the endpoint trio's absent-user refusal by tests/all/user_endpoint_registration.rs:1347-1490.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/token_reuse_and_deleted_refusals.rs:432-443 — the doc states the table spans every operation addressed to an app instance, to one of its users or to one of its bots, with `DescribeAppInstanceAdmin` as the only exclusion, and that "Every other operation keyed by an `AppInstanceArn` is a row, including the ones that address a SUB-RESOURCE of the instance (its administrators, ...)"
2. Read lines 454-627 of the same file and list the `label` of every row: 23 rows, none of them `DeleteAppInstanceAdmin`
3. grep -n 'uri' for DeleteAppInstanceAdmin in the model (`smithy_query(query="digest")`) — `DELETE /app-instances/{AppInstanceArn}/admins/{AppInstanceAdminArn}`, i.e. keyed by an `AppInstanceArn` and addressing the instance's administrators, the sub-resource the doc names as included
4. Read src/ops/delete_app_instance_admin.rs:208-231 — the handler answers the same `unresolved_arn_refusal` the table pins, so it has an unknown-ARN answer of its own and the stated exclusion's reason does not apply to it
5. Repeat for the "one of its users" half: `DescribeAppInstanceUserEndpoint`, `UpdateAppInstanceUserEndpoint` and `DeregisterAppInstanceUserEndpoint` each take `AppInstanceUserArn` as an `@httpLabel` and resolve it through the same rule (src/state/endpoint_id.rs:29-32), and none of the three is a row
