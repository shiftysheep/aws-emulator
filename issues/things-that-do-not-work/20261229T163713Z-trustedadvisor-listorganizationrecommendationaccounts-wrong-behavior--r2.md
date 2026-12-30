Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# The store's four-map census names two of the four operations that take the organization-recommendation ARN as their @httpLabel, omitting both organization sub-resource lists that resolve that very map

_Filed: 2026-12-29T16:37:13Z_
_Operation: ListOrganizationRecommendationAccounts | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state`'s module header introduces the store as "Four maps, each keyed by the identifier its API looks a resource up by" and then enumerates, per map, the operations that address it. The account-level bullet is complete — it names all three operations that take `recommendationIdentifier` as their `@httpLabel`. The organization bullet is not: it names `GetOrganizationRecommendation` and `UpdateOrganizationRecommendationLifecycle` as the operations that "take as their `@httpLabel`" the organization-recommendation ARN, and mentions `ListOrganizationRecommendations` only as a reader of the key order.

Two more operations take that identifier as an `@httpLabel` and resolve it in this exact map: `ListOrganizationRecommendationAccounts` and `ListOrganizationRecommendationResources`. Both answer `ResourceNotFoundException` out of that lookup, so they are precisely the kind of caller the census exists to enumerate. A maintainer reading the census would conclude only two operations address that map, and would miss the two lookups whose 404 and whose member-set derivation depend on it.

## Evidence

The census — services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:17-35:
```
//! Four maps, each keyed by the identifier its API looks a resource up by, so
//! `BTreeMap` iteration order is also the stable pagination order:
…
//! * [`recommendations`](…) —
//!   keyed by recommendation ARN, which is what `GetRecommendation`,
//!   `ListRecommendationResources` and `UpdateRecommendationLifecycle` take as
//!   their `@httpLabel`.
…
//! * [`organization_recommendations`](…) —
//!   keyed by organization-recommendation ARN, which is what
//!   `GetOrganizationRecommendation` and
//!   `UpdateOrganizationRecommendationLifecycle` take as their `@httpLabel`,
//!   and what `ListOrganizationRecommendations` reports in that key order.
```

The two omitted callers, both addressing that map by that `@httpLabel`:
- src/ops/list_organization_recommendation_accounts.rs:291-298:
```
        if !state.organization_recommendations.contains_key(identifier) {
            return Err(
                ListOrganizationRecommendationAccountsErrorModeled::ResourceNotFoundException(
                    missing_resource::<OrganizationRecommendationEntry>(identifier),
```
- src/ops/list_organization_recommendation_resources.rs:273-280:
```
        let Some(entry) = state.organization_recommendations.get(identifier) else {
            return Err(
                ListOrganizationRecommendationResourcesErrorModeled::ResourceNotFoundException(
                    missing_resource::<OrganizationRecommendationEntry>(identifier),
```

The model confirms both carry it as an `@httpLabel`: smithy_query(query="operation", operation="ListOrganizationRecommendationAccounts,ListOrganizationRecommendationResources") returns for each `"organizationRecommendationIdentifier": {"target": "OrganizationRecommendationIdentifier", "httpLabel": true, "required": true, …}` — the same member shape the two operations the census does name carry.

Test coverage: tests/all/organization_recommendation_accounts.rs and tests/all/organization_recommendation_resources.rs exercise both lookups (including their 404), so the code is pinned while the census is not.

## Steps to Reproduce

1. Read services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:28-32 — the organization-recommendation map is said to be addressed as an `@httpLabel` by `GetOrganizationRecommendation` and `UpdateOrganizationRecommendationLifecycle`.
2. Run smithy_query(query="operation", operation="ListOrganizationRecommendationAccounts,ListOrganizationRecommendationResources") and note both declare `organizationRecommendationIdentifier` with `httpLabel: true, required: true`.
3. Grep the crate for `organization_recommendations.` and find the two further lookups at list_organization_recommendation_accounts.rs:291 and list_organization_recommendation_resources.rs:273.
4. Compare with the sibling bullet at state.rs:21-24, which names all three operations that address the account-level map — the same census style, completed there and short by two here.
