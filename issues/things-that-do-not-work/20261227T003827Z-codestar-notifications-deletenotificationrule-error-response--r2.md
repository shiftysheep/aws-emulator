Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 8ea09e8b01f5c1298b423be34f176852d7a4a917

# The 403 and 404 texts copy the submitted Arn verbatim, skipping the echo ceiling the sibling branch of the same function applies

_Filed: 2026-12-27T00:38:27Z_
_Operation: DeleteNotificationRule | Class: error-response_

> _Note: this issue was identified against the code base at commit `8ea09e8b01f5c1298b423be34f176852d7a4a917`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every operation that names a rule by ARN carries the member with `skip_validation`, so the framework boundary walk holds no trait for it and the HANDLER states both refusals of that value. `crate::state::rule_arn::rule_arn_refusal` has two branches, side by side in one function:

* the `OutsideModelledForm` branch states its text through `crate::service::validation::pattern_refusal`, which quotes the submitted value through `::service_common::validation::quoted_echo` — the shared helper that truncates a quoted value at the one ceiling this tree quotes a submitted value under;
* the `NotAuthorized` branch interpolates the submitted `arn` into `insufficient_permissions(arn)` raw, with no call to that helper.

The same omission repeats on the absent-rule texts in `crate::state`: `no_resource_with_arn` (TagResource, UntagResource, ListTagsForResource), `no_rule_with_id` (DescribeNotificationRule) and `no_rule_with_identifier` (Subscribe, UpdateNotificationRule, Unsubscribe) all interpolate the submitted ARN verbatim.

The effect is exactly what `pattern_refusal`'s own doc says must not happen: for one and the same submitted value, the 400 answer carries a bounded quote while the 403 answer — decided one branch earlier, on the very same string — carries the whole thing, as do the five not-found answers. `NotificationRuleArn` declares no `@length`, and the member is `skip_validation`, so nothing upstream bounds the value a caller puts there: an arbitrarily long value that parses as some other service's ARN (for example `arn:aws:s3:::` followed by a megabyte of characters) is reflected whole into the error body. This is a path that skips a helper the crate already has and already calls one branch away, not a new feature.

## Evidence

The rule the crate states, `src/service/validation.rs:147-158`:
```
/// The whole `ValidationException` text for a `value` a request carried at `path` that is
/// outside the `pattern` its member's shape declares.
...
/// advertises for it. What the clause QUOTES is held to the one ceiling a clause of this
/// tree quotes a submitted value under ([`::service_common::validation::quoted_echo`]), so
/// no request can draw a longer message through a handler than through the walk; the CHECK
/// is always made against the value as submitted.
pub(crate) fn pattern_refusal(path: &str, pattern: &str, value: &str) -> String {
```
and its body, `src/service/validation.rs:159-165`:
```
        value: Some(::service_common::validation::quoted_echo(value).into_owned()),
```

The sibling branch that skips it, `src/state/rule_arn.rs:99-107`:
```
pub fn rule_arn_refusal(arn: &str) -> Option<RuleArnRefusal> {
    if ::service_common::arn::parse(arn).is_some() && !names_a_notification_rule(arn) {
        return Some(RuleArnRefusal::NotAuthorized(insufficient_permissions(arn)));
    }
    if !::service_common::unapplied_patterns::modelled_pattern_admits(RULE_ARN_PATTERN, arn) {
        return Some(RuleArnRefusal::OutsideModelledForm(
            crate::service::validation::pattern_refusal(RULE_ARN_MEMBER, RULE_ARN_PATTERN, arn),
        ));
    }
```
(`arn` reaches `insufficient_permissions` unmeasured; the next branch hands the same string to the capped renderer.)

The raw interpolation, `src/state/rule_arn.rs:71-77`:
```
pub fn insufficient_permissions(arn: &str) -> String {
    format!(
        "You don't have sufficient permissions to perform operations on the following \
         resource: {arn}. For more information, see the notifications feature documentation \
         in the user guide for the Developer Tools console."
    )
}
```

The same omission on the absent-rule texts — `src/state.rs:666-671`:
```
pub fn no_resource_with_arn(arn: &str) -> String {
    format!(
        "The following resource ARN was not found: {arn}. Make sure that the resource ARN \
         is correct and then try again."
    )
}
```
`src/state.rs:807-813`:
```
pub fn no_rule_with_id(arn: &str) -> String {
    format!(
        "A notification rule with the following ID cannot be found: {}. Verify that the \
         notification rule ID is correct, and then try again.",
        rule_id_of_arn(arn)
    )
}
```
`src/state.rs:822-824`:
```
pub fn no_rule_with_identifier(identifier: &str) -> String {
    format!("A notification rule with the Id {identifier} was not found.")
}
```

Why nothing upstream bounds the value — `src/state/rule_arn.rs:27-31`: "Because the judgement lives here rather than at the request boundary, every input that carries the member marks it `skip_validation` in `crate::ops::types` and every one of those operations asks [`rule_arn_refusal`] before anything else"; and `smithy_query(query="operation",operation="Unsubscribe")` gives `Arn` only a `@pattern`, no `@length`.

Test coverage: the ceiling IS pinned for the handler-stated pattern clause — `src/service/validation.rs:511-552` (`a_handler_stated_pattern_refusal_reads_as_a_walk_stated_one`) runs rows at `MAX_RESTORED_ECHO` and `MAX_RESTORED_ECHO + 7` and asserts the clause quotes `"{prefix}... [{n} bytes]"`. No test exercises a long value on the 403 or 404 paths: the only long ARN in the suites is `"i".repeat(300)` (`tests/all/rule_arn_authorization.rs:297`, an ADMITTED form that reaches the handler), and `permissions_refusal` / `no_resource` / `pattern_refusal` in `tests/all/rule_arn_authorization.rs:85` and `tests/all/list_tags_for_resource.rs:98-106` are only ever asserted for short ARNs — so routing these texts through `quoted_echo` leaves every existing assertion unchanged.

## Steps to Reproduce

1. Build a value that the shared ARN parse reads as an ARN of another service and that is far longer than `service_common::validation::MAX_RESTORED_ECHO` (16 KiB), e.g. `arn:aws:s3:::` followed by 100_000 `x` characters.
2. POST /deleteNotificationRule with `{"Arn": "<that value>"}`. The handler takes the `NotAuthorized` branch of `rule_arn_refusal` (`src/state/rule_arn.rs:100-101`) and answers 403 `AccessDeniedException` whose message contains all 100_000 characters.
3. Now POST /deleteNotificationRule with a value of the same length that is NOT an ARN at all, e.g. 100_000 `x` characters with no `arn:` prefix. The handler takes the `OutsideModelledForm` branch one line later (`src/state/rule_arn.rs:103-106`) and answers 400 with the value truncated to `"xxx…[100000 bytes]"`, because that branch routes through `quoted_echo`.
4. Compare the two response bodies: one and the same request-controlled member is bounded on one branch of one function and unbounded on the other.
5. Repeat with a well-formed rule ARN carrying a very long id (`arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/` + 100_000 characters, which `NotificationRuleArn`'s pattern admits) against /describeNotificationRule, /listTagsForResource, /tagResource, /subscribe, /unsubscribe and /updateNotificationRule: each 404/400 message echoes the whole id through `no_rule_with_id` / `no_resource_with_arn` / `no_rule_with_identifier`.
