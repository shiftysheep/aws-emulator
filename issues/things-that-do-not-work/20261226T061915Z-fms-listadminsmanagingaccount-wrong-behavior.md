Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 2d47e9239144864fbe110db1808d1ff41dbdd183

# AdminScope$OrganizationalUnitScope governs nothing: it is validated and reported back, but no reader of an administrative scope ever consults it

_Filed: 2026-12-26T06:19:15Z_
_Operation: ListAdminsManagingAccount | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2d47e9239144864fbe110db1808d1ff41dbdd183`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AdminScope` has four scope members. This crate gives THREE of them a reader that the scoping decisions consult — `admin_scope_manages_account` (state.rs:3035), `admin_scope_manages_policy_type` (state.rs:3078) and `admin_scope_manages_region` (state.rs:3103). `OrganizationalUnitScope` has no reader at all: it is validated by `admin_scope_error` (state.rs:3228-3244), stored by `PutAdminAccount` and reported back by `GetAdminScope`, and then never read again anywhere in `src/`.

The consequence is that an administrator granted every organizational unit of the organization — `AdminScope = {"OrganizationalUnitScope": {"AllOrganizationalUnitsEnabled": true}}`, with no `AccountScope` — manages NO account:

* `ListAdminsManagingAccount` does not report it, because `managing_admin_accounts` filters on `admin_scope_manages_account` alone (state.rs:1663), and that function returns `false` the moment `account_scope` is `None` (state.rs:3036-3038);
* every policy of that administrator applies to nothing, because `policy_scope_accounts_within` intersects the policy's own scope with the same `admin_scope_manages_account` predicate (state.rs:1869-1872), so `ListComplianceStatus` serves an empty page and `GetComplianceDetail` / `GetViolationDetails` / `GetProtectionStatus` answer `ResourceNotFoundException` for every account.

This is NOT the open `ORG_UNIT`-in-IncludeMap/ExcludeMap issue (20261225T215220Z-fms-listcompliancestatus-wrong-behavior--r2), which scopes itself explicitly to "the ORG_UNIT-keyed half of the same two maps" of a stored POLICY and cites `scoped_accounts`. This is the `AdminScope` member of an ADMINISTRATOR record, a different shape reached through a different predicate.

## Evidence

MODEL — `com.amazonaws.fms#ListAdminsManagingAccount` (smithy_query, verbatim): "Lists the accounts that are managing the specified Organizations member account. … This operation only returns the managing administrators that have the requested account within their AdminScope."

MODEL — `com.amazonaws.fms#AdminScope$OrganizationalUnitScope`: "Defines the Organizations organizational units that the specified Firewall Manager administrator can apply policies to."

MODEL — `com.amazonaws.fms#OrganizationalUnitScope$AllOrganizationalUnitsEnabled`: "A boolean value that indicates if the administrator can apply policies to all OUs within an organization. If true, the administrator can manage all OUs within the organization."

THE CRATE ASSERTS THERE IS A READING FOR ALL FOUR — `services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:2966-2974` (`default_admin_scope`'s doc):
```
/// Derived rather than stored, because it follows from the role: the default
/// administrator "has full administrative scope that allows administration of
/// all policy types, accounts, organizational units, and Regions"
/// (`AssociateAdminAccount`), so each of `AdminScope`'s four scopes grants
/// everything that scope can grant — stated so that this service's own reading
/// of the document ([`admin_scope_manages_policy_type`] and its siblings) grants
/// it all back. Nothing can narrow it, so no stored copy can drift from the role.
```
but only three such "siblings" exist. A grep of `src/` for `admin_scope_manages_` yields exactly `admin_scope_manages_account` (state.rs:3035), `admin_scope_manages_policy_type` (state.rs:3078) and `admin_scope_manages_region` (state.rs:3103) — there is no `admin_scope_manages_organizational_unit`, and `organizational_unit_scope` appears in `src/` only at its struct definition (`src/ops/types/shared_types.rs:55`), at its construction in `default_admin_scope` (state.rs:2982) and at its validation (state.rs:3228).

THE PREDICATE THAT DECIDES, AND IGNORES IT — `src/state.rs:3029-3038`:
```
/// This is `AccountScope`'s own documented reading, in one place so no reader
/// re-derives it: `AllAccountsEnabled` covers every account in the
/// organization; otherwise the listed `Accounts` are the accounts covered, or —
/// when `ExcludeSpecifiedAccounts` is set — the accounts NOT covered. An
/// administrator whose scope configures no `AccountScope` at all has been
/// granted no account, so it covers none.
pub fn admin_scope_manages_account(scope: &AdminScope, account_id: &str) -> bool {
    let Some(account_scope) = scope.account_scope.as_ref() else {
        return false;
    };
```

THE OPERATION THAT CALLS IT — `src/ops/list_admins_managing_account.rs:161`:
```
        let admins = store.managing_admin_accounts(::std::time::SystemTime::now());
```
and `src/state.rs:1658-1666`:
```
        accounts.extend(
            self.organization_admins
                .values()
                .filter(|admin| {
                    admin.status_at(now) == ORGANIZATION_STATUS_ONBOARDING_COMPLETE
                        && admin_scope_manages_account(&admin.admin_scope, caller)
                })
                .map(|admin| admin.account_id.clone()),
        );
```

THE SAME PREDICATE NARROWS EVERY POLICY — `src/state.rs:1862-1872`:
```
        // The accounts the administrator in force "can apply policies to" are
        // the only ones its policies are applied to, so the policy's own scope
        // is intersected with its `AccountScope`. With none in force the default
        // administrator's scope governs, and that covers every account.
        let Some(scope) = self.governing_admin_scope(now) else {
            return policy_scope;
        };
        policy_scope
            .into_iter()
            .filter(|account| admin_scope_manages_account(scope, account))
            .collect()
```

THE MEMBER IS STORED AND VALIDATED, SO IT IS NOT "UNSUPPORTED" — `src/state.rs:3228-3243` weighs `ou_scope.all_organizational_units_enabled` / `organizational_units` / `exclude_specified_organizational_units` through `all_or_specified_scope_error`, and `src/ops/get_admin_scope.rs:247` reports `admin.admin_scope.clone()` back verbatim.

TEST COVERAGE — the row table in `tests/all/admin_account_scopes.rs:982-1017` (`an_administrator_manages_the_caller_exactly_when_its_account_scope_covers_it`) spans six `AccountScope` shapes and one control row whose scope is `{"RegionScope": {"AllRegionsEnabled": true}}` (`"no account scope at all"`, expected `false`). No row grants an `OrganizationalUnitScope`, so nothing pins the answer for one. `tests/all/admin_account_scopes.rs:801-825` exercises `OrganizationalUnitScope` only for the "you cannot specify both" VALIDATION refusal, never for what it grants.

## Steps to Reproduce

1. Boot the emulator with the Organizations control plane mounted, the emulator account as the organization's management account, and a member account B in an organizational unit `ou-abc1-12345678`.
2. Call AssociateAdminAccount with the management account so the organization is onboarded.
3. Call PutAdminAccount with `{"AdminAccount": <the emulator account>, "AdminScope": {"OrganizationalUnitScope": {"AllOrganizationalUnitsEnabled": true}, "RegionScope": {"AllRegionsEnabled": true}}}` and wait out the onboarding span so the scope is in force.
4. Call GetAdminScope for that account — the response reports the `OrganizationalUnitScope` back verbatim, with `Status` `ONBOARDING_COMPLETE`, so the scope is stored and in force.
5. Call ListAdminsManagingAccount with `{}`. Observed: only the default administrator is reported. Expected per the operation's own doc sentence ("This operation only returns the managing administrators that have the requested account within their AdminScope") and per `AllOrganizationalUnitsEnabled` ("the administrator can manage all OUs within the organization"): the onboarded administrator too, since every OU of the organization — and therefore the caller — is within its AdminScope.
6. Call PutPolicy with no IncludeMap/ExcludeMap, then ListComplianceStatus for that policy. Observed: an empty `PolicyComplianceStatusList`, because `policy_scope_accounts_within` (src/state.rs:1869-1872) intersected the whole organization with `admin_scope_manages_account`, which returned false for every account.
7. Grep `src/` for `admin_scope_manages_` and for `organizational_unit_scope`: three readers exist (account, policy type, Region) and none of them reads the OU scope, although `default_admin_scope`'s doc (state.rs:2966-2974) claims a reading for each of `AdminScope`'s four scopes.
