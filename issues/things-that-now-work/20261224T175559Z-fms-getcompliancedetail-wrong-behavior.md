Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 359aabd1e7d6090abe433438024cc87a0d99b16e

# The policy-scope member-account gate never consults the AWS Organizations roster its own sibling handlers take, so an organization member is answered not-found

_Filed: 2026-12-24T17:55:59Z_
_Operation: GetComplianceDetail | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `359aabd1e7d6090abe433438024cc87a0d99b16e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

GetComplianceDetail (and the other readers narrowed by a (policy, member account) pair — GetViolationDetails, ListComplianceStatus and GetProtectionStatus) resolve the request's member account through `ComAmazonawsFmsAwsfms20180101State::policy_applies_to_account` -> `policy_scope_accounts`, whose "all accounts" base is `ComAmazonawsFmsAwsfms20180101State::member_accounts` — a PURE method on this service's own store (the associated administrator, the accounts PutAdminAccount onboarded, and the account ids stored policy scope maps name). It never reads the AWS Organizations roster, even though this crate owns the helper for exactly that (`caller_organization_accounts` / `organization_member_accounts` in `src/state/organization_roster.rs`) and three sibling handlers in this same crate take it.

The consequence: for a policy written with no IncludeMap — which `Policy$IncludeMap` documents as applying "the policy to all accounts except for those specified by the ExcludeMap" — an account AWS Organizations records as a member of the caller's organization, but which this service's own control plane was never told about, is NOT in the policy's scope. GetComplianceDetail answers it with the modelled ResourceNotFoundException, GetViolationDetails likewise, ListComplianceStatus omits it from the page, and GetProtectionStatus refuses it. The very same account is ACCEPTED in the same emulator by ListDiscoveredResources' `MemberAccountIds` and by BatchAssociateResource when a resource it owns is associated, because those three handlers combine the store's records with the roster through `organization_member_accounts`.

So one and the same question — "is this account a member account of the organization?" — is answered two different ways by two sets of handlers in this crate, and the half that answers it narrowly is the half the state module's own rule says must take the roster.

## Evidence

The rule, stated in this crate's state module — `services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:3629-3632` (doc of `organization_accounts`):

    /// This is what THIS service records about the organization. Membership of an
    /// organization is AWS Organizations' own state, so an operation that weighs an
    /// account against the organization's membership takes these together with the
    /// roster that service records ([`organization_member_accounts`]).

The side that takes it — `src/ops/list_discovered_resources.rs:239-242`:

            crate::state::organization_member_accounts(
                roster,
                crate::state::organization_accounts(&store, discoverable, now),
            )

and `src/ops/batch_associate_resource.rs:305-308` / `src/ops/batch_disassociate_resource.rs:280-283`, identically.

The side that does not — `src/ops/get_compliance_detail.rs:203`:

        if !store.policy_applies_to_account(&policy.policy, &input.member_account, now) {

which is `src/state.rs:1858-1865`:

    pub fn policy_applies_to_account(... ) -> bool {
        self.policy_scope_accounts(policy, now).contains(account)
    }

and `src/state.rs:1824-1830`, whose "all accounts" base is the store-only set:

            let excluded = scoped_accounts(policy.exclude_map.as_ref());
            self.member_accounts(now)
                .into_iter()
                .filter(|account| !excluded.contains(account))
                .collect()

`member_accounts` (`src/state.rs:1712-1743`) takes only `&self` and `now` — it has no engine handle and therefore cannot read the roster; its own doc concedes the split at `src/state.rs:1673-1676`: "Which accounts the organization holds is Organizations' own state ([`caller_organization_accounts`] …); what THIS store holds is every account id its own control plane was told about".

The same handler calls `policy_scope_accounts` again for the page it serves (`src/ops/list_compliance_status.rs:227`, `src/ops/get_protection_status.rs:275`, `src/ops/get_violation_details.rs:202`), so all four surfaces share the narrow answer.

The modelled text the narrow answer contradicts — `Policy$IncludeMap` (smithy_query doc): "If you do not specify an IncludeMap, then Firewall Manager applies the policy to all accounts except for those specified by the ExcludeMap."

Test coverage: the compliance suites build their "organisation roster" by STORING A POLICY that names the accounts in an IncludeMap — `tests/all/compliance_status.rs:193-206` (`put_roster`, comment: "The accounts the organisation records beside the administrator, contributed by a policy that names them") — and never seed the AWS Organizations store at all, so the roster path is untested for these operations rather than pinned. The roster path IS exercised for the other three surfaces, in `tests/all/management_account_only_calls/put_admin_account_organization_membership.rs:533` (`an_account_organizations_records_as_a_member_is_served_the_discovery`) and `:583` (`a_resource_of_an_account_organizations_records_is_associable`), whose module doc at lines 38-47 enumerates the surfaces the admission reaches and says "an account Organizations records as the organization's is inside the latter two whatever this store holds for it" — the compliance surfaces are not among them.

(Distinct from the open issue `20261024T000557Z-fms-listmemberaccounts-wrong-behavior`, which is about what the ListMemberAccounts PAGE reports; this is the member-account GATE of the four (policy, account)-narrowed reads.)

## Steps to Reproduce

1. Mount the FMS and AWS Organizations emulators on the same engine. As account A (the account the emulator presents), create an organization in Organizations and record accounts B and C as its members.
2. POST AssociateAdminAccount with {"AdminAccount": "<A>"} — 200.
3. POST PutPolicy with a policy carrying neither IncludeMap nor ExcludeMap (e.g. SecurityServicePolicyData.Type = WAFV2, ResourceType = AWS::ApiGateway::Stage). Note the minted PolicyId.
4. POST ListDiscoveredResources with {"MemberAccountIds": ["<B>"], "ResourceType": "AWS::EC2::Instance"}. Observed: 200 — B is accepted as a member of the organization (src/ops/list_discovered_resources.rs:239).
5. POST GetComplianceDetail with {"PolicyId": "<id>", "MemberAccount": "<B>"}. Observed: 400 ResourceNotFoundException. Expected: B is in the policy's scope, because the policy specifies no IncludeMap and Organizations records B as a member of the caller's organization.
6. POST ListComplianceStatus with {"PolicyId": "<id>"}. Observed: the page holds only A. POST GetViolationDetails / GetProtectionStatus naming B: both refuse with ResourceNotFoundException for the same reason.
