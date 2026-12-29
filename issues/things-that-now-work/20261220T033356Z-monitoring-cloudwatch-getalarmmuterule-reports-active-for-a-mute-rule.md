Issue-Source: trace-sweep-divergence
Issue-Trace: cw-alarm-mute-rule-tag-key-128-accepted-129-refused
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cw-alarm-mute-rule-tag-key-128-accepted-129-refused
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|GetAlarmMuteRule|2xx->2xx|$.Status
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 69ec6056d6a0338ba57385b90236b7760bf660ab

# CloudWatch GetAlarmMuteRule reports ACTIVE for a mute rule whose StartDate is in the future instead of SCHEDULED

> _Note: this issue was identified against the code base at commit `69ec6056d6a0338ba57385b90236b7760bf660ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAlarmMuteRule

## Description
Cause 1 of 1: an alarm mute rule's lifecycle Status is not derived from its StartDate, so a rule that has not begun yet is reported as already muting alarms.

AWS: CloudWatch models GetAlarmMuteRule's `Status` as the enum `AlarmMuteRuleStatus` with exactly three values — SCHEDULED, ACTIVE, EXPIRED (Smithy: GetAlarmMuteRule.Status -> AlarmMuteRuleStatus enum [SCHEDULED, ACTIVE, EXPIRED]; GetAlarmMuteRule output also carries StartDate/ExpireDate as timestamps, and PutAlarmMuteRule accepts optional StartDate/ExpireDate). The model carries no prose for the enum, so the rest is recorded behavior only: the recording puts a mute rule whose StartDate has not yet been reached and GetAlarmMuteRule answers 200 with Status 'SCHEDULED'. The three enum values are therefore a time-window state machine keyed off the rule's own StartDate/ExpireDate — before StartDate the rule is SCHEDULED, between StartDate and ExpireDate it is ACTIVE, after ExpireDate it is EXPIRED.

Emulator: GetAlarmMuteRule answers 200 but returns Status 'ACTIVE' for that same rule — the only diverging field; status code, shape and every other member match. The emulator appears to stamp a freshly created mute rule ACTIVE unconditionally rather than comparing StartDate (and ExpireDate) against the current time. This is the SCHEDULED half of the same missing transition already reported for the other end of the window by the open issue 20261218T072805Z-cloudwatch-a-mute-rule-s-active-expired-transition.md ('GetAlarmMuteRule does not report EXPIRED once ExpireDate has elapsed'), which does not cover the pre-start case and does not carry this fixture's replay key.

Why: a client that reads Status to decide whether alarm notifications are currently suppressed is told a not-yet-started rule is already in force. Console and automation that wait for SCHEDULED -> ACTIVE never see a transition, and operators suppressing alarms for a future maintenance window cannot distinguish a window that is live from one that is merely booked — the emulator reports every mute rule as muting from the moment it is created.

Fix: the GetAlarmMuteRule handler (and whatever shared mute-rule projection DescribeAlarms/alarm-action suppression uses) must compute Status from the stored rule's StartDate/ExpireDate at read time instead of storing a fixed 'ACTIVE': StartDate in the future -> SCHEDULED, ExpireDate in the past -> EXPIRED, otherwise ACTIVE. The values SCHEDULED/ACTIVE/EXPIRED are the fixed enum text; StartDate/ExpireDate are values taken from the PutAlarmMuteRule request and the emulator's state, and the read's own clock supplies the comparison instant — no recorded timestamp is part of the requirement.

Traces: cw-alarm-mute-rule-tag-key-128-accepted-129-refused#task#2 (GetAlarmMuteRule, 1 affected step).

## Evidence
Fixture cw-alarm-mute-rule-tag-key-128-accepted-129-refused, step task#2, operation GetAlarmMuteRule.
verdict: mismatch; expected_status 200, actual_status 200 (status matches).
detail: $.Status: value_mismatch (expected 'SCHEDULED', got 'ACTIVE')
divergence_key: service=monitoring|GetAlarmMuteRule|status=200->200|keys=$.Status
affected_count: 1 (cw-alarm-mute-rule-tag-key-128-accepted-129-refused#task#2)
owned_by: none — no open issue carries this replay key.
Smithy (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json): GetAlarmMuteRule.Status targets AlarmMuteRuleStatus, values [SCHEDULED, ACTIVE, EXPIRED]; output members StartDate/ExpireDate are timestamps; PutAlarmMuteRule input accepts StartDate/ExpireDate.

## Steps to Reproduce
1. Replay fixture cw-alarm-mute-rule-tag-key-128-accepted-129-refused against the emulator.
2. Step task#1 calls PutAlarmMuteRule for a rule whose StartDate lies in the future (with ExpireDate after it).
3. Step task#2 calls GetAlarmMuteRule for that rule name.
4. Observe the 200 response: $.Status is 'ACTIVE'; the recording expects 'SCHEDULED' because the rule's StartDate has not been reached. Every other member of the response matches.
