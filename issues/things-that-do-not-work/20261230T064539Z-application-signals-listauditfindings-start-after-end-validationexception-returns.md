Issue-Source: trace-sweep-divergence
Issue-Trace: application-signals-audit-findings
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-signals-audit-findings
Issue-Shape-Id: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Key: application-signals|ListAuditFindings|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Trace-Services: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Commit: f58928a52f1774cfafbfb6e4f45d13928a0cab7e

# application-signals ListAuditFindings start-after-end ValidationException returns a generic sentence instead of AWS's "Invalid start time ... and end time ... provided" message

> _Note: this issue was identified against the code base at commit `f58928a52f1774cfafbfb6e4f45d13928a0cab7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAuditFindings

## Description
Cause 1 of 1: ListAuditFindings rejects a time window whose StartTime is not before EndTime with the correct HTTP status and error shape, but with the emulator's own generic sentence rather than the message AWS words for this error class.

AWS: Smithy (services/service-com-amazonaws-applicationsignals-applicationsignals/smithy-model/com-amazonaws-applicationsignals-applicationsignals.json): ListAuditFindings POST /auditFindings, inputs StartTime and EndTime are both @required Timestamp members bound as httpQuery; the only modeled client error for an invalid request is ValidationException (errorKind client, httpError 400), whose payload carries a `message` member. The model does not state the wording for a start/end ordering violation, so for the message this is recorded behavior only: the recorded AWS response is HTTP 400 with `$.message` = "Invalid start time Sun Sep 06 02:00:00 UTC 2026 and end time Sat Sep 05 23:13:20 UTC 2026 provided: start time must be before end time". The template is fixed text "Invalid start time ", " and end time ", " provided: start time must be before end time"; the two variable parts are the StartTime and EndTime values echoed back from the request, rendered in Java `Date.toString`-style UTC form (`EEE MMM dd HH:mm:ss 'UTC' yyyy`). The two date strings in the recording are that one request's values filling the template, not part of the requirement.

Emulator: returns HTTP 400 (status matches) but `$.message` = "Start time cannot be later than the end time" — a fixed generic sentence that neither uses AWS's wording nor echoes the offending StartTime/EndTime values. It is also semantically narrower than AWS's rule: AWS requires start strictly before end, so equal timestamps are invalid, while "cannot be later than" reads as permitting equality.

Why: a client that keys on or surfaces the validation message gets text that does not match AWS. Error-message assertions in SDK integration tests and user-facing diagnostics break, and operators lose the echoed start/end values that AWS includes to show which window was rejected — the emulator's message gives no way to tell which of several concurrent audit queries was malformed. Code that distinguishes "start equals end" from "start after end" by message text is also misled.

Fix: the ListAuditFindings handler's input validation for the StartTime/EndTime window in the application-signals service crate — it must raise ValidationException with AWS's message template, formatting the request's own StartTime and EndTime into the fixed text, and must treat StartTime == EndTime as a violation (strict before).

Traces: application-signals-audit-findings#task#2 (expected 400 with the "Invalid start time ... and end time ... provided: start time must be before end time" message, got 400 with "Start time cannot be later than the end time").

## Evidence
Fixture application-signals-audit-findings, step task#2, operation ListAuditFindings.
Expected status 400, actual status 400 (status agrees).
Divergence key: service=application-signals|ListAuditFindings|status=400->400|keys=$.message
Detail: $.message: value_mismatch (expected 'Invalid start time Sun Sep 06 02:00:00 UTC 2026 and end time Sat Sep 05 23:13:20 UTC 2026 provided: start time must be before end time', got 'Start time cannot be later than the end time')
Fixed text of the AWS message: "Invalid start time " <StartTime> " and end time " <EndTime> " provided: start time must be before end time"; the two timestamps are values taken from the request.
Model grounding: ListAuditFindings errors = [ThrottlingException 429, ValidationException 400]; StartTime/EndTime are @required Timestamp httpQuery members.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture application-signals-audit-findings.
2. At step task#2, call ListAuditFindings with AuditTargets set and a window whose StartTime is strictly after EndTime (the fixture uses StartTime 2026-09-06T02:00:00Z, EndTime 2026-09-05T23:13:20Z).
3. Observe HTTP 400 ValidationException with body $.message == "Start time cannot be later than the end time".
4. AWS instead answers 400 with $.message == "Invalid start time <StartTime> and end time <EndTime> provided: start time must be before end time", echoing the request's own timestamps.
5. Also send StartTime == EndTime: AWS rejects it (start must be strictly before end); confirm the emulator rejects it with the same AWS wording.
