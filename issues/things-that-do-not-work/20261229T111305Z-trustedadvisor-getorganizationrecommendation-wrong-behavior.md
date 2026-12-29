Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: a271e819d880b3446974de4f12859659785ae853

# The crate's census of localizable response members omits the three organization-level prose members its own entry doc and code say are copied from the catalog

_Filed: 2026-12-29T11:13:05Z_
_Operation: GetOrganizationRecommendation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a271e819d880b3446974de4f12859659785ae853`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::LocalizedText` is the crate's single statement of WHICH response members of this service carry catalog prose — "what a localizable response member ... is copied from". Its enumeration names five members, all account-level or catalog-level: `CheckSummary$name`/`$description`, `Recommendation$name`/`$description` and `RecommendationSummary$name`.

The organization surface reports three more members out of exactly that struct, and the crate says so twelve lines further down and again in the code:

* `OrganizationRecommendation$name` and `$description` (both `@required`) are reported by `GetOrganizationRecommendation`, which calls the shared projections `crate::state::recommendation_summary(entry, …, None)` and `crate::state::recommendation_detail(entry, None)` — and those read `reported.text.text(language).name` / `.description`, i.e. a `LocalizedText` off the entry's `TextCatalog`;
* `OrganizationRecommendationSummary$name` (`@required`) is reported the same way by `ListOrganizationRecommendations`.

So the one place that is supposed to account for every response member fed by the localized catalog accounts for five of eight, and the three it omits are the whole organization surface. The crate's own `OrganizationRecommendationEntry::text` doc contradicts the census directly: it says those operations report that `name`/`description` (in the default-language copy, since they model no `language`).

No response is wrong today — the organization operations model no `language` and the default copy is the right one — but the crate's one home for which members the localization rule governs is factually incomplete, and the suite that pins the rule carries the same hole: `tests/all/localized_text.rs` declares its rows span "every operation whose output carries localizable text", derives the member list from `CheckSummary,Recommendation,RecommendationSummary,RecommendationResourceSummary` only, and has no organization row at all — its `the_requested_language_selects_the_same_copy_on_every_operation_that_reports_text` test never calls `GetOrganizationRecommendation` or `ListOrganizationRecommendations`. The next change to the catalog or to the projections is therefore written and tested against a census that does not know the organization views read from it.

This is NOT either open `language` issue: `20261228T091851Z-…-listrecommendationsforresource-wrong-behavior--r3` and `20261229T022701Z-…-listrecommendationresources-wrong-behavior` are both about the OPERATION list in the `TextCatalog` doc (an omission and an incorrect inclusion of operations that model the `language` member). This one is about the MEMBER census in the `LocalizedText` doc ten lines above it, and it survives either fix: the operations named there model no `language` at all, yet their shapes carry catalog prose.

## Evidence

The crate's one census of localizable response members — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:554-557`:

```
/// The human-readable text of one catalog entry in ONE language: what a
/// localizable response member (`CheckSummary$name`/`$description`,
/// `Recommendation$name`/`$description`, `RecommendationSummary$name`) is copied
/// from.
```

The same crate, twelve lines later, stating that the organization operations report that same text — `src/state.rs:705-708`:

```
    /// This recommendation's `name`/`description` — the text of the check that
    /// produced it. `GetOrganizationRecommendation` models no `language`, so
    /// the organization operations report the [`DEFAULT_LANGUAGE`] copy.
    pub text: TextCatalog,
```

The code agrees with the entry doc and not with the census. `src/state.rs:1118` (inside `recommendation_summary`, the projection ALL FOUR recommendation views report):

```
        name: reported.text.text(language).name.clone(),
```

`src/state.rs:1161` (inside `recommendation_detail`, the second half both FULL recommendation shapes add):

```
        description: reported.text.text(language).description.clone(),
```

Both are called for the organization shapes — `src/ops/get_organization_recommendation.rs:128-133`:

```
    } = crate::state::recommendation_summary(
        entry,
        resources_aggregates,
        pillar_specific_aggregates,
        None,
    );
```

and `src/ops/get_organization_recommendation.rs:142` `= crate::state::recommendation_detail(entry, None);`, whose `name` and `description` are placed into `OrganizationRecommendation` at `src/ops/get_organization_recommendation.rs:152` and `:158`; `src/ops/list_organization_recommendations.rs:158-163` makes the same `recommendation_summary(entry, …, None)` call for `OrganizationRecommendationSummary$name` (`:172`).

The model confirms those members exist and are prose — `smithy_query(query="shape", shape="OrganizationRecommendation,OrganizationRecommendationSummary")`:

```
"name": {"target": "String", "required": true, "doc": "<p>The name of the AWS Trusted Advisor Recommendation</p>"}
"description": {"target": "String", "required": true, "doc": "<p>A description for AWS Trusted Advisor recommendations</p>"}
```

(`name` on both shapes, `description` on `OrganizationRecommendation`.)

Test coverage carries the same hole — `tests/all/localized_text.rs:11-25`:

```
//! So the rows below span the WHOLE class the rule covers rather than one
//! language: every value of `RecommendationLanguage`, every seeded catalog
//! entry, and every operation whose output carries localizable text.
...
//! (`smithy_query(query="shape",shape="CheckSummary,Recommendation,RecommendationSummary,RecommendationResourceSummary")`):
//! `CheckSummary$name`/`$description`, `Recommendation$name`/`$description` and
//! `RecommendationSummary$name` are prose;
```

and `tests/all/localized_text.rs:208` `async fn the_requested_language_selects_the_same_copy_on_every_operation_that_reports_text()` — a grep of that file for `organization` returns nothing, so neither `GetOrganizationRecommendation` nor `ListOrganizationRecommendations` is exercised by the suite that declares itself exhaustive over the rule.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:554-557`: the `LocalizedText` doc — the crate's one statement of which response members are copied from the localized catalog — names `CheckSummary$name`/`$description`, `Recommendation$name`/`$description` and `RecommendationSummary$name`, and no organization-level member.
2. Read `src/state.rs:705-708`: the `OrganizationRecommendationEntry::text` doc states that the organization operations report this recommendation's `name`/`description` from that same `TextCatalog` (in the `DEFAULT_LANGUAGE` copy).
3. Follow the code: `src/ops/get_organization_recommendation.rs:128-133` calls `crate::state::recommendation_summary(entry, …, None)` and `:142` calls `crate::state::recommendation_detail(entry, None)`; those read `reported.text.text(language).name` (`src/state.rs:1118`) and `.description` (`src/state.rs:1161`) — i.e. a `LocalizedText` — and the values land in `OrganizationRecommendation$name`/`$description`. `src/ops/list_organization_recommendations.rs:158-163` does the same for `OrganizationRecommendationSummary$name`.
4. Run `smithy_query(query="shape", shape="OrganizationRecommendation,OrganizationRecommendationSummary", model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")` and confirm `name` (both shapes) and `description` (`OrganizationRecommendation`) are `@required` prose members.
5. Read `tests/all/localized_text.rs:11-25` ("every operation whose output carries localizable text", member list taken from `CheckSummary,Recommendation,RecommendationSummary,RecommendationResourceSummary`) and grep the file for `organization`: no organization operation appears in the suite that pins the rule.
