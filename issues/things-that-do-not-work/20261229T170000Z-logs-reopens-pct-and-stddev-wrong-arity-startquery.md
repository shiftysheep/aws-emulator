Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-pct-without-a-percent-rejected logs.insights-stddev-without-a-field-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-pct-without-a-percent-rejected|run#25|AssertionError|assert (code, message) == ("MalformedQueryException", _service_text(core, message)), (
Issue-Key: logs.insights-stddev-without-a-field-rejected|run#23|AssertionError|assert (code, message) == ("MalformedQueryException", _wrapped(detail, message)), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# logs: REOPENS — pct() and stddev() wrong-arity StartQuery refusals still read "Too Few Arguments ([s,e])" instead of "Query cannot be compiled"

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
REOPENS 20261207T114511Z-logs-insights-startquery-3-net-new-causes-wrong.md: its fix left the call refused.

That issue's Cause 1 required every wrong-arity Logs Insights function call to be refused with the compile-failure sentence. Two more aggregate functions still carry the emulator's own arity wording, so the cause is not closed for the whole arity table.

Cause 1 of 1: a wrong-arity aggregate call is refused with emulator-authored arity text.
AWS: StartQuery refuses a query whose aggregate is invoked with the wrong argument count with MalformedQueryException, HTTP 400, and the message `Query cannot be compiled` followed by the service trailer `(Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)`. Fixed text: `Query cannot be compiled` plus the trailer words `Service: AWSLogs`, `Status Code: 400`, `Error Code: MalformedQueryException`, `Proxy: null`; the only variable part is the request id. Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328): StartQuery errors include MalformedQueryException (client, httpError 400); a refused StartQuery returns no queryId.
Emulator: the code is MalformedQueryException but the message is `Too Few Arguments ([<start>,<end>])` plus the same trailer — `stats pct(lat) as p50` answered `Too Few Arguments ([87,101]) (Service: AWSLogs; Status Code: 400; ...)` and `stats stddev() as spread` answered `Too Few Arguments ([88,105]) (...)`. The bracketed span is invented for a class of error AWS does not report positionally.
Why: a client matching on the compiler's sentence (or showing it to a user) sees a diagnostic AWS never emits, and the two functions behave differently from abs/earliest/latest/sortsFirst, which were corrected.
Fix: the Logs Insights query-compiler arity check in the StartQuery handler's validation — the compile-failure sentence must be emitted for every function in the arity table, including pct and stddev.
Traces: logs.insights-pct-without-a-percent-rejected, logs.insights-stddev-without-a-field-rejected.

## Evidence
Expected (AWS): ('MalformedQueryException', 'Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)') for both `stats pct(lat) as p50` and `stats stddev() as spread`.
Actual (emulator): "'stats pct(lat) as p50' answered 'MalformedQueryException' 'Too Few Arguments ([87,101]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: 954ff0cf-9c1e-49d2-9e29-d3748d0bd1d6; Proxy: null)'" and "'stats stddev() as spread' answered 'MalformedQueryException' 'Too Few Arguments ([88,105]) (...)'".

## Steps to Reproduce
1. logs:CreateLogGroup + CreateLogStream, PutLogEvents with a numeric field (lat / size).
2. Confirm the well-formed form works: StartQuery `stats pct(lat, 50) as p50, pct(lat, 90) as p90` and `stats stddev(size) as spread` complete.
3. StartQuery `stats pct(lat) as p50` — refused MalformedQueryException but with `Too Few Arguments ([87,101])` instead of `Query cannot be compiled`.
4. StartQuery `stats stddev() as spread` — same divergence with span `[88,105]`.
