Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: a0fdc479953f2b6d341c73eebb74c85f99153116

# The crate's one home for the `language` rule enumerates four of the five operations that model the member, omitting ListRecommendationsForResource

_Filed: 2026-12-28T09:18:51Z_
_Operation: ListRecommendationsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a0fdc479953f2b6d341c73eebb74c85f99153116`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::TextCatalog` is the crate's single statement of what the `language` member means and where it applies: its doc enumerates the operations the member is modelled on and derives the "selects a stored copy, never filters" rule from that enumeration. The enumeration names FOUR operations — `ListChecks`, `ListRecommendations`, `GetRecommendation` and `ListRecommendationResources` — but the model declares `language` on FIVE: `ListRecommendationsForResource` carries `language` as an `@httpQuery` member too, and its own handler module doc says so explicitly and states the same rule for it.

So the one place in the crate that is supposed to account for every surface of the `language` member accounts for only four of the five, and a maintainer reading `TextCatalog` would conclude that `ListRecommendationsForResource` does not model `language` at all. The same omission runs through the suite that pins the rule: `tests/all/localized_text.rs` claims its rows span "every operation whose output carries localizable text", lists the member source as `CheckSummary,Recommendation,RecommendationSummary,RecommendationResourceSummary`, and its closing test pins "the same body in every language" for `ListRecommendationResources` only — `ListRecommendationsForResource`, whose handler makes the identical claim about its own output, appears nowhere in it (the rule for it is exercised only incidentally, in `tests/all/recommendations_for_resource.rs:589`).

No response changes today: `RecommendationForResourceSummary` really does carry no prose member, so dropping `language` is the right answer for that operation. The defect is that the crate's one home for the member's rule is factually wrong about which operations it governs, so the next change to the rule (or to that suite's coverage) can silently miss the fifth operation.

## Evidence

The crate's census, naming four operations — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:564-570`:

```
/// One catalog entry's text in every language the store holds a copy in.
///
/// `language` on `ListChecks`, `ListRecommendations`, `GetRecommendation` and
/// `ListRecommendationResources` is documented as "the ISO 639-1 code for the
/// language that you want your checks/recommendations to appear in", so it
/// SELECTS which stored copy of the text a response reports — it is not a
/// filter and never changes which entries are reported.
```

The fifth operation, which the same crate documents as modelling the member — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/list_recommendations_for_resource.rs:37-43`:

```
//! `language` selects the localized text of a response, and
//! `RecommendationForResourceSummary` carries none: every member of it is an
//! ARN, an enum, a timestamp or the resource's own metadata VALUES
//! (`smithy_query(query="shape",shape="RecommendationForResourceSummary")`), so
//! this operation reports the same rows whatever `language` asks for — the
//! faithful answer rather than an accept-and-drop, since there is nothing in
//! its output to localize.
```

The model agrees with the handler and not with the census — `smithy_query(query="operation", operation="ListRecommendationsForResource")` input members include:

```
"language": {"target": "RecommendationLanguage", "httpQuery": "language", "type": "enum"}
```

and `services/service-com-amazonaws-trustedadvisor-trustedadvisor/OPERATIONS.md:101` lists for `ListRecommendationsForResource`: "`language` (RecommendationLanguage, one of: de | en | es | fr | id | it | ja | ko | pt_BR | zh | zh_TW, @httpQuery(language))".

The suite that pins the rule carries the same omission — `tests/all/localized_text.rs:11-25`:

```
//! So the rows below span the WHOLE class the rule covers rather than one
//! language: every value of `RecommendationLanguage`, every seeded catalog
//! entry, and every operation whose output carries localizable text.
...
//! (`smithy_query(query="shape",shape="CheckSummary,Recommendation,RecommendationSummary,RecommendationResourceSummary")`):
...
//! carries no prose member at all, which is why `ListRecommendationResources`
//! reports the same body whatever `language` asks for — pinned in the last test.
```

and its last test is `list_recommendation_resources_reports_the_same_body_in_every_language` (`tests/all/localized_text.rs:424-457`) — there is no `ListRecommendationsForResource` row in that file.

Test coverage: the `language` rule for this operation is touched only by two query strings in `tests/all/recommendations_for_resource.rs:589-595` ("`language` selects localized text, of which this output has none"), not by the suite that declares itself exhaustive over the rule.

## Steps to Reproduce

1. Run `smithy_query(query="operation", operation="ListRecommendationsForResource")` against `services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json` and observe the input member `language` (`@httpQuery(language)`, target `RecommendationLanguage`).
2. Read `src/state.rs:564-570`: the `TextCatalog` doc — the crate's one statement of what `language` means — enumerates `ListChecks`, `ListRecommendations`, `GetRecommendation` and `ListRecommendationResources`, and does not name `ListRecommendationsForResource`.
3. Read `src/ops/list_recommendations_for_resource.rs:37-43`, where the handler itself documents `language` for this operation and states the same "reports the same rows whatever `language` asks for" rule.
4. Read `tests/all/localized_text.rs:11-13` ("every operation whose output carries localizable text") and its closing test at line 424, which pins that rule for `ListRecommendationResources` only; grep the file for `recommendations-for-resource` and find no row.
