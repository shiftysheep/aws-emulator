Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 41d1f6ef2e855f293e35386e1bfe9bc18aa291a4

# A delegated administrator's PolicyTypeScope grants THIRD_PARTY_FIREWALL whenever PolicyTypes lists it, although the model reserves third-party policy types to the default administrator

_Filed: 2026-12-26T17:01:33Z_
_Operation: GetPolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `41d1f6ef2e855f293e35386e1bfe9bc18aa291a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`admin_scope_manages_policy_type` is the crate's one reading of `AdminScope$PolicyTypeScope`, and every status and refusal derived from an administrative scope goes through it: `policy_status` (which `GetPolicy`, `ListPolicies` and both policy writers report `Policy$PolicyStatus` from), `policy_mutation_refusal` (the edit/delete gate of `PutPolicy` and `DeletePolicy`) and `policy_creation_refusal` (the `PutPolicy` CREATE gate).

It honours "except for third-party policy types" ONLY on the `AllPolicyTypesEnabled` branch. The second branch — the listed `PolicyTypes` — is matched unconditionally, so an administrator `PutAdminAccount` onboarded with `PolicyTypeScope: {"PolicyTypes": ["THIRD_PARTY_FIREWALL"]}` is treated as managing third-party policy types: `GetPolicy` reports such a policy as `ACTIVE` rather than `OUT_OF_ADMIN_SCOPE`, `PutPolicy`'s CREATE gate mints one for that administrator, and `PutPolicy`/`DeletePolicy` let it edit and delete one.

The model states the rule absolutely, and the crate quotes it twice as an absolute rule immediately above the code that breaks it — `state.rs:3057` and `state.rs:3069-3071`, the latter calling `default_admin_scope` "the one administrator whose scope names it", which is exactly what the `PolicyTypes` branch two lines below makes false. `PutAdminAccount` also stores such a scope without refusal: `admin_scope_error` only checks the all-or-specified rule of `AccountScope` / `OrganizationalUnitScope`.

## Evidence

Smithy model, `com.amazonaws.fms#PolicyTypeScope$AllPolicyTypesEnabled` (smithy_query query="doc"):

> "Allows the specified Firewall Manager administrator to manage all Firewall Manager policy types, except for third-party policy types. **Third-party policy types can only be managed by the Firewall Manager default administrator.**"

and `com.amazonaws.fms#AssociateAdminAccount`:

> "Sets a Firewall Manager default administrator account. **The Firewall Manager default administrator account can manage third-party firewalls** and has full administrative scope…"

The crate restates that as an absolute rule — `services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:3055-3059`:
```
/// The `SecurityServiceType` of a THIRD-PARTY firewall policy: the policy type
/// `PolicyTypeScope$AllPolicyTypesEnabled` excepts, because "third-party policy
/// types can only be managed by the Firewall Manager default administrator".
/// One of [`crate::ops::types::SECURITY_SERVICE_TYPE_VALUES`].
pub const SECURITY_SERVICE_THIRD_PARTY_FIREWALL: &str = "THIRD_PARTY_FIREWALL";
```
and `state.rs:3067-3072`, inside the doc of the very function below:
```
/// `AllPolicyTypesEnabled` "allows the specified Firewall Manager administrator
/// to manage all Firewall Manager policy types, except for third-party policy
/// types" ([`SECURITY_SERVICE_THIRD_PARTY_FIREWALL`], which "can only be
/// managed by the Firewall Manager default administrator" — the one
/// administrator whose scope names it, [`default_admin_scope`]), and the listed
/// `PolicyTypes` are "the list of policy types that the specified Firewall
/// Manager administrator can manage".
```

The code under it grants it anyway — `state.rs:3078-3093`:
```
pub fn admin_scope_manages_policy_type(scope: &AdminScope, security_service_type: &str) -> bool {
    let Some(policy_type_scope) = scope.policy_type_scope.as_ref() else {
        return false;
    };
    if policy_type_scope.all_policy_types_enabled
        && security_service_type != SECURITY_SERVICE_THIRD_PARTY_FIREWALL
    {
        return true;
    }
    policy_type_scope
        .policy_types
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|listed| listed == security_service_type)
}
```
The exception guard is on the `all_policy_types_enabled` branch only; the `policy_types` branch (the last five lines) returns `true` for `THIRD_PARTY_FIREWALL` for ANY administrator whose list names it — including a delegated one, which `default_admin_scope` is not (`state.rs:2975-2990` builds the default administrator's scope with `all_policy_types_enabled` plus every type).

What the reported status is read from — `src/state.rs:1967-1979`:
```
    pub fn policy_status(&self, record: &PolicyRecord, now: SystemTime) -> &'static str {
        let Some(scope) = self.governing_admin_scope(now) else {
            return POLICY_STATUS_ACTIVE;
        };
        let security_service_type = record.policy.security_service_policy_data.r#type.as_str();
        if admin_scope_manages_policy_type(scope, security_service_type)
            && admin_scope_manages_region(scope, &record.region)
```
reached by the reader this issue is filed against — `src/ops/get_policy.rs:180-186`:
```
        Ok(GetPolicyOutput {
            // `PolicyStatus` is SERVICE-DERIVED — "whether the policy is in or
            // out of an admin's policy or Region scope" — so it is read from
            // the store, never from the document the policy was written with.
            policy: Some(record.policy(store.policy_status(record, now))),
```
and by the CREATE gate — `src/ops/put_policy.rs:632-638`:
```
                if let Some(refusal) = store.policy_creation_refusal(
                    policy.security_service_policy_data.r#type.as_str(),
                    &region,
                    now,
                ) {
```

Nothing refuses the scope on the write side either: `src/ops/put_admin_account.rs:347-358` runs `crate::state::admin_scope_error`, which (state.rs:3116-3148, `all_or_specified_scope_error`) only states the "you cannot specify both" rule of `AccountScope` and `OrganizationalUnitScope`.

Test coverage: `tests/all/admin_account_scopes.rs:1349-1353` pins the current reading —
```
        PolicyTypeCase {
            name: "all policy types enabled and the third-party type listed",
            scope: policy_type_scope(Some(&[SECURITY_SERVICE_THIRD_PARTY_FIREWALL]), true),
            manages: |_| true,
        },
```
its stated reason being `tests/all/admin_account_scopes.rs:1316-1320` ("A `PolicyTypeScope`'s two members are INDEPENDENT grants… plus, when `AllPolicyTypesEnabled` is set, every policy type 'except for third-party policy types'"). The model sentence quoted above contradicts that reason directly: it reserves third-party policy types to the default administrator outright, not merely to the `AllPolicyTypesEnabled` branch. `tests/all/policy_status_derivation.rs:261,281,309` likewise only exercises `manages_policy_type: |policy_type| policy_type != THIRD_PARTY_FIREWALL`, i.e. the flag branch — no test drives a delegated administrator whose `PolicyTypes` names the third-party type against `GetPolicy` / `PutPolicy`.

## Steps to Reproduce

1. Boot the emulator with an organization whose management account is the emulator account, and call AssociateAdminAccount so the organization is onboarded to Firewall Manager (the default administrator is some OTHER account id, so the emulator account can hold a delegated role).
2. Call PutAdminAccount with AdminAccount = the emulator account and AdminScope = {"PolicyTypeScope":{"PolicyTypes":["THIRD_PARTY_FIREWALL"]},"RegionScope":{"AllRegionsEnabled":true},"AccountScope":{"AllAccountsEnabled":true},"OrganizationalUnitScope":{"AllOrganizationalUnitsEnabled":true}} — accepted 200; admin_scope_error does not refuse a PolicyTypes naming the third-party type.
3. Wait out the onboarding so GetAdminScope reports Status ONBOARDING_COMPLETE, which is what makes the scope IN FORCE (governing_admin_scope, state.rs:1932-1937).
4. Call PutPolicy with Policy.SecurityServicePolicyData.Type = "THIRD_PARTY_FIREWALL" and ResourceType = "AWS::EC2::VPC".
5. Observe 200: policy_creation_refusal returns None because admin_scope_manages_policy_type matched the PolicyTypes entry, so a delegated administrator mints a third-party firewall policy.
6. Call GetPolicy with the minted PolicyId and observe Policy.PolicyStatus = "ACTIVE", and that DeletePolicy/PutPolicy on it are accepted — i.e. a non-default administrator manages a third-party policy type, which the model says "can only be managed by the Firewall Manager default administrator" and which src/state.rs:3069-3071 says only default_admin_scope names.
