Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.costandusagereportservice#AWSOrigamiServiceGatewayService
Issue-Commit: 488befaace611a348258a16146d242b89bd3b08d

# The "read the Message member under either spelling" rule is written out five times across this crate's suites

_Filed: 2026-12-23T12:46:40Z_
_Operation: ModifyReportDefinition | Class: maintainability_

> _Note: this issue was identified against the code base at commit `488befaace611a348258a16146d242b89bd3b08d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's test target already centralises the shared wire helpers in `tests/all/report_definition_lifecycle.rs`, which marks them `pub(crate)` for exactly that reason, and exports the error-code reader (`error_code`) from there. Its sibling — the rule for reading the refusal's `Message` member, which has to look the member up under BOTH the modelled spelling `Message` and the lowercase `message` the JSON protocols render — is NOT exported from there, so five separate suites each wrote the same three-line branch out again. All five implement one rule: try `"Message"`, then `"message"`, take whichever is present. They have already drifted in return type (two answer `String` with a `""` default, three answer `Option<&Value>`) and in doc wording, which is exactly the drift a single `pub(crate)` helper beside `error_code` prevents. The suites that carry the copies are the ones pinning this operation's refusal texts: `refusal_message_text.rs` (the update path's not-found message, `crate::state::report_to_update_not_found`) and `held_report_name_refusal.rs` (the rename-collision refusal). Collapsing the five copies into one `pub(crate) fn` in `report_definition_lifecycle.rs` — the module the crate already designates for shared suite helpers — changes no response and no assertion: every suite keeps reading the same member from the same body.

## Evidence

The crate states the convention it is breaking, in `tests/all/report_definition_lifecycle.rs:31-32`:
```
/// `pub(crate)` so the sibling suites of this test target (see `tests/all.rs`) drive the
/// service through the same wire harness instead of each rebuilding one.
```
and exports one half of the pair from there, `tests/all/report_definition_lifecycle.rs:171-174`:
```
/// The wire error code (`__type`) of an error response.
pub(crate) fn error_code(body: &Value) -> &str {
    body["__type"].as_str().unwrap_or("<no __type>")
}
```
The other half is copied five times. `tests/all/refusal_message_text.rs:37-46` (which imports `error_code` from the shared module on line 31):
```
/// The `message` member of an error body, under either spelling: the model names the
/// member `Message`, and the JSON protocols render an error message member lowercase.
fn error_message(body: &Value) -> String {
    ["Message", "message"]
        .into_iter()
        .find_map(|key| body.get(key))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}
```
`tests/all/tag_limit_refusal.rs:31-40` — byte-for-byte the same function and the same doc sentence.
`tests/all/held_report_name_refusal.rs:38-45` (also imports `error_code` on line 32), a drifted variant:
```
/// The `Message` member of an error body, under either spelling: the model names the
/// member `Message`, and the JSON protocols render an error message member lowercase.
/// Either one present means the service sent a message, so both are looked up.
fn error_message(body: &Value) -> Option<&Value> {
    ["Message", "message"]
        .into_iter()
        .find_map(|key| body.get(key))
}
```
`tests/all/refusal_envelope.rs:35-44` — the same `Option<&Value>` variant again (and it too imports `error_code` on line 29).
`tests/all/parquet_preference_refusal_is_one_rule.rs:127-133` — the same rule inlined into that suite's own harness:
```
// The model names the member `Message`; the JSON protocols also render it lowercase.
let message = ["Message", "message"]
    .into_iter()
    .find_map(|key| parsed.get(key))
    .and_then(Value::as_str)
    .unwrap_or_default()
    .to_string();
```
Test coverage that pins the behaviour these copies read, and that must stay unchanged: `refusal_message_text.rs` (the `ModifyReportDefinition` not-found message and the boundary-constraint envelope), `held_report_name_refusal.rs` (the rename-collision refusal carries no message), `refusal_envelope.rs` (which refusals carry no message at all), `tag_limit_refusal.rs::the_create_path_refuses_tags_past_the_per_report_limit`, and `parquet_preference_refusal_is_one_rule.rs::the_create_and_the_update_path_answer_one_parquet_preference_rule`.

## Steps to Reproduce

1. grep -rn '\"Message\", \"message\"' services/service-com-amazonaws-costandusagereportservice-awsorigamiservicegatewayservice/tests — five hits, in tag_limit_refusal.rs:34, held_report_name_refusal.rs:42, parquet_preference_refusal_is_one_rule.rs:128, refusal_message_text.rs:40 and refusal_envelope.rs:41
2. Read tests/all/report_definition_lifecycle.rs:31-32 and :171-174: the module is the crate's designated home for shared suite helpers and already exports `error_code` from there, but no `error_message`
3. Compare refusal_message_text.rs:39-46 with tag_limit_refusal.rs:33-40 (identical) and with held_report_name_refusal.rs:41-45 / refusal_envelope.rs:40-44 (already drifted to a different return type), confirming five copies of one rule that can drift further
