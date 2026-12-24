Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.alarm-mute-rule-active-window-boundary-second-precision
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.alarm-mute-rule-active-window-boundary-second-precision|run#22|Timeout|time.sleep(1)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6

# cloudwatch: a mute rule's ACTIVE→EXPIRED transition is never observed — GetAlarmMuteRule does not report EXPIRED once ExpireDate has elapsed

> _Note: this issue was identified against the code base at commit `c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAlarmMuteRule

## Description
Cause 1 of 1: GetAlarmMuteRule never serves the EXPIRED status for a mute rule whose ExpireDate has elapsed, so a client polling the rule across its expiry instant never sees it leave ACTIVE.

AWS: GetAlarmMuteRule documents its Status member as the current state of the rule, computed by the service rather than stored: "SCHEDULED: The mute rule is configured and will become active in the future ACTIVE: The mute rule is currently muting alarm actions EXPIRED: The mute rule has passed its expiration date and will no longer become active" (Smithy: GetAlarmMuteRule doc; output member Status is AlarmMuteRuleStatus, one of ACTIVE | EXPIRED | SCHEDULED), and GetAlarmMuteRuleOutput$ExpireDate is "The date and time when the mute rule expires and is no longer evaluated." So for a rule written with StartDate in the past and ExpireDate at a whole minute in the near future, every read taken at an instant strictly before ExpireDate must report ACTIVE (its schedule's window holds that instant) and every read taken at or after ExpireDate must report EXPIRED — the flip is a pure function of the stored ExpireDate and the clock, with no settling delay. Mute-window boundaries are minute-precise: PutAlarmMuteRule refuses a StartDate/ExpireDate carrying a non-zero seconds component with a ValidationError, so the boundary a client can express, and the one the service must honour, is the exact minute mark.

Emulator: the replayed check writes an alarm, writes a recurring rule (Rule.Schedule = cron(* * * * *), Duration PT15M, Timezone UTC) with StartDate = now floored to the minute minus 2 minutes and ExpireDate = that floor plus 1 minute, reads the rule once (which does report ACTIVE), forces the muted alarm to ALARM with SetAlarmState and confirms DescribeAlarms reports ALARM, then polls GetAlarmMuteRule once a second across the ExpireDate instant. The emulator never answers EXPIRED: the poll loop, whose only exit is that status, consumes the remainder of the check and the replay ends with "Error: Check timed out after 60.0s". The two assertions the check can never reach are "mute rule left ACTIVE status before its ExpireDate second" (never tripped — ACTIVE before expiry is served correctly) and "mute rule never reached EXPIRED status after its ExpireDate second elapsed", which is the behaviour left unserved. Note that the alternative reading of the same evidence is that the EXPIRED computation is correct but GetAlarmMuteRule is served too slowly for the transition to be observed inside the budget; either way the ACTIVE→EXPIRED transition is not observable from the emulator, which is what the check asserts.

Why: a client that waits for a one-off mute window to lapse — a change-freeze or a maintenance mute that is supposed to stop suppressing alarm actions at a declared instant — sees the rule pinned at ACTIVE forever. On AWS the rule reads EXPIRED, its windows are no longer evaluated and the targeted alarms' actions fire again; against the emulator any such wait never terminates, and an operator reading the rule cannot tell a live mute from a lapsed one. Code that gates on Status == EXPIRED (rather than deleting the rule) hangs.

Fix: the GetAlarmMuteRule handler's status reporting and the shared status computation it reads it from — the EXPIRED branch keyed off the stored ExpireDate — plus whatever makes that read not reflect the clock on each call (the same computation backs DescribeAlarmMuteRules/ListAlarmMuteRules and the mute question SetAlarmState asks, so all of them report the same stale ACTIVE).

Traces: cloudwatch.alarm-mute-rule-active-window-boundary-second-precision. Relevant files: services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/ops/get_alarm_mute_rule.rs (handle, around line 181-203, which calls the status computation per read) and services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_mute_rules.rs (alarm_mute_rule_status, around line 185, whose first branch is the ExpireDate test). The rule's ExpireDate is persisted by services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/ops/put_alarm_mute_rule.rs (around line 306).

## Evidence
Failing check: cloudwatch.alarm-mute-rule-active-window-boundary-second-precision — verdict [mismatch], "Error: Check timed out after 60.0s".

Expected (AWS): GetAlarmMuteRule(AlarmMuteRuleName=<rule>) returns Status="ACTIVE" at every instant before the rule's ExpireDate and Status="EXPIRED" at every instant at or after it, with ExpireDate echoed as written (minute-precise). SetAlarmState on the muted alarm still moves it to ALARM while the rule is ACTIVE — muting suppresses actions, not evaluation — and that part the emulator serves.

Actual (emulator): the pre-expiry read returns Status="ACTIVE" (correct) and the alarm does reach ALARM (correct), but no subsequent GetAlarmMuteRule read returns Status="EXPIRED". The check's one-second poll across the ExpireDate instant, whose sole break condition is Status=="EXPIRED", never breaks and the check is killed at the 60s cap, so the assertion "mute rule never reached EXPIRED status after its ExpireDate second elapsed" is the behaviour at stake. No ValidationError or other refusal was returned by PutAlarmMuteRule for the minute-aligned StartDate/ExpireDate, so the rule was stored and only its reported Status diverges.

Values from the recording that are NOT part of the requirement: the generated alarm/rule/namespace names (sim2real-mutealarm-*, sim2real-muterule-*, sim2real-mute-ns-*), the particular minute the window was pinned to, and the 60s harness cap. The requirement is the ACTIVE-before/EXPIRED-at-or-after relation between the clock and the stored ExpireDate.

## Steps to Reproduce
1. PutMetricAlarm(AlarmName=A, Namespace=N, MetricName="Placeholder", Statistic=Average, Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator=GreaterThanThreshold, TreatMissingData=notBreaching).
2. Let F = the current UTC instant floored to the minute. PutAlarmMuteRule(Name=R, Rule={Schedule:{Expression:"cron(* * * * *)", Duration:"PT15M", Timezone:"UTC"}}, MuteTargets={AlarmNames:[A]}, StartDate=F-2min, ExpireDate=F+1min).
3. GetAlarmMuteRule(AlarmMuteRuleName=R) before F+1min — expect Status="ACTIVE" (emulator agrees).
4. SetAlarmState(AlarmName=A, StateValue=ALARM, StateReason=...) and DescribeAlarms(AlarmNames=[A]) — expect StateValue=ALARM (emulator agrees).
5. Poll GetAlarmMuteRule(AlarmMuteRuleName=R) once a second until past F+1min. Expect Status to read "ACTIVE" at every poll taken before F+1min and "EXPIRED" at the first poll taken at or after it. Observed: Status stays "ACTIVE" and never becomes "EXPIRED", so the poll never terminates.
6. Cleanup: DeleteAlarmMuteRule(AlarmMuteRuleName=R), DeleteAlarms(AlarmNames=[A]).
