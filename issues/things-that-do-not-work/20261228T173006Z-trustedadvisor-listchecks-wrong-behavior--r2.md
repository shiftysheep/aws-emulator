Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 40178c1d2fef346969c7dd87476015586f77a515

# The crate's one statement of why `en` is the default language cites a constant that lists `de` first

_Filed: 2026-12-28T17:30:06Z_
_Operation: ListChecks | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `40178c1d2fef346969c7dd87476015586f77a515`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::DEFAULT_LANGUAGE` is the crate's single statement of which `RecommendationLanguage` copy of the catalog text a response reports when a request names no language. Its doc gives two reasons for the value `en`, and supports the first one by citing a constant of this same crate: "`en`, the first value `RecommendationLanguage` declares (`RECOMMENDATION_LANGUAGE_VALUES` in `ops::types::shared_types`)".

The cited constant refutes that citation. `RECOMMENDATION_LANGUAGE_VALUES` in `src/ops/types/shared_types.rs` is the enum's value SET in alphabetical order, whose FIRST element is `"de"`, not `"en"` — as is every other `*_VALUES` constant in that generated file (`RECOMMENDATION_STATUS_VALUES` is `["error", "ok", "warning"]` where the model declares `[ok, warning, error]`). So none of those constants carries the model's declaration order at all, and a maintainer who follows the citation to verify the default reads `de` as "the first value `RecommendationLanguage` declares".

The constant's VALUE is right and must not change: the model really does declare `en` first (`RecommendationLanguage.values == ["en", "ja", "zh", "fr", "de", ...]`), and the doc's second reason ("the language AWS answers a request that asks for none in") stands on its own. The defect is that the crate's one home for the rule points at in-crate evidence that contradicts the rule it is offered as evidence for, so the next reader who audits the default against the cited source concludes the default is wrong. The fix is to cite the model's declaration order (or the operation input schema the framework reads the order from) instead of the sorted `*_VALUES` set — every response and every existing test stays byte-identical.

## Evidence

The claim and its in-crate citation — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:548-552`:

```
/// The `RecommendationLanguage` the catalog's text is written in when a request
/// names no language: `en`, the first value `RecommendationLanguage` declares
/// (`RECOMMENDATION_LANGUAGE_VALUES` in `ops::types::shared_types`) and the
/// language AWS answers a request that asks for none in.
pub const DEFAULT_LANGUAGE: &str = "en";
```

The cited constant, whose first value is `de` — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/types/shared_types.rs:76-77`:

```
/// The values `RecommendationLanguage` accepts on the wire.
pub const RECOMMENDATION_LANGUAGE_VALUES: &[&str] = &["de", "en", "es", "fr", "id", "it", "ja", "ko", "pt_BR", "zh", "zh_TW"];
```

That file's constants are sorted sets, not declaration orders — same file, `:92-93`:

```
/// The values `RecommendationStatus` accepts on the wire.
pub const RECOMMENDATION_STATUS_VALUES: &[&str] = &["error", "ok", "warning"];
```

while the crate itself records the model's order for that same enum as `[ok, warning, error]` — `src/service/validation.rs:145-147`: "`ResourceStatus` declares the same values in the same model order as `RecommendationStatus` (`smithy_query(query=\"shape\", shape=\"ResourceStatus\")`: `[ok, warning, error]`)".

The model, which supports the doc's substantive claim and not its citation — `smithy_query(query="shape", shape="RecommendationLanguage")`:

```
"RecommendationLanguage": {"type": "enum", "values": ["en", "ja", "zh", "fr", "de", "ko", "zh_TW", "it", "es", "pt_BR", "id"]}
```

Test coverage that pins the behaviour and must stay unchanged: `tests/all/localized_text.rs:143-203` (`check_text(&router, &format!("?language={DEFAULT_LANGUAGE}"))` vs. the no-language read — "case \"no language\": expected the {DEFAULT_LANGUAGE} copy"), `:419` (`vec![DEFAULT_LANGUAGE, "ja"]`, a catalog entry with partial coverage), and `tests/all/organization_recommendation_read.rs:130-142`, which iterate `RECOMMENDATION_LANGUAGE_VALUES` as a SET and never assert anything about its first element.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs` and read lines 548-552: the doc of `DEFAULT_LANGUAGE` asserts `en` is "the first value `RecommendationLanguage` declares" and points at `RECOMMENDATION_LANGUAGE_VALUES` in `ops::types::shared_types` as the place to check that.
2. Follow the citation to `src/ops/types/shared_types.rs:77` and observe the first element of `RECOMMENDATION_LANGUAGE_VALUES` is `"de"`, not `"en"` — the constant is the value set in alphabetical order.
3. Confirm the file's constants are sorted sets generally: `src/ops/types/shared_types.rs:93` gives `RECOMMENDATION_STATUS_VALUES = ["error", "ok", "warning"]`, while `src/service/validation.rs:145-147` records the model's order for that enum as `[ok, warning, error]`.
4. Run `smithy_query(query="shape", shape="RecommendationLanguage", model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`: the model's declaration order is `["en", "ja", "zh", "fr", "de", ...]`, so `en` IS first in the model and the constant value `"en"` is correct — only the doc's in-crate citation is wrong.
