Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: fd375a270861ac105777fef533f8a553a2122792

# The shared filter predicates' census names two/three readers, while ListRecommendationsForResource selects with all three and says so

_Filed: 2026-12-29T18:30:44Z_
_Operation: ListOrganizationRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `fd375a270861ac105777fef533f8a553a2122792`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate deliberately states each selection rule ONCE and then censuses its readers in the doc above it. Three such predicates live in `crate::state`:

* `RecommendationFilters` — "The filters BOTH recommendation listings cut their rows on" / "The eight are modelled identically on the two operations";
* `ResourceFilters` — "The resource filters BOTH resource lists cut their rows on" / "The three are modelled identically on the two operations";
* `ClassificationFilters` — "The three are modelled under those names on `ListChecks`, `ListRecommendations` and `ListOrganizationRecommendations`".

Each census is stale. `ListRecommendationsForResource` is a FOURTH selector: its handler builds `crate::state::ResourceFilters` and `crate::state::RecommendationFilters` from its own request and applies both to every candidate row — and `RecommendationFilters::keeps` reaches `ClassificationFilters::keeps` for the `pillar` test — so that handler selects with all three predicates. Its own comment says exactly that ("the TWO predicates that state them — the SAME ones every other list of this service selects with"), and the model backs it: `ListRecommendationsForResource` declares `status` (ResourceStatus), `pillar` (RecommendationPillar) and `checkArn`.

The same omission runs through the suites that pin the rules: `tests/all/shared_classification_filters.rs` declares itself cover for "the ONE classification predicate every list of this service that models `pillar` / `awsService` / `source` selects with" and then names only three operations, although `ListRecommendationsForResource` models `pillar` and selects with that very predicate; `tests/all/shared_recommendation_filters.rs` declares cover for "the ONE filter rule BOTH recommendation listings of this service apply".

No response is wrong today — the fourth reader selects correctly, through the shared predicates. The defect is that the crate's one home for each predicate (and the module header above them) is factually wrong about which operations it governs: the census even premises "modelled identically on the two operations", which does not hold for the fourth reader, where the same filter is modelled as `checkArn` rather than `checkIdentifier` (the handler notes the rename itself). A maintainer reasoning from those censuses — or extending the "exhaustive" filter suites — would miss the operation that now shares all three rules.

This is distinct from the already-open census issue about `resource_summary` (the PROJECTION of a stored resource): that one is about which handlers report a row, this one is about which handlers SELECT a row.

## Evidence

Census 1 — the crate's one home for the recommendation-listing predicate, `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1533-1544`:

```
/// The filters BOTH recommendation listings cut their rows on, as one read's
/// request states them: `type`, `status`, `pillar`, `awsService`, `source`,
/// `checkIdentifier` and the two `lastUpdatedAt` bounds, each `None` when the
/// request named it not at all.
///
/// The eight are modelled identically on the two operations and select over
/// members both entry types carry, so the predicate is stated once — by
/// [`Self::keeps`] — and the cursor scope the filters contribute once, by
/// [`Self::scope`], as [`ResourceFilters`] already states the resource lists'.
/// `ListRecommendations` layers its extra ownership test
/// ([`is_foreign_resource`]) on top of this one; it has no organization-level
/// counterpart, because the organization listing is the cross-account view.
```

Census 2 — `state.rs:1276-1285`:

```
/// The resource filters BOTH resource lists cut their rows on, as one read's
/// request states them: `status`, `exclusionStatus` and `regionCode`, each
/// `None` when the request named it not at all.
///
/// The three are modelled identically on the two operations and select over the
/// resource's own stored members, so the predicate is stated once — by
/// [`Self::keeps`] — and the cursor scope the filters contribute once, by
/// [`Self::scope`]. `ListOrganizationRecommendationResources` layers its extra
/// `affectedAccountId` test on top of this one; it has no account-level
/// counterpart, because an account-level list reports one account's resources.
```

Census 3 — `state.rs:1387-1395`:

```
/// The three classification filters the check catalog and BOTH recommendation
/// listings cut their rows on, as one read's request states them: `pillar`,
/// `awsService` and `source`, each `None` when the request named it not at all.
///
/// The three are modelled under those names on `ListChecks`,
/// `ListRecommendations` and `ListOrganizationRecommendations`, over members
/// every one of those entries carries identically, so the predicate is stated
/// once — by [`Self::keeps`] ...
```

The module header repeats both claims — `state.rs:104-110` and `state.rs:120-127`:

```
//! The two levels' READ of one stored [`ResourceEntry`] lives here for the same
//! reason: ... and [`ResourceFilters`]
//! is the `status` / `exclusionStatus` / `regionCode` predicate both reads cut
//! their rows on
...
//! The two levels' LISTING of recommendations lives here for that same reason:
//! [`RecommendationFilters`] is the `type` / `status` / `pillar` / `awsService`
//! / `source` / `checkIdentifier` predicate and the two inclusive
//! `lastUpdatedAt` bounds both listings cut their rows on
```

The omitted reader, which states its own role plainly — `src/ops/list_recommendations_for_resource.rs:260-285`:

```
        // The three filters this read cuts on, and the TWO predicates that
        // state them — the SAME ones every other list of this service selects
        // with: `status` is the flagged resource's own status, the test
        // [`crate::state::ResourceFilters`] states for the resource lists, and
        // `pillar` and `checkArn` are the recommendation's, the membership and
        // equality tests [`crate::state::RecommendationFilters`] states for the
        // recommendation listings.
        let resource_filters = crate::state::ResourceFilters {
            status: input.status.as_deref(),
            ...
        let recommendation_filters = crate::state::RecommendationFilters {
            ...
            pillar: input.pillar.as_deref(),
            ...
            check_identifier: input.check_arn.as_deref(),
```

and it applies both at `src/ops/list_recommendations_for_resource.rs:372-374`:

```
                if !resource_filters.keeps(resource)
                    || !recommendation_filters.keeps(recommendation)
```

`RecommendationFilters::keeps` is what reaches the third predicate — `state.rs:1592-1597`:

```
    pub fn keeps<Entry: RecommendationFilterable>(&self, entry: &Entry) -> bool {
        ...
            && self.classification_filters().keeps(row.classification())
```

The suites that pin the rules carry the same omission — `tests/all/shared_classification_filters.rs:3-8`:

```
//! End-to-end cover for the ONE classification predicate every list of this
//! service that models `pillar` / `awsService` / `source` selects with — the
//! check catalog (`ListChecks`), the account-level recommendation listing
//! (`ListRecommendations`) and the organization-level one
//! (`ListOrganizationRecommendations`) — driven over HTTP ...
```

and `tests/all/shared_recommendation_filters.rs:3-7`:

```
//! End-to-end cover for the ONE filter rule BOTH recommendation listings of this
//! service apply — `ListRecommendations` over the account-level recommendations
//! and `ListOrganizationRecommendations` over the organization-level ones ...
```

The model shows the fourth reader does model those filters — `OPERATIONS.md:101` for `ListRecommendationsForResource`: "`pillar` (RecommendationPillar, ... @httpQuery(pillar)), `status` (ResourceStatus, one of: error | ok | warning, @httpQuery(status)), `checkArn` (string, ... @httpQuery(checkArn))".

Test coverage: the fourth reader's own selection behaviour is exercised by `tests/all/recommendations_for_resource.rs`, so the code is covered and only the census text (and the "exhaustive" headers of `tests/all/shared_classification_filters.rs` / `tests/all/shared_recommendation_filters.rs`) is stale — no response and no existing assertion changes if the census is corrected.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1533-1544`, `:1276-1285` and `:1387-1395` — the crate's one home for each shared filter predicate — and note each enumerates its readers as "BOTH ... listings" / "the two operations" / the three named listings.
2. Read the same claims restated in the module header at `state.rs:104-110` and `state.rs:120-127`.
3. Grep the crate for `ResourceFilters {` and `RecommendationFilters {` and find the construction sites in `src/ops/list_recommendations_for_resource.rs:271` and `:276`, with the application at `:372-374`.
4. Read the comment above them (`src/ops/list_recommendations_for_resource.rs:260-270`): it calls them "the SAME ones every other list of this service selects with" — a reader named in none of the three censuses.
5. Follow `RecommendationFilters::keeps` to `state.rs:1597` and observe it delegates the `pillar` test to `ClassificationFilters::keeps`, so the fourth operation selects with that predicate too.
6. Run `smithy_query(query="operation", operation="ListRecommendationsForResource")` and confirm the input declares `status`, `pillar` and `checkArn`.
7. Read `tests/all/shared_classification_filters.rs:3-8` — "every list of this service that models `pillar` / `awsService` / `source`" — and grep the file for `recommendations-for-resource`: no row.
