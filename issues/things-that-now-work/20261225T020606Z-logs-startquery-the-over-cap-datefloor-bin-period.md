Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-datefloor-period-past-its-unit-cap-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-datefloor-period-past-its-unit-cap-rejected|run#10|AssertionError|assert (code, message) == ("MalformedQueryException", want), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 9f4367b367b4d8809ae584763be906c4102ad9b1

# logs StartQuery: the over-cap datefloor/bin period refusal ends with an "Use bin(<fraction><unit>) instead" suffix instead of AWS's "Use a larger time unit to express this duration."

> _Note: this issue was identified against the code base at commit `9f4367b367b4d8809ae584763be906c4102ad9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Cause 1 of 1: CloudWatch Logs Insights refuses a datefloor()/bin() period that exceeds the cap of its time unit, but the emulator ends the refusal message with a different sentence than AWS does.

AWS: StartQuery compiles the query before it schedules anything. datefloor(@timestamp, <n><unit>) caps the period at 60 for the `s` unit and 60 for the `m` unit (docs: CWL_QuerySyntax-operations-functions). A period one past the cap is refused with HTTP 400 and error code MalformedQueryException (Smithy: StartQuery errors include MalformedQueryException, client error, httpError 400), and the message is the compile-error template:
  "Compile Error - Invalid bin(\ufdeftimestamp, <n><unit>): value exceeds the maximum for <unit> (<cap>). Use a larger time unit to express this duration. (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <uuid>; Proxy: null)"
Fixed text: "Compile Error - Invalid bin(", "): value exceeds the maximum for ", ". Use a larger time unit to express this duration.", and the " (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: ...; Proxy: null)" framing. Variable parts taken from the request and the unit table: the field reference (rendered with the @ of @timestamp as code point U+FDEF), the requested period and unit, the unit's cap, and the per-request request id. Note that AWS reports the function as bin() even when the query wrote datefloor().

Emulator: the status (400), the error code (MalformedQueryException) and the whole head of the message are right, but the trailing remediation sentence is re-authored as a computed conversion. For 'fields k, datefloor(@timestamp, 61s) as floored' the emulator answers "... value exceeds the maximum for s (60). Use bin(1.0166666666666666m) instead." where AWS answers "... value exceeds the maximum for s (60). Use a larger time unit to express this duration." The emulator is dividing the requested period by the next unit and printing the raw float; AWS never names a replacement period at all.

Why: a client that matches on, logs or surfaces the compile-error text gets a message AWS never emits, and the float it contains is environment-derived noise (1.0166666666666666m) rather than AWS's fixed guidance. Query-authoring tools that parse the remediation sentence to suggest a correction will key off a sentence shape that does not exist on AWS.

Fix: the Insights query compiler's period-validation refusal in the logs service — the place that formats the "value exceeds the maximum for <unit> (<cap>)" compile error for bin()/datefloor() must emit AWS's fixed trailing sentence rather than deriving a converted period.

Context: fixed issue 20261217T032104Z-logs-7-net-new-causes-startquery-accepts-semantically.md made StartQuery refuse the over-cap datefloor period at all; the refusal now happens, only its remediation sentence diverges, so this is the residual wording cause and not a re-opening of that acceptance defect.

Traces: logs.insights-datefloor-period-past-its-unit-cap-rejected.

## Evidence
Check logs.insights-datefloor-period-past-its-unit-cap-rejected, assertion at line 125:
  expected ('MalformedQueryException', 'Compile Error - Invalid bin(\ufdeftimestamp, 61s): value exceeds the maximum for s (60). Use a larger time unit to express this duration. (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <uuid>; Proxy: null)')
  got      ('MalformedQueryException', 'Compile Error - Invalid bin(\ufdeftimestamp, 61s): value exceeds the maximum for s (60). Use bin(1.0166666666666666m) instead. (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <uuid>; Proxy: null)')
Status code 400 and error code MalformedQueryException match; only the trailing remediation sentence diverges. The request id in the quoted text is per-run and is not part of the requirement.

## Steps to Reproduce
1. logs.create_log_group(logGroupName=<group>) and create_log_stream(logStreamName='ticks'); put one event.
2. logs.start_query(logGroupName=<group>, startTime=<t0>, endTime=<t1>, queryString='fields k, datefloor(@timestamp, 61s) as floored').
3. Observe the MalformedQueryException message: the emulator ends it with 'Use bin(1.0166666666666666m) instead.'; AWS ends it with 'Use a larger time unit to express this duration.'
4. Repeat with 61m: the same suffix divergence appears for the m unit.
