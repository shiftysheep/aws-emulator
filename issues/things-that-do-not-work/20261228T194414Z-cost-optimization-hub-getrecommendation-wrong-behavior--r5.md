Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: 55c77899d8bd4010bdd665bdc94c69b945951989

# state.rs's census of how the recommendation catalog is scoped names two view builders, while GetRecommendation is served by a third one the census omits

_Filed: 2026-12-28T19:44:14Z_
_Operation: GetRecommendation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `55c77899d8bd4010bdd665bdc94c69b945951989`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `state.rs` module header is the crate's census of its three stores and of how each is read. Its bullet on the recommendation catalog names GetRecommendation explicitly and then states that the catalog is "narrowed to the accounts a read is SCOPED to by" exactly TWO entry points: `recommendation_view` ("a list read") and `caller_recommendation_view` ("a read that carries no member naming accounts").

GetRecommendation is served by NEITHER. The handler calls a third entry point, `id_lookup_recommendation_view`, which the same file documents as deliberately WIDER than either of the two the census names ("This view is wider than the one a list read of the same caller is scoped to, and it is for an id lookup alone"). GetRecommendation also carries no member naming accounts, so a maintainer applying the census's own classification concludes it is scoped by `caller_recommendation_view` — the calling account alone — when in fact its lookup set is widened to every account of the organization whenever the caller is the recorded management account.

The same bullet's closing sentence ("so both readers see the same rows") counts two readers of the catalog, while four operations read it today: ListRecommendations, GetRecommendation, ListRecommendationSummaries (through `recommendation_view`) and ListEfficiencyMetrics (through `caller_recommendation_view`).

No response changes; the defect is that the crate's one written statement of how the catalog is scoped misdescribes the scoping of the very operation it names, which is exactly the kind of drift the differently-scoped third view was added to make explicit.

## Evidence

The census, `src/state.rs:30-38`:
```
//! * `recommendations` + `recommendation_order` — the recommendation catalog
//!   `ListRecommendations` pages over and `GetRecommendation` looks ids up in,
//!   narrowed to the accounts a read is SCOPED to by
//!   [`ComAmazonawsCostoptimizationhubCostoptimizationhubserviceState::recommendation_view`]
//!   (a list read) and
//!   [`ComAmazonawsCostoptimizationhubCostoptimizationhubserviceState::caller_recommendation_view`]
//!   (a read that carries no member naming accounts).
//!   The catalog is part of the store's initial value, so both readers see the
//!   same rows and neither has to write anything to serve a read.
```

The third, uncensused entry point — `src/state.rs:1412-1434`:
```
    /// The view a read of ONE recommendation resolves its id over: every
    /// recommendation this caller CAN select, in catalog order, whichever
    /// account owns it, under the caller's effective savings estimation mode.
    ///
    /// This view is wider than the one a list read of the same caller is scoped
    /// to, and it is for an id lookup alone...
    pub fn id_lookup_recommendation_view(&self, account_id: &str) -> RecommendationView {
        let addressed =
            self.addressed_accounts(account_id, &[], self.is_management_account(account_id));
        self.view_over(account_id, &addressed, None)
    }
```

The handler the census names, calling that third view and not either censused one — `src/ops/get_recommendation.rs:216-218`:
```
        let view = state
            .lock()
            .id_lookup_recommendation_view(crate::state::caller_account_id());
```

The two views the census DOES name, each with its real caller: `src/state.rs:1452-1455` (`caller_recommendation_view`, called by `src/ops/list_efficiency_metrics.rs:329-331`) and `src/state.rs:1503-1518` (`recommendation_view`, called by `src/ops/list_recommendations.rs:217-220` and `src/ops/list_recommendation_summaries.rs:274-277`) — four readers of the catalog against the census's "both readers".

Test coverage of the behaviour the census misdescribes: `tests/all/recommendation_detail_lookup.rs`, `tests/all/recommendation_read_scope_gate.rs` and `tests/all/shared_recommendation_view.rs` pin the wider id-lookup view (the fixed issue "GetRecommendation 404s on ids ListRecommendations just returned to a management account" is why it exists), so only the census sentence is wrong.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/src/state.rs` and read the recommendation-catalog bullet of the module header (lines 30-38): it names GetRecommendation and states the catalog is narrowed by `recommendation_view` and `caller_recommendation_view`.
2. Open `src/ops/get_recommendation.rs:216-218`: the handler calls `id_lookup_recommendation_view`, which the census names nowhere.
3. Read `src/state.rs:1412-1434`: that third view is documented as WIDER than the list view, widened to the whole organization when the caller is the recorded management account — so the census's two-way classification places GetRecommendation under the wrong scope.
4. Count the catalog's readers (`grep -n 'recommendation_view(' src/ops`): four operations read it, against the census's closing "both readers".
