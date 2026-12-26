Issue-Source: trace-sweep-divergence
Issue-Trace: sfn-execution-trace-header-length-bounds
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sfn-execution-trace-header-length-bounds start-sync-execution-trace-header-bounds
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|DescribeExecution|2xx->2xx|$.traceHeader
Issue-Key: states|StartSyncExecution|2xx->2xx|$.traceHeader
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d

# states: traceHeader is never returned on execution describe and sync-start responses

> _Note: this issue was identified against the code base at commit `1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeExecution

## Description
The emulator accepts a traceHeader on execution start but never surfaces it again: neither the execution's describe response nor the synchronous-start response carries the traceHeader member back. 2 causes, both on service `states`.

Cause 1 of 2 — DescribeExecution omits `traceHeader` (fixture sfn-execution-trace-header-length-bounds, step task#9).
AWS: Smithy: DescribeExecutionOutput member `traceHeader` targets `com.amazonaws.sfn#TraceHeader`, a string with @length min 0 / max 256 and pattern `^\p{ASCII}*$`; the same member exists on StartExecutionInput. AWS echoes the X-Ray trace header the execution was started with, so describing an execution that was started with a traceHeader returns that member. Fixed shape: the member is present on the 200 response whenever the execution carries a trace header; its value is the header string taken verbatim from the start request (variable part — it is request data, not a constant), and it is absent only when no trace header was supplied. The fixture walks the modelled length bounds (0..256 ASCII), so the member must round-trip at the boundaries rather than be dropped.
Emulator: HTTP 200 with the expected shape otherwise, but `$.traceHeader` is missing from the response body entirely.
Why: a client that starts an execution with an X-Ray trace header and then reads it back from DescribeExecution to correlate the execution with its trace segment gets nothing, and cannot distinguish "started without a trace header" from "trace header dropped". Boundary tests of the 0..256 length constraint can never observe a value.
Fix: the DescribeExecution handler/serializer must project the execution record's stored trace header onto the output member; if the execution state does not retain it, StartExecution's state write is the other half.
Traces: sfn-execution-trace-header-length-bounds#task#9.

Cause 2 of 2 — StartSyncExecution omits `traceHeader` (fixture start-sync-execution-trace-header-bounds, step task#4).
AWS: Smithy: StartSyncExecutionInput and StartSyncExecutionOutput BOTH carry `traceHeader` targeting `TraceHeader` (@length 0..256, pattern `^\p{ASCII}*$`). The synchronous start echoes the trace header supplied in the request on its 200 response. Fixed shape: member present on the response whenever the request supplied one; value is the request's header string (variable part).
Emulator: HTTP 200, `$.traceHeader` missing from the response body.
Why: an Express workflow caller that passes a trace header to StartSyncExecution and expects it echoed for trace correlation has no way to confirm the header was honoured, and the modelled request/response symmetry is broken.
Fix: the StartSyncExecution handler/serializer — copy the validated input traceHeader onto the output.
Traces: start-sync-execution-trace-header-bounds#task#4.

No open issue covers these. The open `states` issue 20261218T052731Z-states-step-functions-jsonpath-and-intrinsic-evaluation-wrong-in concerns JSONPath/intrinsic evaluation inside Map inspection, not trace-header echo; the other open sfn issues concern task dispatch and service integrations.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 1485 steps total, 1466 passed, 19 mismatched, score 98.7%).

Cause 1 — DescribeExecution, sfn-execution-trace-header-length-bounds#task#9: status 200 expected and 200 actual; `$.traceHeader` missing (expected a shaped trace-header string, got None). Cluster affected_count 1.

Cause 2 — StartSyncExecution, start-sync-execution-trace-header-bounds#task#4: status 200 expected and 200 actual; `$.traceHeader` missing (expected a shaped trace-header string, got None). Cluster affected_count 1.

In both cases every other asserted member of the response matched, so the divergence is exactly the absent traceHeader member, not a broader response-shape fault.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture sfn-execution-trace-header-length-bounds, step task#9 — start an execution supplying a traceHeader at the modelled length bounds, then call DescribeExecution on the returned executionArn and inspect `traceHeader` in the 200 body.
3. Cause 2: replay fixture start-sync-execution-trace-header-bounds, step task#4 — call StartSyncExecution with a traceHeader in the request and inspect `traceHeader` in the 200 body.
4. Both responses are 200 but omit the member; AWS returns it echoing the supplied header.
