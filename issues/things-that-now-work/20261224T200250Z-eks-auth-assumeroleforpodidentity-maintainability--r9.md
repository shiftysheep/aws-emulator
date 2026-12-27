Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# Read the role ARN's `role/<path><name>` resource through the crate's one reading on the session-vending path too

_Filed: 2026-12-24T20:02:50Z_
_Operation: AssumeRoleForPodIdentity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states twice, in two places, the rule "an IAM role ARN's resource field names the `role` type followed by a `/`-written path and name".

Copy 1 — the eligibility gate that decides whether a pod identity association may be recorded at all (`state.rs`): `is_role_arn` composes `::service_common::arn::parse_of(value, IAM_ROLE.vendor)` with the crate's own `role_path_and_name`, which takes the resource TYPE from the shared constant `::service_common::arn::IAM_ROLE.resource_type` and then strips the `/` an IAM path opens with.

Copy 2 — the session-vending path (`state/role_session.rs::resolved_role`), the other place this crate reads the very same `roleArn`: it calls the vendor-agnostic `::service_common::arn::parse` and then hand-writes the resource reading as the string literal `"role/"`.

The two copies have already drifted in two ways, which is exactly what `is_role_arn`'s own doc says must not happen ("so this crate cannot come to disagree with itself — or with the rest of the tree — about what an ARN is"):

* the eligibility copy requires the `iam` VENDOR (`parse_of(value, IAM_ROLE.vendor)`); the vending copy accepts any vendor, so `arn:aws:eks:us-east-1:000000000000:role/foo` reads as a role there and not here;
* the eligibility copy spells the resource type through the shared constant, the vending copy as a literal, so a change to `::service_common::arn::IAM_ROLE.resource_type` silently updates one reading and not the other.

Today the drift is masked, not harmless: every `role_arn` that reaches `resolved_role` has already passed the stricter eligibility gate (both registration seams run `association_refusal` -> `is_role_arn`), so the second reading can only ever answer the same thing — which is precisely why it can rot unnoticed. The fix is for `resolved_role` to ask the crate's one reading (`role_path_and_name`, or `::service_common::arn::IAM_ROLE.resource_type`) instead of the literal; that is a byte-for-byte identical predicate for every value, so no response and no existing test changes.

The crate's own test suite already asserts that this unification is complete, which it is not yet: `tests/all/shared_role_arn_reading.rs` opens with "the six fields of the value an association binds are read through the workspace's one ARN parse ... on BOTH paths this crate reads that value on".

## Evidence

Copy 1 — `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:937-962`:
```
fn is_role_arn(value: &str) -> bool {
    let vendor = ::service_common::arn::IAM_ROLE.vendor;
    let Some(parsed) = ::service_common::arn::parse_of(value, vendor) else {
        return false;
    };
    let Some(path_and_name) = role_path_and_name(parsed.resource) else {
        return false;
    };
...
fn role_path_and_name(resource: &str) -> Option<&str> {
    resource
        .strip_prefix(::service_common::arn::IAM_ROLE.resource_type?)?
        .strip_prefix('/')
}
```

The rule that function's own doc states, `state.rs:927-931`:
```
/// The six fields, the literal `arn` head, the non-empty partition and the `iam` vendor
/// are read through the workspace's one ARN parse
/// ([`::service_common::arn::parse_of`]), which is where the same `roleArn` is read on the
/// way to vending a session ([`role_session`]), so this crate cannot come to disagree with
/// itself — or with the rest of the tree — about what an ARN is.
```

Copy 2 — the session-vending path it names, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:378-389`:
```
    let parsed = ::service_common::arn::parse(role_arn)?;
    // An IAM role's resource is `role/<path><name>`, so a value whose resource names no
    // role names no role in any account either. The role NAME the session's own ARN
    // carries is read off this same ARN by the shared shaping, which addresses the role by
    // its name, so the path it sits under is not part of it.
    if parsed
        .resource
        .strip_prefix("role/")
        .is_none_or(str::is_empty)
    {
        return None;
    }
```

The test suite that claims the unification already covers both readings — `services/service-com-amazonaws-eksauth-eksauthfrontend/tests/all/shared_role_arn_reading.rs:3-8`:
```
//! THE ONE READING OF A POD IDENTITY ASSOCIATION'S `roleArn`: the six fields of the value
//! an association binds are read through the workspace's one ARN parse,
//! `::service_common::arn::parse_of`, on BOTH paths this crate reads that value on — the
//! eligibility gate that decides whether the association may be recorded at all, which
//! split the value itself before this test, and the session-vending path, which already
//! asked the shared parse — so the two cannot come to disagree about what an ARN is.
```

Test coverage that pins the behaviour the fix must not change: `tests/all/shared_role_arn_reading.rs` (every row driven through `AssumeRoleForPodIdentity`, admitted rows served a session of the role the ARN names, refused rows never recorded); `tests/all/assume_role_for_pod_identity.rs:713` (`the_registration_seam_refuses_what_eks_refuses`); `tests/all/shared_session_arn_shaping.rs` and `tests/all/assumed_role_user_id.rs` (both vend sessions through `resolved_role`, including the chained-target rows).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:937-962` and read `is_role_arn` / `role_path_and_name`: the resource type comes from `::service_common::arn::IAM_ROLE.resource_type` and the ARN is read with `parse_of(value, IAM_ROLE.vendor)`.
2. Open `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:378-389` and read `resolved_role`: the same `roleArn` is read with the vendor-agnostic `::service_common::arn::parse` and the resource type is the hand-written literal `"role/"`.
3. Confirm the two readings already disagree: `arn:aws:eks:us-east-1:000000000000:role/foo` names a role to copy 2 (any vendor accepted) and names none to copy 1 (`iam` vendor required); `arn:aws:iam::000000000000:role/foo:bar` names a role to copy 2 and none to copy 1 (`!path_and_name.contains(':')`).
4. Observe that nothing makes the two converge: a change to `::service_common::arn::IAM_ROLE.resource_type` updates copy 1 only, while copy 2 keeps answering on the literal.
5. Fix: have `resolved_role` ask the crate's one reading (`role_path_and_name`, i.e. `IAM_ROLE.resource_type` plus the `/`) instead of `strip_prefix("role/")`. The predicate is identical for every input, so `cargo test -p service-com-amazonaws-eksauth-eksauthfrontend` passes unchanged.
