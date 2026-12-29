Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 73269aeb957a23ada58a31e2031c6a04e7ccb3d3

# The crate's one home for the `language` rule claims ListRecommendationResources selects a stored text copy, which its own handler and the crate's census of localizable members both deny

_Filed: 2026-12-29T02:27:01Z_
_Operation: ListRecommendationResources | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `73269aeb957a23ada58a31e2031c6a04e7ccb3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::TextCatalog` is the crate's single statement of what the `language` member means and what it does. Its doc asserts that `language` on four named operations "SELECTS which stored copy of the text a response reports", and one of the four it names is `ListRecommendationResources`.

Two other places in the SAME crate state the opposite for that operation:

* the handler's own module doc says `RecommendationResourceSummary` carries no localizable member at all, so dropping `language` is "the faithful answer rather than an accept-and-drop: there is nothing in its output to localize" — and the handler accordingly never passes `input.language` anywhere (`crate::state::resource_summary` takes no `language` argument at all, unlike `recommendation_summary` / `recommendation_detail` / `check_summary`);
* `crate::state::LocalizedText`, declared ten lines above `TextCatalog` in the same file, is the crate's census of "what a localizable response member … is copied from", and it enumerates `CheckSummary$name`/`$description`, `Recommendation$name`/`$description` and `RecommendationSummary$name` — no member of `RecommendationResourceSummary` appears in it, i.e. nothing `ListRecommendationResources` returns is in the census.

So the crate's one home for the rule groups `ListRecommendationResources` with the three operations whose response really does report a selected stored copy, while the crate elsewhere states that this operation has no text to select. No response changes today — the handler's behaviour is the right one — but the next change to the language rule (or to the suite that pins it) is written against a statement that is factually wrong about which operations the rule governs.

This is NOT the already-open issue `20261228T091851Z-trustedadvisor-listrecommendationsforresource-wrong-behavior--r3`: that one is about an OMISSION from the same enumeration (`ListRecommendationsForResource` is not named although the model declares `language` on it). This one is about an incorrect INCLUSION in it, and it survives the fix for that issue — adding the fifth operation to the list leaves `ListRecommendationResources` still asserted to select a stored text copy it has no member to report.

## Evidence

The crate's one statement of the `language` rule, naming `ListRecommendationResources` among the operations where it selects a stored text copy — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:564-572`:

```
/// One catalog entry's text in every language the store holds a copy in.
///
/// `language` on `ListChecks`, `ListRecommendations`, `GetRecommendation` and
/// `ListRecommendationResources` is documented as "the ISO 639-1 code for the
/// language that you want your checks/recommendations to appear in", so it
/// SELECTS which stored copy of the text a response reports — it is not a
/// filter and never changes which entries are reported. A language the entry
/// has no copy in is answered in [`DEFAULT_LANGUAGE`], which every entry holds
/// by construction.
```

The crate's census of localizable response members, ten lines earlier in the same file, which names no member of `RecommendationResourceSummary` — `src/state.rs:554-557`:

```
/// The human-readable text of one catalog entry in ONE language: what a
/// localizable response member (`CheckSummary$name`/`$description`,
/// `Recommendation$name`/`$description`, `RecommendationSummary$name`) is copied
/// from.
```

The handler for that same operation, stating the opposite — `src/ops/list_recommendation_resources.rs:25-31`:

```
//! `language` selects the localized text of a response — and
//! `RecommendationResourceSummary` carries none: every member of it is an
//! identifier, an ARN, a Region code, an enum, a timestamp or the resource's own
//! metadata VALUES (`smithy_query(query="shape",shape="RecommendationResourceSummary")`),
//! none of which is prose this service writes. So this operation reports the
//! same resources whatever `language` asks for, and that is the faithful answer
//! rather than an accept-and-drop: there is nothing in its output to localize.
```

And the code under it never reaches the catalog: the shared projection it reports takes no language at all — `src/state.rs:1210` `pub fn resource_summary(resource: &ResourceEntry) -> RecommendationResourceSummary {` — called at `src/ops/list_recommendation_resources.rs:290` as `crate::state::resource_summary(resource)`, while every operation the census is right about passes one (`src/ops/list_recommendations.rs:291` `input.language.as_deref()`, `src/ops/get_recommendation.rs:301` `input.language.as_deref()`, `src/ops/list_checks.rs:271` `input.language.as_deref()`).

The model confirms the handler and not the census: `smithy_query(query="shape", shape="RecommendationResourceSummary")` lists only `id`, `arn`, `awsResourceId`, `regionCode`, `status`, `metadata`, `lastUpdatedAt`, `exclusionStatus`, `recommendationArn` — no `name` and no `description`.

Test coverage that pins the handler's behaviour and must stay unchanged: `tests/all/localized_text.rs:425` `async fn list_recommendation_resources_reports_the_same_body_in_every_language()`, whose comment at `:428` reads "`RecommendationResourceSummary` carries no prose member, so `language`", and the file header at `:24` "carries no prose member at all, which is why `ListRecommendationResources`".

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs` and read lines 564-572: the `TextCatalog` doc — the crate's one statement of what `language` does — names `ListRecommendationResources` as an operation where `language` "SELECTS which stored copy of the text a response reports".
2. Read lines 554-557 of the same file: the `LocalizedText` doc enumerates every localizable response member of this service and names only `CheckSummary$name`/`$description`, `Recommendation$name`/`$description` and `RecommendationSummary$name` — no member of `RecommendationResourceSummary`.
3. Read `src/ops/list_recommendation_resources.rs:25-31`, where the handler states that `RecommendationResourceSummary` carries no localizable member and that reporting the same body whatever `language` asks for is the faithful answer.
4. Confirm the code agrees with the handler and not with the census: `src/state.rs:1210` declares `resource_summary(resource: &ResourceEntry)` with no `language` parameter, and `src/ops/list_recommendation_resources.rs:290` calls it as `crate::state::resource_summary(resource)` — `input.language` is never read in that handler.
5. Run `smithy_query(query="shape", shape="RecommendationResourceSummary", model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")` and observe that the shape declares no `name` and no `description`, so there is no stored copy for `language` to select.
