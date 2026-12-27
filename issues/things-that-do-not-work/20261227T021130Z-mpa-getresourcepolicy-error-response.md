Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 244caeca3c3b1c9ba41ea427ac540aa685d22295

# GetResourcePolicy decides the request-only PolicyType refusal AFTER the store-state 404, and its header's refusal census omits that refusal (the one error only this operation declares) entirely

_Filed: 2026-12-27T02:11:30Z_
_Operation: GetResourcePolicy | Class: error-response_

> _Note: this issue was identified against the code base at commit `244caeca3c3b1c9ba41ea427ac540aa685d22295`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`get_resource_policy.rs`'s header opens a list with "The order of the refusals is the order the request is decided in:" and then enumerates four: the malformed `ResourceArn` (400), the account boundary (403), a `ResourceArn` no resource is recorded under (404), and a recorded resource carrying no policy of that name and type (404).

The handler decides a FIFTH refusal the census never mentions — `InvalidParameterException` (400) for a `PolicyType` this service cannot read as a policy type — and decides it BETWEEN the third and the fourth bullet, i.e. AFTER the store-state 404. `InvalidParameterException` is the one modelled error this operation declares that no other operation of the service does (`OPERATIONS.md:39`), so the census omits the refusal class that is most particular to this handler, and no suite in the crate exercises it (grepping `tests/` for `InvalidParameter` finds nothing).

The position is also the reverse of the ordering rule this crate states for itself. `create_approval_team.rs` writes it out as a rule of the SERVICE — every refusal settled by the request's own content is decided before the ones that depend on what the store holds, "so a request that breaks a request-only rule earns the same status, code and sentence whatever the store holds" — and two more handlers restate it for their own families. A `PolicyType` this service cannot read is settled by the request's own content and takes nothing from the store, yet the same bad value is answered 404 `ResourceNotFoundException` when the `ResourceArn` names no recorded resource and 400 `InvalidParameterException` when it names one: the exact classification-by-store-state the crate's rule forbids.

## Evidence

The census, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/get_resource_policy.rs:13-32`:
```
//! The order of the refusals is the order the request is decided in:
//!
//! * a `ResourceArn` that is not a well-formed ARN ... `ValidationException` (400);
//! * an ARN outside the caller's own account is denied BEFORE the resource is resolved
//!   ([`crate::state::authorize_resource_arn`]): `AccessDeniedException` (403);
//! * a `ResourceArn` this store records no resource under ... `ResourceNotFoundException` (404)
//! * a recorded resource carrying no policy of that name and type ... is the same 404 with
//!   the same message.
```
The fifth refusal the census omits, and its position — `src/ops/get_resource_policy.rs:230` (the store-state 404) followed by `:237-247` (the request-only 400):
```
230:        if !state.records_resource(&input.resource_arn) {
231:            return Err(not_found().into());
232:        }
...
237:        let Some(policy_type) = crate::state::PolicyType::from_wire(&input.policy_type) else {
238:            return Err(GetResourcePolicyErrorModeled::InvalidParameterException(
239:                InvalidParameterException {
240:                    message: crate::state::bounded_message(format!(
241:                        "PolicyType '{}' is not a policy type this service supports.",
242:                        input.policy_type
```
The other side — the ordering rule this crate states for itself, `src/ops/create_approval_team.rs:69-77`:
```
//! The ORDER those refusals are decided in is itself a rule of this service: every one of
//! them that is settled by the request's own content ... is decided BEFORE the ones that
//! depend on what the store holds (a replayed `ClientToken`, a `Name` a live team already
//! holds, the store's team ceiling, an attachment the catalog cannot resolve), as
//! `ListSessions`, `StartActiveApprovalTeamDeletion` and `CreateIdentitySource` decide
//! theirs. So a request that breaks a request-only rule earns the same status, code and
//! sentence whatever the store holds, and one and the same doubly-bad request is never
//! classified by WHICH of its members carries the fault.
```
restated for the resource-scoped family in `src/ops/list_policy_versions.rs:29-32`:
```
//! ([`crate::state::page_after_key`]). The order matches this crate's two other
//! listings of ONE named resource's records: the request's own shape (its token)
//! first, then whether the resource exists — so one and the same doubly-bad
//! request is classified the same way across the family.
```
and in `src/ops/list_sessions.rs:255-260`:
```
        // The order of the three refusals is deliberate: the ACCOUNT
        // boundary above answers first, so a caller outside the account learns nothing
        // about this request's shape; then the request's own shape (its filters and its
        // token); then, below, whether the team exists.
```
`OPERATIONS.md:39` shows `InvalidParameterException (HTTP 400)` is declared for `GetResourcePolicy` and for no other operation of this service. Test coverage: `tests/all/resource_policies.rs` and `tests/all/resource_scoped_listing_refusal_order.rs` pin this read's answers and the family's refusal order; a grep of `tests/` for `InvalidParameter` returns no matches, so nothing pins the omitted refusal.

## Steps to Reproduce

1. Read `src/ops/get_resource_policy.rs:13-32`: the header says "The order of the refusals is the order the request is decided in:" and lists four refusals.
2. Read the handler body, `src/ops/get_resource_policy.rs:226-253`: `records_resource` answers the store-state 404 at line 230, and only then (line 237) is the request-only `PolicyType` refusal — `InvalidParameterException` (400) — decided. That fifth refusal appears nowhere in the census above it.
3. Read `src/ops/create_approval_team.rs:69-77`, `src/ops/list_policy_versions.rs:29-32` and `src/ops/list_sessions.rs:255-260`: all three state that a refusal settled by the request's own content is decided BEFORE the ones that depend on what the store holds, so a doubly-bad request is never classified by which member carries the fault.
4. Send GetResourcePolicy with a `PolicyType` this service cannot read and a `ResourceArn` naming no recorded resource: the answer is 404 `ResourceNotFoundException`. Send the same `PolicyType` with a `ResourceArn` naming a stored team: the answer is 400 `InvalidParameterException`.
5. Grep `tests/` for `InvalidParameter`: no suite covers the omitted refusal.
