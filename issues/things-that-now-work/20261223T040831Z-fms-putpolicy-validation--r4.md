Issue-Severity: HIGH
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 39e0d8ab64bee9ecdfbfa5b8666c61040fc20916

# PutPolicy's CREATE branch never weighs the governing AdminScope, so a delegated administrator creates a policy the same response reports as OUT_OF_ADMIN_SCOPE and can never edit or delete

_Filed: 2026-12-23T04:08:31Z_
_Operation: PutPolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `39e0d8ab64bee9ecdfbfa5b8666c61040fc20916`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AdminScope$PolicyTypeScope` is documented as defining the policy types an administrator "can create and manage", and `AdminScope$RegionScope` as defining the Regions it "can perform actions in". PutPolicy applies that scope only on the UPDATE path: the create branch mints the `PolicyId`, the ARN and the record without ever consulting `admin_scope_manages_policy_type` / `admin_scope_manages_region` (the two helpers the crate already owns and already applies through `policy_status` / `policy_mutation_refusal`).

The result is a self-contradictory 200: with the calling account onboarded as a delegated administrator whose `PolicyTypeScope` does not name the requested `SecurityServicePolicyData.Type`, or whose `RegionScope` does not cover the Region the request is signed for, PutPolicy stores the policy and then derives and returns `PolicyStatus = OUT_OF_ADMIN_SCOPE` for the very document it just wrote — the status the model defines as "the administrator can view the policy, but they can't edit or delete the policy". From that moment on the same caller is refused `PutPolicy` (put_policy.rs:577) and `DeletePolicy` (delete_policy.rs:221-227) on that policy, so the create leaves behind state the creator cannot remove and cannot amend. The same handler's UPDATE branch refuses exactly this condition; the create branch mints it.

This is distinct from the fixed issue 20261026T015338Z-fms-putpolicy-validation--r3 ("PutPolicy edits a policy it reports as OUT_OF_ADMIN_SCOPE"), which closed the EDIT path only; the create path still produces the out-of-scope policy that issue's refusal then locks.

## Evidence

Smithy (via smithy_query shape=com.amazonaws.fms#AdminScope):
  `AdminScope$PolicyTypeScope` — "Defines the Firewall Manager policy types that the specified Firewall Manager administrator can create and manage."
  `AdminScope$RegionScope` — "Defines the Amazon Web Services Regions that the specified Firewall Manager administrator can perform actions in."
  `Policy$PolicyStatus` / `CustomerPolicyStatus` — `OUT_OF_ADMIN_SCOPE` is "The administrator can view the policy, but they can't edit or delete the policy."

The handler applies the scope on UPDATE only —
services/service-com-amazonaws-fms-awsfms-20180101/src/ops/put_policy.rs:577-579:
```
                if let Some(refusal) = store.policy_mutation_refusal(existing, now) {
                    return Err(PutPolicyErrorModeled::InvalidOperationException(refusal).into());
                }
```
— and not on CREATE; put_policy.rs:615-617 and 628-634 are the whole create branch's gating:
```
            // CREATE: mint the identifiers and the ARN.
            None => {
                if store.policies.len() >= MAX_POLICIES {
...
                let policy_id = crate::state::mint_identifier();
                crate::state::PolicyRecord {
                    policy_arn: crate::state::policy_arn(&region, &policy_id),
```
Its own response then declares the new policy out of scope — put_policy.rs:646-650:
```
        let policy_status = store.policy_status(&record, now);
        let output = PutPolicyOutput {
            policy: Some(record.policy(policy_status)),
```
The handler's own module doc states the asymmetry with no reason for it — put_policy.rs:13-19:
```
//! * CREATE (`Policy.PolicyId` absent) — the service mints the `PolicyId` and the
//!   first `PolicyUpdateToken`, builds the policy ARN, and stores the whole
//!   modelled `Policy` plus the request's `TagList`.
//! * UPDATE (`Policy.PolicyId` present) — the policy must be one the
//!   administrative scope governing it covers (a policy reported
//!   `OUT_OF_ADMIN_SCOPE` is one the administrator "can view … but they can't
//!   edit or delete")
```
The helpers the create path skips already exist in this crate: src/state.rs:3204 `pub fn admin_scope_manages_policy_type(...)` (whose doc quotes "third-party policy types ... can only be managed by the Firewall Manager default administrator") and src/state.rs:3229 `pub fn admin_scope_manages_region(...)`.

Test coverage: services/service-com-amazonaws-fms-awsfms-20180101/tests/all/policy_status_derivation.rs:309-319 names the pinned behaviour ("The status the rule says a policy of `security_service_type` created in `region` has under one scope row" → "OUT_OF_ADMIN_SCOPE") and :407 creates it with `put_new`, which asserts 200 (policy_status_derivation.rs:110-114). tests/all/policy_mutation_admin_scope.rs:117-124 does the same as setup. Neither states a reason for permitting the out-of-scope CREATE; the sibling test widening_the_administrative_scope_makes_the_policy_editable_again (policy_mutation_admin_scope.rs:258-279) already shows the supported way to obtain an out-of-scope policy — create it while the default administrator governs, then narrow the scope — so those fixtures can keep their coverage.

## Steps to Reproduce

1. Boot the emulator; have the organization's management account (the calling account) call AssociateAdminAccount for ANOTHER account, so a default administrator association exists but is not the caller (see tests/all/policy_status_derivation.rs:205 `emulator_with_another_default_administrator`).
2. Call PutAdminAccount for the CALLING account with an AdminScope whose PolicyTypeScope names only `WAFV2` and whose RegionScope names only `us-west-2`, and wait out the onboarding so the scope is ONBOARDING_COMPLETE and in force.
3. Call PutPolicy, signed for us-east-1, with a new policy whose SecurityServicePolicyData.Type is `SHIELD_ADVANCED` — a type the scope does not name, in a Region the scope does not cover.
4. Observe HTTP 200: the policy is stored and the response's Policy.PolicyStatus is `OUT_OF_ADMIN_SCOPE`.
5. Call PutPolicy again with that PolicyId and its token, and DeletePolicy with that PolicyId: both are refused 400 InvalidOperationException, so the policy just created can never be edited or deleted by its creator.
