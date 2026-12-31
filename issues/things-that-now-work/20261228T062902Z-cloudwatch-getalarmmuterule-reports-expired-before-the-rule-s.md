Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.alarm-mute-rule-active-window-boundary-second-precision
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.alarm-mute-rule-active-window-boundary-second-precision|run#22|AssertionError|assert status == "ACTIVE", (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 47c4af75c10b9cd3030c0f58eb4867dcd36d630f

# CloudWatch GetAlarmMuteRule reports EXPIRED before the rule's ExpireDate — the ACTIVE window is cut short at its boundary

> _Note: this issue was identified against the code base at commit `47c4af75c10b9cd3030c0f58eb4867dcd36d630f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAlarmMuteRule

## Description
Cause 1 of 1: the mute-rule lifecycle Status is projected from a rounded/coarsened comparison of the read clock against the rule's ExpireDate, so GetAlarmMuteRule answers EXPIRED while the current instant is still strictly before ExpireDate — the ACTIVE window ends before the rule's own expiry instant. Failing check: cloudwatch.alarm-mute-rule-active-window-boundary-second-precision.

AWS: CloudWatch models GetAlarmMuteRule's Status as the enum AlarmMuteRuleStatus with exactly three values — SCHEDULED, ACTIVE, EXPIRED — alongside the rule's own StartDate and ExpireDate timestamps (Smithy, services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json: GetAlarmMuteRule.Status -> AlarmMuteRuleStatus [SCHEDULED, ACTIVE, EXPIRED]; output members StartDate/ExpireDate target Timestamp; PutAlarmMuteRule input accepts StartDate/ExpireDate). The model carries no prose for the enum, so the rest is recorded behavior only: Status is a time-window state machine keyed off the rule's own dates, and the boundary is the ExpireDate instant itself — for every read instant t, t < ExpireDate must answer ACTIVE (given StartDate <= t) and only t >= ExpireDate may answer EXPIRED. ExpireDate is a value taken from the PutAlarmMuteRule request; the comparison instant is the read's own clock. No recorded timestamp is part of the requirement.

Emulator: for a rule created with StartDate two minutes in the past and ExpireDate pinned to the next whole minute, GetAlarmMuteRule answers 200 with Status 'EXPIRED' at a read instant that is still before ExpireDate (replay: "mute rule left ACTIVE status before its ExpireDate second: EXPIRED at 2026-12-28 06:23:59.996466+00:00" for a rule whose ExpireDate was 06:24:00Z — the status flipped a few milliseconds early). The status code, the shape and every other member match; only Status diverges, and only in the sub-second neighbourhood of the boundary. Hypothesis: the projection compares a rounded-to-second (or rounded-to-minute) 'now' against ExpireDate, or compares with >= after rounding up, rather than comparing the full-precision instants with a strict ordering.

Why: a client that reads Status to decide whether alarm notifications are currently suppressed is told the suppression window has ended while it is still in force; automation that waits for the ACTIVE -> EXPIRED transition, or that asserts a rule is still ACTIVE up to its ExpireDate (a maintenance window ending on the minute), observes the window closing before the time it booked. Alarm actions that must stay muted up to ExpireDate can be dispatched early.

Fix: the GetAlarmMuteRule handler's Status projection (and any shared mute-rule state projection used by alarm-action suppression and by ListAlarmMuteRules) must derive Status from a full-precision, strict comparison of the read instant against the stored StartDate/ExpireDate: now < StartDate -> SCHEDULED, now >= ExpireDate -> EXPIRED, otherwise ACTIVE. No truncation, rounding or second/minute bucketing of 'now' may be applied before that comparison. Note this is the boundary half of the transition the resolved issue 20261218T072805Z-cloudwatch-a-mute-rule-s-active-expired-transition.md introduced (it made the rule reach EXPIRED at all); the still-open 20261220T033356Z-monitoring-cloudwatch-getalarmmuterule-reports-active-for-a-mute-rule.md covers the SCHEDULED end of the same state machine and does not carry this check.

Traces: cloudwatch.alarm-mute-rule-active-window-boundary-second-precision.

## Evidence
Failing check cloudwatch.alarm-mute-rule-active-window-boundary-second-precision — verdict: mismatch.
assertion (check_cloudwatch_alarm_mute_rule_active_window_boundary_second_precision.py line 88):
  AssertionError: mute rule left ACTIVE status before its ExpireDate second: EXPIRED at 2026-12-28 06:23:59.996466+00:00
Setup in the check: PutAlarmMuteRule with Rule={'Schedule': {'Expression': 'cron(* * * * *)', 'Duration': 'PT15M', 'Timezone': 'UTC'}}, MuteTargets={'AlarmNames': [<alarm>]}, StartDate = now floored to the minute minus 2 minutes, ExpireDate = that floor plus 1 minute (so a whole-minute instant, 06:24:00Z in the quoted run).
Expected (AWS): every GetAlarmMuteRule read taken at an instant strictly before ExpireDate answers 200 with Status 'ACTIVE'; only reads at or after ExpireDate answer 'EXPIRED'.
Actual (emulator): a read taken before ExpireDate answers 200 with Status 'EXPIRED'. The quoted timestamp and the 3.5 ms offset are that run's values; the requirement is the strict ordering, not the offset.
Smithy (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json): GetAlarmMuteRule.Status targets AlarmMuteRuleStatus, values [SCHEDULED, ACTIVE, EXPIRED]; StartDate/ExpireDate are Timestamp members of both PutAlarmMuteRule input and GetAlarmMuteRule output.

## Steps to Reproduce
1. Boot the emulator and replay check cloudwatch.alarm-mute-rule-active-window-boundary-second-precision.
2. PutMetricAlarm creates a placeholder alarm; PutAlarmMuteRule creates a rule targeting it with StartDate = (current minute floor - 2 minutes) and ExpireDate = (current minute floor + 1 minute).
3. GetAlarmMuteRule immediately: Status is ACTIVE (correct).
4. Poll GetAlarmMuteRule once per second across the ExpireDate instant, recording the client clock before each call.
5. Observe a 200 response whose Status is 'EXPIRED' while the recorded instant is still strictly before ExpireDate (e.g. ExpireDate 06:24:00Z read as EXPIRED at 06:23:59.996Z). AWS keeps the rule ACTIVE until the ExpireDate instant is reached.
