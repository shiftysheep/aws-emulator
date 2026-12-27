Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 96980005fef81e9ae4c7547c02ae399e594aef49

# An enum's value set is read from two generated sources in this crate, and state.rs documents the sorted one as the model's declaration order

_Filed: 2026-12-22T05:05:14Z_
_Operation: GetAccountActivity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `96980005fef81e9ae4c7547c02ae399e594aef49`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states, as rule 8 of its refusal wording, that an enumerated type's value set must be read from ONE place: "where the member's value set is not already in the handler's hands it is read off the same schemas the walk checks against ([`declared_enum_values`]), so one enum is never listed from two readings of the model" (src/service/validation.rs:50-52).

Two readings nevertheless exist side by side in this crate and they DISAGREE about the order:

* the generated `ops::types::*_VALUES` constants, which are emitted in ALPHABETICAL order (`src/ops/types/shared_types.rs:59-83`), and which three handler paths hand straight to the clause writer — `crate::state::language_code_refusal` (src/state.rs:1118-1120, reached by both activity readers), `UpgradeAccountPlan` (src/ops/upgrade_account_plan.rs:201-205) and `ListAccountActivities` (src/ops/list_account_activities.rs:186-190);
* the generated member SCHEMAS' `EnumTrait::values`, which carry the model's DECLARATION order and are what the framework's own walk and `crate::service::validation::declared_enum_values` read (src/service/validation.rs:671-693, used by `GetFreeTierUsage`'s `check_dimension`, src/ops/get_free_tier_usage.rs:547-551 and 568-571).

On top of that, `src/state.rs:948-954` asserts that the FIRST of those two is the second: it says the order a value set "reaches the refusal in is the order the MODEL declares that enum's members in" and then quotes `en-US, en-GB, id-ID, de-DE, ...`, while the constant that actually reaches the refusal is `de-DE, en-GB, en-US, ...`. The test tree repeats the same false premise for the two enums this service publishes no order for: `tests/all/enum_value_set_wording.rs:351-353` calls `MATCH_OPTION_VALUES` and `DIMENSION_VALUES` "listed as declared" (they are sorted), while `tests/all/enum_value_set_wording.rs:416-429` writes the SAME `Dimension` set out again in model order and documents that order as "the order the schemas carry and so the order a clause lists it in".

No response differs today, and that is accidental rather than designed: every enum reached through a `*_VALUES` constant (LanguageCode, ActivityStatus, AccountPlanType) happens to be in `PUBLISHED_ENUM_VALUE_SETS`, and `stated_enum_value_set` matches a published order by SET MEMBERSHIP, never by position (src/state.rs:1005-1021), so it discards whichever order it was handed. The two enums that have no published order — `Dimension` and `MatchOption` — are the two the handler reads off the schemas, so their clause lists the declaration order. The moment a handler passes `DIMENSION_VALUES`/`MATCH_OPTION_VALUES` (as `state::listed_enum_value_set` already would, src/state.rs:1033-1036), or an enum loses its published order, the two readings of one model produce two different sentences for one violation — exactly the drift rule 8 exists to prevent.

The fix is to resolve the value set in one place (route the three handler-side checks through `declared_enum_values`, as `check_dimension` already does) and to correct the `state.rs` sentence that calls the sorted constant the model's declaration order. Every response and every existing test stays as it is: `stated_enum_value_set` normalises the three published sets by membership, so the clause bytes are unchanged whichever of the two readings is handed in.

## Evidence

The rule the crate states once, services/service-com-amazonaws-freetier-awsfreetierservice/src/service/validation.rs:50-52:
```
//!    one above; where the member's value set is not already in the handler's hands it is
//!    read off the same schemas the walk checks against ([`declared_enum_values`]), so one
//!    enum is never listed from two readings of the model.
```

Reading #1 — the generated constants, SORTED, src/ops/types/shared_types.rs:75-83:
```
pub const DIMENSION_VALUES: &[&str] = &["DESCRIPTION", "FREE_TIER_TYPE", "OPERATION", "REGION", "SERVICE", "USAGE_PERCENTAGE", "USAGE_TYPE"];
pub const LANGUAGE_CODE_VALUES: &[&str] = &["de-DE", "en-GB", "en-US", "es-ES", "fr-FR", "id-ID", "it-IT", "ja-JP", "ko-KR", "pt-PT", "tr-TR", "zh-CN", "zh-TW"];
pub const MATCH_OPTION_VALUES: &[&str] = &["CONTAINS", "ENDS_WITH", "EQUALS", "GREATER_THAN_OR_EQUAL", "STARTS_WITH"];
```
handed straight to the clause writer, src/state.rs:1118-1120:
```
pub fn language_code_refusal(language_code: Option<&str>) -> Option<String> {
    enum_value_refusal(LANGUAGE_CODE_MEMBER, language_code?, LANGUAGE_CODE_VALUES)
}
```
called by this operation's handler, src/ops/get_account_activity.rs:200-203:
```
        let language_code = input.language_code.as_deref();
        if let Some(message) = crate::state::language_code_refusal(language_code) {
            return Err(refusal(message));
        }
```
and, for the other two enums, src/ops/upgrade_account_plan.rs:201-205 (`ACCOUNT_PLAN_TYPE_VALUES`) and src/ops/list_account_activities.rs:186-190 (`ACTIVITY_STATUS_VALUES`).

Reading #2 — the schemas' own `EnumTrait`, in DECLARATION order, src/service/validation.rs:671-683:
```
pub(crate) fn declared_enum_values(member_path: &str) -> Option<&'static [&'static str]> {
...
        let Some(values) = traits
            .get(&EnumTrait::TRAIT_ID)
            .and_then(|found| found.as_any().downcast_ref::<EnumTrait>())
            .map(|declared| declared.values)
```
used by src/ops/get_free_tier_usage.rs:547-551:
```
    if let Some(message) = crate::service::validation::declared_enum_values(&key_member)
        .and_then(|declared| crate::state::enum_value_refusal(&key_member, key, declared))
```

The doc that says the two are the same, src/state.rs:948-954:
```
/// A refusal of a value outside an enumerated type names the values that type
/// admits, and the order it names them in is the SERVICE's: the order a value
/// set reaches the refusal in is the order the MODEL declares that enum's
/// members in (`en-US, en-GB, id-ID, de-DE, es-ES, fr-FR, ja-JP, it-IT, pt-PT,
/// ko-KR, zh-CN, zh-TW, tr-TR` —
/// `smithy_query(query="shape",shape="LanguageCode")`), while the service lists
/// the same set in this one.
```
`smithy_query(query="shape",shape="LanguageCode")` does report `["en-US","en-GB","id-ID","de-DE","es-ES","fr-FR","ja-JP","it-IT","pt-PT","ko-KR","zh-CN","zh-TW","tr-TR"]` — which is not the order of `LANGUAGE_CODE_VALUES` quoted above.

The same premise, twice and contradictorily, in the suites — tests/all/enum_value_set_wording.rs:351-353:
```
    // (the enumerated type, the values the model declares, the order a sentence
    // lists them in) — `MATCH_OPTION_VALUES` and `DIMENSION_VALUES` are listed as
    // declared because this service has shown no other order for them.
```
against tests/all/enum_value_set_wording.rs:416-429, which writes the SAME set out in a different order and calls THAT the declared one:
```
/// `Dimension`'s value set in the order the model declares its members in
/// (`smithy_query(query="shape",shape="Dimension")`), which is the order the
/// schemas carry and so the order a clause lists it in: this service publishes
/// no other order for it.
const DECLARED_DIMENSIONS: [&str; 7] = [
    "SERVICE",
    "OPERATION",
    "USAGE_TYPE",
...
```

Why nothing breaks today, src/state.rs:1005-1021 — the lookup discards the order it is handed and matches on membership alone:
```
pub fn stated_enum_value_set(values: &[String]) -> Vec<String> {
    match published_enum_value_set(values) {
        Some(published) => published.iter().map(|value| (*value).to_string()).collect(),
        None => values.to_vec(),
    }
}
...
        published.len() == values.len()
            && published
                .iter()
                .all(|value| values.iter().any(|presented| presented == value))
```

Test coverage that must keep its current outcomes: tests/all/enum_value_set_wording.rs `a_value_outside_an_enumerated_type_is_refused_in_one_wording`, `a_list_element_outside_its_enumerated_type_is_refused_in_one_wording`, `a_filter_dimension_outside_its_enumerated_type_is_refused_in_one_wording`, `every_listing_of_a_value_set_resolves_one_order`; tests/all/activity_plane_refusals.rs `an_enum_value_set_is_stated_in_the_order_the_service_states_it`; tests/all/paid_plan_vetting.rs `an_account_plan_type_outside_the_enum_names_the_published_value_set`; tests/all/validation_message_rules.rs `one_resolution_of_a_member_name_answers_every_fact_a_clause_states`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/service/validation.rs:50-52 — rule 8 requires one enum to be read from ONE source, "so one enum is never listed from two readings of the model".
2. Read src/ops/types/shared_types.rs:59-83 — the generated `*_VALUES` constants are in alphabetical order (`LANGUAGE_CODE_VALUES` starts `de-DE, en-GB, en-US`).
3. Read src/state.rs:948-954 — it asserts that the order reaching a refusal is the model's declaration order and quotes `en-US, en-GB, id-ID, de-DE, ...`, which is not the order of the constant src/state.rs:1118-1120 actually hands over.
4. Read src/ops/get_account_activity.rs:200-203, src/ops/upgrade_account_plan.rs:201-205 and src/ops/list_account_activities.rs:186-190 — three handler paths pass the sorted constants; then read src/ops/get_free_tier_usage.rs:547-551 and 568-571 — the fourth path reads the same kind of set off the schemas (src/service/validation.rs:671-693), which carry the declaration order.
5. Confirm the two orders really do coexist for ONE set: tests/all/enum_value_set_wording.rs:351-353 calls `DIMENSION_VALUES` (sorted) "listed as declared", while tests/all/enum_value_set_wording.rs:416-429 writes the same seven values out in model order and documents that order as "the order the schemas carry and so the order a clause lists it in".
6. Observe why no response differs yet: src/state.rs:1005-1021 matches a published order by set membership, never by position, and every enum reached through a `*_VALUES` constant is in `PUBLISHED_ENUM_VALUE_SETS` (src/state.rs:988-992), so whichever order is handed in is thrown away — leaving the second reading live but unobservable.
7. Resolve the value set in one place (route the three handler checks through `declared_enum_values`) and correct the src/state.rs:948-954 sentence; re-run tests/all/enum_value_set_wording.rs, tests/all/activity_plane_refusals.rs, tests/all/paid_plan_vetting.rs and tests/all/validation_message_rules.rs — every response and every assertion is unchanged.
