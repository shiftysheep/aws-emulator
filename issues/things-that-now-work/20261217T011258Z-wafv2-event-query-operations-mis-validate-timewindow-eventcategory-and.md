Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-account-event-summaries-filtered-to-own-acl
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-account-event-summaries-filtered-to-own-acl wafv2-event-actors-time-window-bounds wafv2-web-acl-event-summaries-for-own-acl
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|ListEvents|4xx->2xx|$.__type
Issue-Key: wafv2|ListEvents|4xx->2xx|$.message
Issue-Key: wafv2|ListEvents|4xx->2xx|status
Issue-Key: wafv2|ListEvents|4xx->4xx|$.message
Issue-Key: wafv2|ListEventActors|4xx->2xx|$.__type
Issue-Key: wafv2|ListEventActors|4xx->2xx|$.message
Issue-Key: wafv2|ListEventActors|4xx->2xx|status
Issue-Key: wafv2|ListEventsByWebACL|4xx->4xx|$.message
Issue-Key: wafv2|ListEventsByWebACL|4xx->2xx|$.__type
Issue-Key: wafv2|ListEventsByWebACL|4xx->2xx|$.message
Issue-Key: wafv2|ListEventsByWebACL|4xx->2xx|status
Issue-Key: wafv2|ListEventsByWebACL|4xx->4xx|$.Field
Issue-Key: wafv2|ListEventsByWebACL|4xx->4xx|$.Parameter
Issue-Key: wafv2|ListEventsByWebACL|4xx->4xx|$.Reason
Issue-Key: wafv2|ListEventsByWebACL|2xx->4xx|$.Events
Issue-Key: wafv2|ListEventsByWebACL|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 4969611d00509e0d46df4a54fb24b5fd96939771

# Event-query operations mis-validate TimeWindow, EventCategory and the web ACL ARN

> _Note: this issue was identified against the code base at commit `4969611d00509e0d46df4a54fb24b5fd96939771`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEventsByWebACL

## Description
Seven causes across the three API-security event queries (ListEvents, ListEventActors, ListEventsByWebACL). They share one component — this service's event-listing validation (the `events` component of `services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs`) — and each is a distinct recorded refusal that must be re-replayed. Smithy: all three take `TimeWindow` (`StartTime`/`EndTime`, both required) and bind `WAFInvalidParameterException`; `ListEventsByWebACL.WebAclArn` -> `ResourceArn` `@length(20..2048)`, required.

Cause 1 of 7: ListEvents accepts a `TimeWindow` whose `EndTime` precedes its `StartTime`.
AWS: recorded behavior — 400 `WAFInvalidParameterException` with message "TimeWindow EndTime must not be before StartTime." (the whole sentence is fixed text; no request value appears in it).
Emulator: 200 with an events page, no refusal at all.
Why: a client that sends a reversed window gets a successful empty/arbitrary page instead of being told its window is invalid, so a date-ordering bug in the caller is silently swallowed.
Fix: the operation's TimeWindow validation in the event-listing component, ahead of the listing itself.
Traces: wafv2-account-event-summaries-filtered-to-own-acl#task#5.

Cause 2 of 7: ListEvents reports a window longer than a year with the generic parameter sentence.
AWS: recorded behavior — 400 `WAFInvalidParameterException`, message "TimeWindow must not span more than 1 year." (entirely fixed text).
Emulator: 400 but message "Error reason: The parameter value isn't supported., field: null, parameter: TimeWindow(startTime=<ms>,endTime=<ms>)" — the generic reason, with the window rendered as a structure (the millisecond numbers are per-run request values).
Why: a caller that surfaces or matches WAF's sentence cannot tell the one-year rule from any other unsupported-value refusal.
Fix: give this rule its own message in the event-listing validation.
Traces: wafv2-account-event-summaries-filtered-to-own-acl#task#6 (cluster also covers #task#7).

Cause 3 of 7: ListEventActors accepts a reversed `TimeWindow`.
AWS: recorded behavior — 400 `WAFInvalidParameterException`, message "TimeWindow EndTime must not be before StartTime."
Emulator: 200 with an actors page.
Why: as cause 1.
Fix: as cause 1, for ListEventActors (its `TimeWindow` is required).
Traces: wafv2-event-actors-time-window-bounds#task#5.

Cause 4 of 7: ListEventsByWebACL reports a window longer than a year with the generic parameter sentence.
AWS: recorded behavior — 400 `WAFInvalidParameterException`, message "TimeWindow must not span more than 1 year."
Emulator: 400 with "Error reason: The parameter value isn't supported., field: null, parameter: TimeWindow(startTime=<ms>,endTime=<ms>)".
Why: as cause 2.
Fix: as cause 2.
Traces: wafv2-web-acl-event-summaries-for-own-acl#task#4.

Cause 5 of 7: ListEventsByWebACL does not refuse an unsupported event category.
AWS: recorded behavior — 400 `WAFInvalidParameterException`, message "EVENT_CATEGORY supports only API_SECURITY." (fixed text; the only categories WAF serves through these queries are API-security events).
Emulator: 200 with an events page.
Why: a client asking for a category WAF does not serve believes it got that category's events and gets silence instead of an error.
Fix: validate the requested category in the event-listing component.
Traces: wafv2-web-acl-event-summaries-for-own-acl#task#5.

Cause 6 of 7: ListEventsByWebACL blames the Scope when the web ACL ARN does not match it.
AWS: recorded behavior — 400 `WAFInvalidParameterException` with `Field` `RESOURCE_ARN`, `Parameter` the `WebAclArn` the request sent, `Reason` "The ARN isn't valid. A valid ARN begins with arn: and includes other information separated by colons or slashes.", message `Error reason: <Reason>, field: RESOURCE_ARN, parameter: <the ARN>`. WAF judges the ARN against the requested scope and reports the ARN.
Emulator: 400 with `Field` `SCOPE_VALUE`, `Parameter` the scope value, `Reason` "The scope is not valid.", message `Error reason: The scope is not valid., field: SCOPE_VALUE, parameter: <scope>`.
Why: a client switching on `Field` is pointed at the wrong request member and will "fix" the scope rather than the ARN.
Fix: order and attribute this refusal to the ARN in the operation's reference resolution.
Traces: wafv2-web-acl-event-summaries-for-own-acl#task#6.

Cause 7 of 7: ListEventsByWebACL refuses a request WAF answers.
AWS: recorded behavior — 200 with `Events: []` (the member is required and WAF returns an empty list when a web ACL has no API-security events in the window).
Emulator: 400, no `Events` member.
Why: a client enumerating events for a quiet web ACL gets an error instead of an empty page, so a poll loop fails where WAF succeeds.
Fix: the operation's handler — the refusal raised here is one of the mis-ordered validations above; make the valid request list and return an empty `Events`.
Traces: wafv2-web-acl-event-summaries-for-own-acl#task#7.

## Evidence
Cause 1 — status: expected 400, got 200; `$.__type` expected 'WAFInvalidParameterException', missing; `$.message` expected 'TimeWindow EndTime must not be before StartTime.', missing.
Cause 2 — `$.message` expected 'TimeWindow must not span more than 1 year.', got "Error reason: The parameter value isn't supported., field: null, parameter: TimeWindow(startTime=1765501590000,endTime=1797469530000)" (those millisecond values are this run's request values).
Cause 3 — status: expected 400, got 200; same missing `__type`/`message` as cause 1.
Cause 4 — `$.message` expected 'TimeWindow must not span more than 1 year.', got the generic "Error reason: The parameter value isn't supported., field: null, parameter: TimeWindow(...)".
Cause 5 — status: expected 400, got 200; `$.message` expected 'EVENT_CATEGORY supports only API_SECURITY.', missing.
Cause 6 — `$.Field` expected 'RESOURCE_ARN', got 'SCOPE_VALUE'; `$.Reason` expected the malformed-ARN sentence, got 'The scope is not valid.'; `$.Parameter` expected the web ACL ARN, got 'CLOUDFRONT'.
Cause 7 — status: expected 200, got 400; `$.Events` expected [], missing.

## Steps to Reproduce
1. ListEvents (Scope REGIONAL) with TimeWindow.EndTime earlier than TimeWindow.StartTime — fixture wafv2-account-event-summaries-filtered-to-own-acl step task#5: expect 400 WAFInvalidParameterException 'TimeWindow EndTime must not be before StartTime.', observe 200.
2. ListEvents with a TimeWindow spanning more than one year (same fixture, task#6) and compare the message.
3. ListEventActors with a reversed TimeWindow — wafv2-event-actors-time-window-bounds#task#5.
4. ListEventsByWebACL with a >1-year window — wafv2-web-acl-event-summaries-for-own-acl#task#4.
5. ListEventsByWebACL asking for an event category other than API_SECURITY (same fixture, task#5).
6. ListEventsByWebACL with Scope CLOUDFRONT and a regional web ACL ARN (same fixture, task#6): check Field/Reason/Parameter.
7. ListEventsByWebACL for an own web ACL with no events in the window (same fixture, task#7): expect 200 with Events [].
