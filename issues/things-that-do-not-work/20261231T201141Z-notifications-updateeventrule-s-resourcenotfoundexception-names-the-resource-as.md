Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: notifications.delete-event-rule-removes-it
Issue-Shape-Id: com.amazonaws.notifications#Notifications
Issue-Key: notifications.delete-event-rule-removes-it|run#23|AssertionError|assert mutation_message == expected_update_message, (
Issue-Finder-Service: com.amazonaws.notifications#Notifications
Issue-Trace-Services: com.amazonaws.notifications#Notifications
Issue-Commit: 01694057e1812fd4d9ab46284594fadb73db20bf

# notifications: UpdateEventRule's ResourceNotFoundException names the resource as 'event rule' instead of 'EventRule', because every handler shares one not-found template

> _Note: this issue was identified against the code base at commit `01694057e1812fd4d9ab46284594fadb73db20bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventRule

## Description
One net-new root cause in the User Notifications emulator, grounded in the failing behavioral check listed under `### notifications`.

Cause 1 of 1: the ResourceNotFoundException UpdateEventRule answers for an EventRule ARN the account does not hold words the resource as the lower-case prose noun `event rule`, where AWS words the MUTATING path with the model's shape name `EventRule`.

AWS: the Smithy model declares the refusal but not its text — Smithy: UpdateEventRule (PUT /event-rules/{arn}, input member `arn` -> EventRuleArn, @required @httpLabel, pattern `^arn:[a-z-]{3,10}:notifications::[0-9]{12}:configuration/[a-z0-9]{27}/rule/[a-z0-9]{27}$`) declares `ResourceNotFoundException` @httpError 404, documented as "Request references a resource which does not exist". The message is therefore recorded behavior only. The recording shows that AWS does NOT use one sentence for the whole family: GetEventRule on an absent rule is refused with `event rule with arn <arn> not found` (the same check asserts that text and it matches), while UpdateEventRule on the SAME absent ARN is refused with `EventRule with arn <arn> not found`. For the UpdateEventRule refusal the fixed text is `EventRule with arn ` and ` not found`; the only variable part is the EventRule ARN, taken verbatim from the request's `arn` httpLabel. The HTTP status (404) and the error code (`ResourceNotFoundException`) are correct in the emulator — only the message text diverges.

Emulator: answers 404 `ResourceNotFoundException` with the message `event rule with arn <arn> not found`. The handler builds it from the service-wide template rather than from the operation's own recorded sentence: services/service-com-amazonaws-notifications-notifications/src/ops/update_event_rule.rs:233-242 calls `crate::state::not_found_message(crate::state::EVENT_RULE_RESOURCE_LABEL, crate::state::ARN_IDENTIFIER_LABEL, &input.arn)`, and services/service-com-amazonaws-notifications-notifications/src/state.rs:1906 pins that label to `"event rule"` for every operation. The doc comment above it (state.rs:1895-1905) states the generalization explicitly — it was drawn from the recorded GET and DELETE refusals and then applied "whichever operation looked it up" — so the mutating path inherited the read path's wording and the EventRule shape name never reaches this sentence.

Why: a client or test that matches AWS's refusal text to distinguish "this rule is gone" from another 404 class sees a message AWS never emits for UpdateEventRule. Because the read and mutate paths are worded differently in AWS, code keyed on the mutating sentence (log scrapers, retry/idempotency wrappers that confirm a delete landed by re-issuing the update, error-message assertions in customer test suites) matches nothing against the emulator, and human operators reading the emulator's message see the read-path phrasing for a write they issued.

Fix: the not-found refusal in the UpdateEventRule handler — it must use the operation's own recorded sentence (shape-name `EventRule`) instead of the shared read-path resource label. This belongs with the message construction, not with the lookup: the lookup and the error code/status are already right. Since the service's refusal texts are not uniform across read and mutate, the shared `not_found_message` label family in state.rs needs a per-path spelling for EventRule rather than one constant, and the state.rs doc comment asserting that the GET and DELETE wording covers every operation should be corrected.

Traces: notifications.delete-event-rule-removes-it (the check's earlier GetEventRule and ListEventRules assertions all pass; it fails only on the UpdateEventRule message).

## Evidence
Failing check notifications.delete-event-rule-removes-it, at check_notifications_delete_event_rule_removes_it.py:75:

  AssertionError: expected message 'EventRule with arn arn:aws:notifications::<account>:configuration/<27-char-id>/rule/<27-char-id> not found', got 'event rule with arn arn:aws:notifications::<account>:configuration/<27-char-id>/rule/<27-char-id> not found'

The ARN in both strings is the same one the check created and deleted, so the ONLY difference is the resource noun: expected `EventRule`, got `event rule`. Status and error code agree (`ResourceNotFoundException`, asserted at line 582 of the check and passing).

The same check asserts the READ path's wording earlier and it passes: `expected_get_message = f"event rule with arn {rule_arn} not found"` (line 571) holds against the emulator, confirming the divergence is specific to the mutating path and not a global casing difference.

Emulator source: ops/update_event_rule.rs:234-239 constructs the message via `not_found_message(EVENT_RULE_RESOURCE_LABEL, ARN_IDENTIFIER_LABEL, &input.arn)`; state.rs:1944-1946 renders `"{resource} with {identifier} {value} not found"`; state.rs:1906 fixes `EVENT_RULE_RESOURCE_LABEL = "event rule"` for all callers.

## Steps to Reproduce
1. Against the emulator (User Notifications control plane, us-east-1), ensure an ACTIVE NotificationHub exists (RegisterNotificationHub if ListNotificationHubs reports none).
2. CreateNotificationConfiguration with any name/description; keep the returned `arn`.
3. CreateEventRule on that configuration with source=`aws.ec2`, eventType=`EC2 Instance State-change Notification`, regions=[<region>]; keep the returned rule `arn`.
4. Poll GetEventRule until `statusSummaryByRegion[<region>].status` is ACTIVE, then call DeleteEventRule(arn=<rule arn>).
5. Call GetEventRule(arn=<rule arn>) — observe 404 ResourceNotFoundException with `event rule with arn <rule arn> not found`. This matches AWS and is correct.
6. Call UpdateEventRule(arn=<rule arn>, regions=[<region>]) on the same deleted ARN — AWS refuses with 404 ResourceNotFoundException and the message `EventRule with arn <rule arn> not found`; the emulator instead answers `event rule with arn <rule arn> not found`.
