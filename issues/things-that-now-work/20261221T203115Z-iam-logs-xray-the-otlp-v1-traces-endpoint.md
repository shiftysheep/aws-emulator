Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__logs__xray.otlp-export-without-log-group-write-rejected iam__logs__xray.otlp-export-without-put-trace-segments-denied iam__logs__xray.otlp-signed-span-lands-in-header-named-log-group
Issue-Key: iam__logs__xray.otlp-export-without-log-group-write-rejected|run#18|AssertionError|assert got == (400, "InvalidRequestException", expected), f"export without log write: {got!r}"
Issue-Key: iam__logs__xray.otlp-export-without-put-trace-segments-denied|_status_message#20|AssertionError|assert raw[:1] == b"\x12", f"refusal body is not a Status with a message field: {raw[:40]!r}"
Issue-Key: iam__logs__xray.otlp-signed-span-lands-in-header-named-log-group|run#20|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.xray#AWSXRay
Issue-Commit: 854e795800d59204974f83fe0339ca1339833c9d

# iam__logs__xray: the OTLP /v1/traces endpoint now answers but diverges on all three contracts — an export lacking logs:PutLogEvents is accepted 200, the AccessDenied body carries an extra status code field, and an accepted span never reaches the x-aws-log-group log group (3 causes)

> _Note: this issue was identified against the code base at commit `854e795800d59204974f83fe0339ca1339833c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
POST /v1/traces (OTLP trace export)

## Description
Three net-new behavioral root causes on X-Ray's OTLP trace endpoint (POST /v1/traces, CloudWatch Transaction Search custom log group: https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/CloudWatch-Transaction-Search-custom-log-group.html), grounded in the simparity-behavioral-aws-v1 replay against this checkout. All three must be closed before submitting. None of the three failing checks is marked OWNED/ALREADY FILED. The open issue 20261217T010516Z-iam-logs-xray-the-x-ray-otlp-trace-endpoint-post-v1.md describes the endpoint answering 501 NotImplemented — it no longer does: the endpoint now routes and answers 200, so what the endpoint does WITH the request is recorded here and that issue's symptom is not what this replay observes.

Cause 1 of 3 — an export whose caller may call xray:PutTraceSegments but is NOT allowed logs:PutLogEvents on the group named in x-aws-log-group is accepted with 200 instead of refused 400 InvalidRequestException.
AWS: recorded behavior only (the endpoint is not a Smithy operation; the authorization contract is documented at the Transaction Search custom-log-group reference above). The export is refused with HTTP 400, header x-amzn-errortype: InvalidRequestException, and a google.rpc.Status body whose message is the fixed sentence "The caller is not authorized to write to the log group in x-aws-log-group. Allow logs:PutLogEvents on the log group and log stream in the caller's identity-based policies, and retry." — the whole message is fixed text for this error class; nothing in it comes from the request. Nothing is written to the group.
Emulator: the same signed export answers 200 with an empty body — (200, None, b''). The log-group write permission of the signing identity is never consulted.
Why: a client developing least-privilege IAM for OTLP ingestion gets a false pass: the emulator says the export succeeded, so a policy that is missing logs:PutLogEvents looks correct and only fails in production. A client that handles InvalidRequestException to surface the missing grant never sees it.
Fix: the authorization step of the OTLP /v1/traces endpoint handler in the X-Ray crate — it must evaluate logs:PutLogEvents/logs:CreateLogStream for the caller's identity against the log group and stream named by x-aws-log-group / x-aws-log-stream BEFORE accepting the export, and refuse with 400 InvalidRequestException and that sentence.
Traces: iam__logs__xray.otlp-export-without-log-group-write-rejected.

Cause 2 of 3 — the refusal body for a caller lacking xray:PutTraceSegments is a google.rpc.Status carrying a leading code field, where AWS's body carries only the message field.
AWS: recorded behavior only. On a refusal the endpoint returns a google.rpc.Status whose serialization begins with field 2 (message, wire byte 0x12) — the status code field is not present in the body; the classification travels in the HTTP status (403) and in x-amzn-errortype (AccessDeniedException). The message is AWS's standard identity-based-policy denial sentence: "User: <caller's assumed-role ARN> is not authorized to perform: xray:PutTraceSegments because no identity-based policy allows the xray:PutTraceSegments action" — fixed text apart from the caller ARN, which is taken from the signing identity.
Emulator: the body begins b'\x08\x07\x12\xde\x01User: arn:aws:sts::...' — field 1 (code) = 7 is serialized ahead of the message, so a client decoding the documented body shape reads a Status whose first field is not the message.
Why: a consumer that parses the refusal body for the diagnosis (the OTLP collectors do) mis-parses it, or reads a status code AWS does not put there; the extra field also means the body is not byte-comparable with a recorded AWS refusal.
Fix: the refusal serializer for the OTLP /v1/traces endpoint in the X-Ray crate — emit the Status with the message field only.
Traces: iam__logs__xray.otlp-export-without-put-trace-segments-denied.

Cause 3 of 3 — an accepted (200) OTLP export never delivers its span as a log event into the log group named by x-aws-log-group.
AWS: recorded behavior only. A fully accepted export answers 200 with an EMPTY body and the span is written as one JSON log event into the group named by x-aws-log-group, in the stream named by x-aws-log-stream (and in no other stream), carrying traceId, spanId, name, kind rendered as 'SERVER' for kind 2, resource.attributes['service.name'], startTimeUnixNano and durationNano equal to end-start.
Emulator: the export is accepted, but no span event ever appears in the group: the check polls FilterLogEvents for the exported traceId with a 120 s budget and is killed at the 60 s per-check budget without ever seeing it, so no stream is created and no event delivered. (The 60 s figure is the runner's budget, not a requirement; what is filed is that the accepted span never lands.)
Why: the whole point of Transaction Search with a custom log group is that spans are queryable as log events. A client that exports spans and then reads them back through CloudWatch Logs gets an empty group forever, while the exporter reports success — the failure is silent in both directions.
Fix: the ingest path of the OTLP /v1/traces endpoint handler in the X-Ray crate — decode the resourceSpans payload and write one event per span into the named log group/stream (creating the stream), rendering kind, resource attributes, startTimeUnixNano and durationNano as above.
Traces: iam__logs__xray.otlp-signed-span-lands-in-header-named-log-group.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout, service heading `iam__logs__xray`; 0/3 passed.

Cause 1 — iam__logs__xray.otlp-export-without-log-group-write-rejected [mismatch]:
AssertionError: export without log write: (200, None, b'')
Expected (AWS): (400, 'InvalidRequestException', "The caller is not authorized to write to the log group in x-aws-log-group. Allow logs:PutLogEvents on the log group and log stream in the caller's identity-based policies, and retry."). The control role (xray:PutTraceSegments + logs:CreateLogStream/logs:PutLogEvents on the group) is accepted 200 by the emulator, so the 200 is not a blanket accept-everything — the log-write grant is simply not evaluated.

Cause 2 — iam__logs__xray.otlp-export-without-put-trace-segments-denied [mismatch]:
AssertionError: refusal body is not a Status with a message field: b'\x08\x07\x12\xde\x01User: arn:aws:sts::000000000000:ass'
Expected (AWS): the body starts at field 2 (0x12) with the message "User: <assumed-role ARN> is not authorized to perform: xray:PutTraceSegments because no identity-based policy allows the xray:PutTraceSegments action"; HTTP 403 with x-amzn-errortype: AccessDeniedException. (The account id and role name in the quoted bytes are this run's values, not part of the requirement.)

Cause 3 — iam__logs__xray.otlp-signed-span-lands-in-header-named-log-group [mismatch]: Error: Check timed out after 60.0s. The signed export is accepted 200 with an empty body; the subsequent poll of FilterLogEvents on the x-aws-log-group group for the exported traceId (120 s budget in the check) never returns the span, and DescribeLogStreams would have to report exactly the x-aws-log-stream name.

## Steps to Reproduce
1. Boot the emulator from this checkout. CreateLogGroup G.
2. Create an IAM role allowing xray:PutTraceSegments and logs:CreateLogStream+logs:PutLogEvents on G (and G:*), AssumeRole it, and POST a SigV4-signed (service 'xray') OTLP JSON payload with one resourceSpans span to <xray endpoint>/v1/traces with headers Content-Type: application/json, x-aws-log-group: G, x-aws-log-stream: S. Observed: 200 with empty body. Then poll FilterLogEvents on G for the exported traceId: no event ever arrives (AWS: one JSON span event in stream S, kind 'SERVER', durationNano = end-start).
3. Repeat step 2 with a role allowing only xray:PutTraceSegments (no logs:PutLogEvents). Observed: 200, empty body. AWS: 400 / x-amzn-errortype InvalidRequestException with the "The caller is not authorized to write to the log group in x-aws-log-group..." sentence.
4. Repeat step 2 with a role allowing only the logs writes (no xray:PutTraceSegments). Observed: 403 whose body begins 0x08 0x07 (code=7) before the message. AWS: the body begins 0x12 (message only).
5. Re-replay the check ids in trace_ids.
