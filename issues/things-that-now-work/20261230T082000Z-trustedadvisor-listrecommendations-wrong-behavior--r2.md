Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 78f60af1fed07ab228fc4dab9489bd8dcca90da7

# DEFAULT_PAGE_SIZE is justified against "every page-size range the service models" by a census of three of the seven paginated reads

_Filed: 2026-12-30T08:20:00Z_
_Operation: ListRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `78f60af1fed07ab228fc4dab9489bd8dcca90da7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::DEFAULT_PAGE_SIZE` is the crate's one home for the page size every paginated read of this service uses when a request names no `maxResults` — `ListRecommendations`' handler takes it by passing `input.max_results` straight to `crate::state::paginate`, as the other six do. Its doc justifies the value 100 by quantifying over the whole service ("inside every page-size range the service models") and then supports that quantifier with a parenthetical census of the modelled ranges.

That census covers three of the seven paginated operations and two of the three distinct ranges the model declares. It omits `ListRecommendationsForResource$maxResults`, whose `@range(1, 600)` is the model's third distinct range, and the three organization lists (`@range(1, 200)` each). The crate knows those bounds elsewhere — `tests/all/organization_recommendation_accounts.rs:31` and `tests/all/organization_recommendation_resources.rs:38` each record "`maxResults` is `range 1..200`" for their own read — so the one place that states the rule for all seven is the only place that under-reports it.

No response changes: 100 really is inside every modelled range, so the constant is correct and must not change. The defect is that the evidence offered for a claim about EVERY paginated read of this service is a list of three of them, so a maintainer who audits (or revisits) the default against the cited ranges verifies it against a set that silently excludes four operations, one of which declares a bound the parenthetical never mentions. The fix is to state the census over all seven paginated reads (or over the binding bound alone), leaving every response and every existing test byte-identical.

## Evidence

The claim and its census — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:2010-2016`:

```
/// The page size used when a request names no `maxResults`.
///
/// AWS documents no default for these operations, so this is a choice: 100,
/// which is inside every page-size range the service models (`maxResults` is
/// `1..200` on `ListChecks`/`ListRecommendations` and `1..5000` on
/// `ListRecommendationResources`).
pub const DEFAULT_PAGE_SIZE: usize = 100;
```

The constant is the default for every paginated read, applied in `paginate` — `src/state.rs:2190-2193`:

```
    let limit = max_results
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(DEFAULT_PAGE_SIZE)
        .max(1);
```

This operation's call into it — `src/ops/list_recommendations.rs:300-306`: `let page = crate::state::paginate(&token_key, &scope, matching, input.next_token.as_deref(), input.max_results)`.

The range the census omits — `smithy_query(query="shape", shape="ListRecommendationsForResourceRequest")`:

```
"maxResults": {"target": "Integer", "httpQuery": "maxResults", "range": {"min": 1, "max": 600}, "doc": "<p>The maximum number of results to return per page</p>"}
```

and the three unnamed organization reads, e.g. `smithy_query(query="shape", shape="ListOrganizationRecommendationAccountsRequest")`: `"maxResults": {… "range": {"min": 1, "max": 200}}` (same for `ListOrganizationRecommendationsRequest` and `ListOrganizationRecommendationResourcesRequest`).

The crate's own per-operation record of the bounds the census leaves out — `tests/all/organization_recommendation_accounts.rs:31`: "`maxResults` is `range 1..200`, `nextToken` is `length 4..10000`," and `tests/all/organization_recommendation_resources.rs:38`, identically.

Test coverage that pins paging behaviour and stays unchanged: `tests/all/recommendation_loop.rs:341-367` and `tests/all/organization_recommendation_resources.rs:1006-1018` ("Each published bound of `maxResults` is itself accepted") drive explicit page sizes; reads that name no `maxResults` (e.g. `tests/all/organization_prioritized_only.rs:96-109`) take the default.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs` and read lines 2010-2016: `DEFAULT_PAGE_SIZE` is justified as "inside every page-size range the service models" and cites `1..200` on `ListChecks`/`ListRecommendations` and `1..5000` on `ListRecommendationResources`.
2. Count the paginated reads that take this default: `grep -n 'crate::state::paginate' src/ops/*.rs` returns seven handlers (checks, recommendations, organization recommendations, both resource lists, the accounts list and recommendations-for-resource) — four of them are absent from the census.
3. Run `smithy_query(query="shape", shape="ListRecommendationsForResourceRequest,ListOrganizationRecommendationAccountsRequest", model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`: `maxResults` is `@range(1, 600)` on the first — a third distinct range the parenthetical never names — and `@range(1, 200)` on the second.
4. Confirm the crate records those bounds elsewhere: `tests/all/organization_recommendation_accounts.rs:31` and `tests/all/organization_recommendation_resources.rs:38` both state "`maxResults` is `range 1..200`" for their own read.
5. Observe the value 100 stays correct under every one of those ranges, so only the census that supports it needs to cover the reads it quantifies over.
