Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 9071853771cb3bdfd7b624af030bd97e0349d966

# ListDiscoveredResources weighs MemberAccountIds against the Firewall Manager-local roster, so an account AWS Organizations records as a member is refused "not a member of your organization"

_Filed: 2026-12-14T23:05:45Z_
_Operation: ListDiscoveredResources | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9071853771cb3bdfd7b624af030bd97e0349d966`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MemberAccountIds` is documented to name an account of the caller's organization, and this crate owns an Organizations-backed answer to that predicate — `crate::state::caller_organization_accounts` / `non_member_account_refusal`, whose own module doc names `ListDiscoveredResources`' `MemberAccountIds` as one of the two members resolved through it. The handler does not call it. It resolves the named account against `crate::state::organization_accounts(&store, discoverable, now)` instead, which is `ComAmazonawsFmsAwsfms20180101State::member_accounts` (the administrator association, the accounts `PutAdminAccount` onboarded, and the account ids stored policies name in their `IncludeMap`/`ExcludeMap`) plus the accounts the discovery inventory already holds resources in.

Those two sets are not the same set. An account AWS Organizations really records as a member of the caller's organization, but which this Firewall Manager store has never been told about — it is no administrator, no stored policy's scope map names it, and no emulated service holds a resource of its — is outside `organization_accounts` and is therefore refused `InvalidInputException` with the message "MemberAccountIds names account <id>, which is not a member of your organization", although the organization does hold it. The correct answer for such an account is the empty page the handler's own doc describes ("A MEMBER account that owns nothing … answer an EMPTY `Items`").

The two halves of the crate then contradict each other on one predicate in one store state: `PutAdminAccount` resolves the SAME documented sentence against Organizations' roster and ACCEPTS that account as a member of the organization, while `ListDiscoveredResources` refuses the same account id as not being one. The crate's own test fixture already builds that state (it seeds four Organizations member accounts and onboards only one of them into Firewall Manager) but probes `ListDiscoveredResources` with only the onboarded member and with an account that is outside both rosters, so the divergence is never exercised.

This is NOT the fixed "ListDiscoveredResources can never report a resource" inventory gap, and not the fixed "non-member account accepted" gap: the membership check added by that fix is present and runs — it consults the wrong roster.

## Evidence

Smithy, `smithy_query(query="doc", shape="com.amazonaws.fms#ListDiscoveredResourcesRequest", member="MemberAccountIds")`:

  "The Amazon Web Services account IDs to discover resources in. Only one account is supported per request. The account must be a member of your organization."

The crate's Organizations-backed roster module claims THIS member — services/service-com-amazonaws-fms-awsfms-20180101/src/state/organization_roster.rs:7-18:

```
//! Several members of this service's API are documented as naming an account of
//! the caller's organization in Organizations: `AssociateAdminAccount`'s
//! `AdminAccount` ("This account must be a member account of the organization in
//! Organizations whose resources you want to protect") and
//! `ListDiscoveredResources`' `MemberAccountIds` ("The account must be a member
//! of your organization"). Who belongs to an organization is Organizations' own
//! state, so an account such a member names is resolved THERE — the same shared
//! engine this crate already reads the organization's management account out of
//! ([`super::organization_management_account`]) — and an account that
//! organization does not hold is refused with the modelled
//! `InvalidInputException` …
```

But the handler resolves it against the Firewall Manager-local set instead — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/list_discovered_resources.rs:226-228:

```
            let store = state.lock();
            crate::state::require_administrator_at(&store, &region, now)?;
            crate::state::organization_accounts(&store, discoverable, now)
```

...and refuses from that set — list_discovered_resources.rs:259-264:

```
        if !accounts.contains(account) {
            return Err(ListDiscoveredResourcesErrorModeled::InvalidInputException(
                crate::state::not_an_organization_member("MemberAccountIds", account),
            )
            .into());
        }
```

What that set is — services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:3785-3793:

```
pub fn organization_accounts(
    store: &ComAmazonawsFmsAwsfms20180101State,
    discoverable: BTreeSet<String>,
    now: SystemTime,
) -> BTreeSet<String> {
    let mut accounts = store.member_accounts(now);
    accounts.extend(discoverable);
    accounts
}
```

and state.rs:1973-1986, which is only what this service's own control plane was told about:

```
    pub fn member_accounts(&self, now: SystemTime) -> BTreeSet<String> {
        let mut accounts = BTreeSet::new();
        if let Some(admin) = self.admin_account.as_ref().filter(|a| a.is_active_at(now)) {
            accounts.insert(admin.account_id.clone());
        }
        …
        accounts.extend(self.organization_admins.keys().cloned());
```

The sibling that resolves the SAME documented sentence against Organizations — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/put_admin_account.rs:288 and 320-328:

```
        let organization_accounts = crate::state::caller_organization_accounts(&*self.engine);
…
        if organization_accounts
            .as_ref()
            .is_some_and(|accounts| !accounts.contains(&input.admin_account))
        {
            return Err(PutAdminAccountErrorModeled::InvalidInputException(
                crate::state::not_an_organization_member("AdminAccount", &input.admin_account),
            )
            .into());
        }
```

and services/service-com-amazonaws-fms-awsfms-20180101/src/ops/associate_admin_account.rs:270-276, which goes through the shared refusal whose doc says it is "The ONE wording this service gives the class, so two operations making the same documented check cannot word it differently" (organization_roster.rs:92-93).

Test coverage that builds the diverging state but never probes it — services/service-com-amazonaws-fms-awsfms-20180101/tests/all/management_account_only_calls/put_admin_account_organization_membership.rs:69-77 seeds four Organizations members:

```
const MEMBER_ACCOUNTS: [&str; 4] = [
    "222222222222",
    "333333333333",
    "8",
    "123456789012345678901234567890",
];
/// An account the seeded organization holds, used where one row is enough.
const MEMBER_ACCOUNT: &str = MEMBER_ACCOUNTS[0];
```

while `a_refused_write_leaves_the_account_outside_every_organization_surface` onboards only `MEMBER_ACCOUNT` (lines 310-316) and then probes `ListDiscoveredResources` with only that account and `NON_MEMBER_ACCOUNT` (lines 361-390) — leaving `333333333333`, `8` and `123456789012345678901234567890` as Organizations members that the handler would refuse. That suite's own doc states the handler's premise, in direct conflict with organization_roster.rs above — put_admin_account_organization_membership.rs:38-42:

```
//! And the admission does not stop at the administrator record: the accounts this
//! store records as the organization's are what `ListMemberAccounts` reports,
//! what a discovery request's `MemberAccountIds` is weighed against, …
```

## Steps to Reproduce

1. Start the emulator with Firewall Manager, AWS Organizations and Amazon EC2 mounted.
2. In Organizations, create an organization for the caller and record a member account 333333333333 (as `seed_organization` in tests/all/management_account_only_calls/put_admin_account_organization_membership.rs does).
3. Call `AssociateAdminAccount` with the caller's account so the Firewall Manager administrator gate passes.
4. Call `ListDiscoveredResources` with `{"MemberAccountIds": ["333333333333"], "ResourceType": "AWS::EC2::VPC"}`.
5. Observe HTTP 400 `InvalidInputException` with "MemberAccountIds names account 333333333333, which is not a member of your organization", although AWS Organizations records 333333333333 as a member of the caller's organization.
6. Call `PutAdminAccount` with `{"AdminAccount": "333333333333"}` in the same emulator: it is accepted, because that handler resolves the same documented membership sentence against `crate::state::caller_organization_accounts`.
7. Repeat step 4: it now succeeds with `Items: []`, showing the first refusal depended on the account's Firewall Manager footprint rather than on its organization membership.
