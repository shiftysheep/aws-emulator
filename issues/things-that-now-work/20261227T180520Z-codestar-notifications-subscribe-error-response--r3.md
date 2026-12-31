Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: b7f3a26ea776e82cc31835396fce1d6ff489b028

# The unsupported-target-type refusal copies the submitted TargetType verbatim, skipping the crate's echo ceiling for a member with no @length

_Filed: 2026-12-27T18:05:20Z_
_Operation: Subscribe | Class: error-response_

> _Note: this issue was identified against the code base at commit `b7f3a26ea776e82cc31835396fce1d6ff489b028`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Same defect class as the `NextToken` echo above, at the other handler-stated refusal that quotes a caller-supplied, length-unconstrained value.

`crate::state::unsupported_target_type` interpolates the submitted `TargetType` straight into its message. `Target$TargetType` targets the `TargetType` shape, which carries only `@pattern("^[A-Za-z]+$")` and NO `@length`, so the framework's constraint walk admits a value of any size made of letters — and `target_types_violation` then reflects the whole of it into the `ValidationException` body of `Subscribe`, `CreateNotificationRule` and `UpdateNotificationRule`.

`crate::service::validation::pattern_refusal` — the crate's other handler-stated refusal of a submitted value — passes its value through `::service_common::validation::quoted_echo` and documents that helper as "the one ceiling a clause of this tree quotes a submitted value under, so no request can draw a longer message through a handler than through the walk". `unsupported_target_type` is a path that skips a helper the crate already has and already calls, not a new feature.

## Evidence

The path that skips the helper, `src/state.rs:750-757`:
```
pub fn unsupported_target_type(target_type: &str) -> String {
    format!(
        "The notification rule cannot be created or modified because the following target \
         type is not valid: {target_type}. Valid target types are {}. For more \
         information, see the AWS CodeStar Notifications API Reference.",
        SUPPORTED_TARGET_TYPES.join(", ")
    )
}
```
reached unmeasured from `src/state.rs:769-776`:
```
pub fn target_types_violation(targets: &[crate::ops::types::Target]) -> Option<String> {
    let unpublished = targets
        .iter()
        .filter_map(|target| target.target_type.as_deref())
        .filter(|target_type| !target_type.is_empty())
        .find(|target_type| !target_type_is_supported(target_type))?;
    Some(unsupported_target_type(unpublished))
}
```
and worded by the handler at `src/ops/subscribe.rs:198-200`:
```
        if let Some(reason) = st::target_types_violation(target_list) {
            return Err(invalid(reason));
        }
```
(the same call stands at `src/ops/create_notification_rule.rs:244-246` and `src/ops/update_notification_rule.rs:209-211`).

The rule the sibling refusal applies, `src/service/validation.rs:153-162`:
```
/// What the clause QUOTES is held to the one ceiling a clause of this tree quotes a
/// submitted value under ([`::service_common::validation::quoted_echo`]), so
/// no request can draw a longer message through a handler than through the walk
...
        value: Some(::service_common::validation::quoted_echo(value).into_owned()),
```

Why nothing upstream bounds the value — `smithy_query(query="shape",shape="TargetType")`:
```
"TargetType": {"shape_id": "com.amazonaws.codestarnotifications#TargetType", "type": "string", "pattern": "^[A-Za-z]+$"}
```
(a `@pattern` and no `@length`, unlike `Target$TargetAddress`, which carries `length {min:1,max:320}`).

Test coverage: every unpublished type the suites submit is a short word — `tests/all/create_rule_input_validation.rs:563-575` (`UNPUBLISHED_TARGET_TYPES`: `"Banana"`, `"sns"`, `"AWSCHATBOTSLACK"`, `"awschatbotmicrosoftteams"`, `"AWSChatbot"`, `"SNSTopic"`, `"AWSChatbotTeams"`, `"Email"`) asserted against `unpublished_target_type(...)` at `tests/all/create_rule_input_validation.rs:595-602` — so routing the text through `quoted_echo` leaves every existing assertion unchanged.

## Steps to Reproduce

1. Create a notification rule so there is an ARN to subscribe against.
2. POST /subscribe with `{"Arn": "<that arn>", "Target": {"TargetType": "<100_000 letters>", "TargetAddress": "arn:aws:sns:us-east-1:123456789012:topic"}}`. The value satisfies `^[A-Za-z]+$`, so the constraint walk admits it; `target_types_violation` (`src/state.rs:774`) then refuses it and the 400 `ValidationException` message contains all 100_000 characters.
3. Repeat the same `Targets` entry on /createNotificationRule and /updateNotificationRule — both reach the same `unsupported_target_type` and echo the whole value.
4. For contrast, submit a 100_000-character `Arn` that is not an ARN to the same operation: `validation::pattern_refusal` (`src/service/validation.rs:162`) quotes only a bounded prefix plus the byte count.
5. Compare: two request-controlled members with no `@length` are refused by the same handler, one capped and one not.
