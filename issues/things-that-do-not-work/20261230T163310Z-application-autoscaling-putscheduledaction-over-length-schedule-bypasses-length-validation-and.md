Issue-Source: trace-sweep-divergence
Issue-Trace: applicationautoscaling-scheduled-action-schedule-and-timezone-length-edges
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: applicationautoscaling-scheduled-action-schedule-and-timezone-length-edges
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling|PutScheduledAction|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: bde679c7d453c29d68ae1074651a194ac54c6d24

# PutScheduledAction over-length Schedule bypasses length validation and returns a CRON parse message

> _Note: this issue was identified against the code base at commit `bde679c7d453c29d68ae1074651a194ac54c6d24`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScheduledAction

## Description
Cause 1 of 1: PutScheduledAction's Schedule expression is not length-checked before it is parsed, so an over-length schedule is reported as a CRON grammar error instead of AWS's validation-error-detected message.

AWS: Smithy model (com-amazonaws-applicationautoscaling-anyscalefrontendservice): PutScheduledAction.Schedule targets ResourceIdMaxLen1600 (@length min 1 max 1600, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$); modeled error ValidationException (client, httpError 400). The model does not state the 512-character ceiling on the schedule expression itself, so for that limit this is recorded behavior only: the recording shows AWS rejecting a Schedule whose expression body exceeds 512 characters with HTTP 400, __type ValidationException and the standard constraint-violation message
  "1 validation error detected: Value '<schedule>' at 'expression' failed to satisfy constraint: Member must have length less than or equal to 512"
Fixed text: "1 validation error detected: Value '", "' at 'expression' failed to satisfy constraint: Member must have length less than or equal to 512". Variable part: <schedule>, the request's Schedule value echoed verbatim (in the recording a cron(...) expression padded with '1's). The limit (512) and the member name ('expression') are part of the fixed rule, not per-run values. AWS performs this length check BEFORE attempting to parse the expression, so a too-long value never reaches the CRON parser.

Emulator: returns HTTP 400 with the correct __type, but the message is produced by its CRON parser instead:
  "Invalid schedule expression. Details: Invalid CRON expression: error at position 0, details: Illegal characters for this position: '111111...'"
The replay reports $.Message: value_mismatch on steps task#5, task#6 and task#7 of fixture applicationautoscaling-scheduled-action-schedule-and-timezone-length-edges (expected the "1 validation error detected: ... at 'expression' ... length less than or equal to 512" text, got the "Invalid schedule expression. Details: Invalid CRON expression ..." text). Status 400 and the error type itself agree; only the message diverges.

Why: clients and SDK error handling distinguish AWS's canonical constraint-violation message (which names the offending member and the numeric limit) from a syntax-level parse failure. A caller trimming or regenerating an over-long schedule reads the emulator's text and concludes the expression grammar is wrong rather than its length, and any assertion/log scrape keyed on "failed to satisfy constraint: Member must have length less than or equal to 512" or on the member name 'expression' finds nothing. The truncated, position-bearing parser output also leaks internal parser detail AWS never emits here.

Fix: PutScheduledAction's input validation in the application-autoscaling handler — the schedule-expression validation must apply the 512-character ceiling on the expression and emit the standard "1 validation error detected: Value '<schedule>' at 'expression' failed to satisfy constraint: Member must have length less than or equal to 512" ValidationException BEFORE the CRON/at/rate parser runs, so a too-long expression is never handed to the parser.

Traces: applicationautoscaling-scheduled-action-schedule-and-timezone-length-edges#task#5 (representative), and the same cluster's task#6 and task#7.

## Evidence
Fixture applicationautoscaling-scheduled-action-schedule-and-timezone-length-edges, step task#5 (PutScheduledAction), cluster key service=application-autoscaling|PutScheduledAction|status=400->400|keys=$.Message, affected_count 3 (task#5, task#6, task#7).

Expected (recorded AWS): HTTP 400, __type ValidationException, Message = "1 validation error detected: Value '<schedule>' at 'expression' failed to satisfy constraint: Member must have length less than or equal to 512" where <schedule> is the request's Schedule value echoed back.

Actual (emulator): HTTP 400, Message = "Invalid schedule expression. Details: Invalid CRON expression: error at position 0, details: Illegal characters for this position: '1111...'" (CRON parser output, truncated).

Status code matches; the error message text diverges, and the length constraint on the schedule expression is never enforced as such.

## Steps to Reproduce
1. Boot the emulator and replay fixture applicationautoscaling-scheduled-action-schedule-and-timezone-length-edges.
2. At step task#5, call PutScheduledAction with a valid ServiceNamespace/ResourceId/ScalableDimension/ScheduledActionName and a Schedule whose expression body exceeds 512 characters (e.g. cron( followed by >512 characters )).
3. Observe the response: expected HTTP 400 / ValidationException with "1 validation error detected: Value '<schedule>' at 'expression' failed to satisfy constraint: Member must have length less than or equal to 512"; the emulator instead returns the CRON parser's "Invalid schedule expression. Details: Invalid CRON expression: ..." message.
4. Steps task#6 and task#7 of the same fixture reproduce the same divergence for the other over-length schedule/timezone edges.
