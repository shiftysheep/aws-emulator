Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codestar-notifications.describe-rule-malformed-arn-rejected
Issue-Shape-Id: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Key: codestar-notifications.describe-rule-malformed-arn-rejected|run#10|AssertionError|assert code == "AccessDeniedException", f"expected AccessDeniedException for malformed Arn, got {code!r}"
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Trace-Services: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: b93af200e0244328ce817ff8fa7dbabf63365c12

# DescribeNotificationRule answers 400 ValidationException instead of 403 AccessDeniedException for an Arn off the notificationrule pattern

> _Note: this issue was identified against the code base at commit `b93af200e0244328ce817ff8fa7dbabf63365c12`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNotificationRule

## Description
Cause 1 of 1: an `Arn` that is a well-formed ARN but does not match the `notificationrule/...` shape is refused by the request-boundary pattern walk as a validation failure, where real AWS refuses it as an authorization failure. Failing check: codestar-notifications.describe-rule-malformed-arn-rejected.

AWS: `DescribeNotificationRule.Arn` targets `NotificationRuleArn`, `@pattern ^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$` (Smithy: services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/smithy-model/com-amazonaws-codestarnotifications-codestarnotifications-20191015.json). The operation's modeled errors are `ResourceNotFoundException` (404) and `ValidationException` (400); the service model ALSO declares `com.amazonaws.codestarnotifications#AccessDeniedException` with `@httpError 403` and errorKind client, though it is not bound to this operation's error list. Recorded behavior only for the classification: real AWS runs the resource authorization check BEFORE any pattern check or store lookup, so an Arn whose fixed segment is not `notificationrule` (the caller's policy cannot grant a resource of that shape) is refused with error code `AccessDeniedException` (HTTP 403), distinct from both `ValidationException` and `ResourceNotFoundException`. Its message is a fixed template whose only variable part is the Arn taken verbatim from the request: fixed text `"You don't have sufficient permissions to perform operations on the following resource: "`, then the request's `Arn` value, then the fixed text `". For more information, see the notifications feature documentation in the user guide for the Developer Tools console."` — no id, account, timestamp or name from any single run belongs in the template.

Emulator: the same call is refused 400 with error code `ValidationException`. The replay reports `expected AccessDeniedException for malformed Arn, got 'ValidationException'`. The refusal is produced by the generic request-boundary `@pattern` walk before `DescribeNotificationRule::handle` is entered at all — the handler's own comment states exactly this ("the boundary walk refused anything outside it before this handler was reached, so the only absence this operation reports is the 404 below"), so the operation never gets the chance to classify an off-pattern Arn as an authorization refusal, and the AccessDeniedException variant is absent from `DescribeNotificationRuleErrorModeled`.

Why: a client that distinguishes the three refusal classes of this API gets the wrong one. Code that treats `ValidationException` as a caller-side bug it should fix and `AccessDeniedException` as a permissions problem to surface/retry under a different role will mis-route every cross-account or cross-resource-type Arn; it also leaks the fact that the emulator inspected the Arn's shape rather than the caller's authorization, which is the exact 403-before-404 ordering this API relies on so a caller cannot probe which notification rules exist. Status code differs too (400 vs 403), so HTTP-level retry/alerting classification diverges.

Fix: `DescribeNotificationRule`'s refusal classification — services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/src/ops/describe_notification_rule.rs. The Arn-shape check for this operation must not be left to the generic boundary `@pattern` walk; the operation must own it and answer the modeled `AccessDeniedException` (403) with the templated message above, ahead of the store lookup that yields the 404. That requires `AccessDeniedException` to be reachable on this operation's error channel. A well-formed `notificationrule/...` Arn that is simply unknown must keep answering 404 `ResourceNotFoundException`, and a well-formed existing Arn must keep describing successfully (the check asserts both as controls).

Traces: codestar-notifications.describe-rule-malformed-arn-rejected (asserts the error code, then the exact message, then that the real Arn still describes with the expected Name).

## Evidence
Check: codestar-notifications.describe-rule-malformed-arn-rejected (mismatch).

Assertion that failed, check_codestar_notifications_describe_rule_malformed_arn_rejected.py:41:
    assert code == "AccessDeniedException", f"expected AccessDeniedException for malformed Arn, got {code!r}"
    AssertionError: expected AccessDeniedException for malformed Arn, got 'ValidationException'

Expected (real AWS): HTTP 403, Error.Code = "AccessDeniedException", Error.Message =
    "You don't have sufficient permissions to perform operations on the following resource: <Arn>. For more information, see the notifications feature documentation in the user guide for the Developer Tools console."
  where everything outside <Arn> is fixed text and <Arn> is the Arn exactly as submitted.

Actual (emulator): HTTP 400, Error.Code = "ValidationException" (generic @pattern boundary refusal for NotificationRuleArn).

Model facts used: DescribeNotificationRule errors = [ResourceNotFoundException(404), ValidationException(400)]; AccessDeniedException is declared in the same service model with @httpError 403 but is not bound to this operation. Handler: src/ops/describe_notification_rule.rs:145-168 (comment states the boundary walk already refused off-pattern Arns; only the 404 path is handled).

## Steps to Reproduce
1. Create an SNS topic with a publish policy for codestar-notifications.amazonaws.com and a CodeDeploy application, and build the CodeDeploy application ARN.
2. CreateNotificationRule with Name=<unique>, EventTypeIds=["codedeploy-application-deployment-succeeded"], Resource=<codedeploy app arn>, Targets=[{TargetType: SNS, TargetAddress: <topic arn>}], DetailType=BASIC. Keep the returned Arn.
3. Take that Arn and replace the fixed segment "notificationrule/" with "wrongsegment/" — still a syntactically well-formed ARN, but off the NotificationRuleArn pattern.
4. POST /describeNotificationRule with that Arn.
   Expected: 403 AccessDeniedException with the message template above.
   Observed: 400 ValidationException.
5. Control: POST /describeNotificationRule with the unmodified Arn — must still return 200 with Name equal to the created name.
