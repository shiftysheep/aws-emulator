Issue-Severity: HIGH
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 7e4b625f83dd37960ce5dce57a791d0c57e42f72

# PutPolicy's UPDATE branch weighs the STORED policy's type against the governing AdminScope, never the type the update writes, so an edit mints the out-of-scope policy the CREATE branch refuses

_Filed: 2026-12-25T15:22:12Z_
_Operation: PutPolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `7e4b625f83dd37960ce5dce57a791d0c57e42f72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

PutPolicy gates a CREATE on the administrative scope in force (`policy_creation_refusal`, which weighs the requested `SecurityServicePolicyData.Type` and the Region), with the stated reason that storing such a policy "would mint, in one call, exactly the policy the same scope reports `OUT_OF_ADMIN_SCOPE` and so forbids its creator to edit or delete".

The UPDATE branch applies only `policy_mutation_refusal(existing, now)` — a check on the STORED record. `SecurityServicePolicyData` is `@required` on `Policy`, so every update carries a type, and nothing weighs the type the update WRITES. An administrator whose `PolicyTypeScope` covers `WAFV2` but not `SHIELD_ADVANCED` can therefore take a stored `WAFV2` policy (status `ACTIVE`, so the mutation refusal passes) and rewrite its `SecurityServicePolicyData.Type` to `SHIELD_ADVANCED`. The call answers 200, and the very same response reports `Policy.PolicyStatus = OUT_OF_ADMIN_SCOPE`, because the status is derived from the NEW record. From that point the same caller is refused `PutPolicy` (the mutation refusal now fires) and `DeletePolicy` on that policy: the edit leaves behind state its own administrator can neither amend nor remove.

This is the UPDATE-path twin of the already-fixed CREATE-path gap (20261223T040831Z-fms-putpolicy-validation--r4), which closed only the branch that mints a new id; the edit path still produces exactly the out-of-scope policy that issue's refusal then locks. The two branches of ONE handler disagree about the same rule.

## Evidence

The CREATE branch weighs the type the request carries — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/put_policy.rs:632-638:
```
                if let Some(refusal) = store.policy_creation_refusal(
                    policy.security_service_policy_data.r#type.as_str(),
                    &region,
                    now,
                ) {
                    return Err(PutPolicyErrorModeled::InvalidOperationException(refusal).into());
                }
```
with the reason stated two lines above (put_policy.rs:628-631):
```
                // storing it would mint, in one call, exactly the policy the
                // same scope reports `OUT_OF_ADMIN_SCOPE` and so forbids its
                // creator to edit or delete. Decided before anything is
                // written, so a refused create leaves the store as it was.
```

The UPDATE branch weighs only the STORED record — put_policy.rs:582-584:
```
                if let Some(refusal) = store.policy_mutation_refusal(existing, now) {
                    return Err(PutPolicyErrorModeled::InvalidOperationException(refusal).into());
                }
```
and `policy_mutation_refusal` reads the status off the record it is handed — src/state.rs:2046-2053:
```
    pub fn policy_mutation_refusal(
        &self,
        record: &PolicyRecord,
        now: SystemTime,
    ) -> Option<InvalidOperationException> {
        if self.policy_status(record, now) != POLICY_STATUS_OUT_OF_ADMIN_SCOPE {
            return None;
        }
```
`policy_status` is derived from `record.policy.security_service_policy_data.r#type` — src/state.rs:1971-1973:
```
        let security_service_type = record.policy.security_service_policy_data.r#type.as_str();
        if admin_scope_manages_policy_type(scope, security_service_type)
            && admin_scope_manages_region(scope, &record.region)
```

The same handler then reports the NEW record as out of scope — put_policy.rs:665-672:
```
        let arn = record.policy_arn.clone();
        // The derived status, read from the store the same way every other
        // reader of this policy reads it.
        let policy_status = store.policy_status(&record, now);
        let output = PutPolicyOutput {
            policy: Some(record.policy(policy_status)),
            policy_arn: Some(record.policy_arn.clone()),
        };
```

Smithy (smithy_query shape=com.amazonaws.fms#Policy): `SecurityServicePolicyData` is `"required": true`, and `PolicyStatus`/`CustomerPolicyStatus` documents `OUT_OF_ADMIN_SCOPE` as "The administrator can view the policy, but they can't edit or delete the policy." `AdminScope$PolicyTypeScope` "Defines the Firewall Manager policy types that the specified Firewall Manager administrator can create and manage."

Test coverage: tests/all/policy_mutation_admin_scope.rs exercises the edit path only with the type the policy was created with (`edit(stored, security_service_type, resource_type, "renamed")`, lines 154 and 311 and 503, where `security_service_type` is the one passed to `create`), and `the_scope_in_force_refuses_to_create_a_policy_it_does_not_cover` (line 402) covers the create branch. No test edits a policy into a type the scope does not cover, and none states a reason for permitting it, so closing the gap leaves every existing assertion unchanged.

## Steps to Reproduce

1. Boot the emulator; have the organization's management account call AssociateAdminAccount for ANOTHER account, so a default administrator association exists but is not the caller.
2. Call PutAdminAccount for the CALLING account with an AdminScope whose PolicyTypeScope names only WAFV2 and whose RegionScope names the Region you will sign for; wait out the onboarding so the scope is ONBOARDING_COMPLETE and in force.
3. Call PutPolicy with a new policy whose SecurityServicePolicyData.Type is WAFV2 — accepted, and the response reports PolicyStatus = ACTIVE. Keep the PolicyId and PolicyUpdateToken.
4. Call PutPolicy again with that PolicyId and token, changing SecurityServicePolicyData.Type to SHIELD_ADVANCED (and ResourceType to one valid for it, e.g. AWS::EC2::EIP).
5. Observe HTTP 200: the edit is stored and the SAME response reports Policy.PolicyStatus = OUT_OF_ADMIN_SCOPE.
6. Call PutPolicy once more with that PolicyId and the rotated token, and DeletePolicy with that PolicyId: both are refused 400 InvalidOperationException, so the policy the caller just rewrote can no longer be edited or deleted by its administrator.
