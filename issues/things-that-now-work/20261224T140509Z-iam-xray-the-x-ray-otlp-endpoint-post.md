Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-call-with-bearer-token iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-put-trace-segments
Issue-Key: iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-call-with-bearer-token|_accepted#13|Timeout|time.sleep(min(2 ** attempt, 45))
Issue-Key: iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-put-trace-segments|_accepted#13|Timeout|time.sleep(min(2 ** attempt, 45))
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.xray#AWSXRay
Issue-Commit: ea1a63388f2a191f50a43fe2477aea020a90f590

# iam__xray: the X-Ray OTLP endpoint POST /v1/traces never accepts an X-Ray API-key bearer token, so neither the accepted export nor the 403 naming xray:CallWithBearerToken is ever produced

> _Note: this issue was identified against the code base at commit `ea1a63388f2a191f50a43fe2477aea020a90f590`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTraceSegments

## Description
Cause 1 of 1: the OTLP ingest route POST /v1/traces does not honour the documented X-Ray API-key bearer-token path, so a span export authenticated with 'Authorization: Bearer <ServiceCredentialSecret>' never reaches a verdict — neither the accepted 200 nor the per-action 403.

AWS: recorded behavior only — this is an HTTP route, not a modeled Smithy operation, so the model states nothing about it (reference: https://docs.aws.amazon.com/xray/latest/devguide/xray-opentelemetry-bearer-token.html). A POST to https://xray.<region>.amazonaws.com/v1/traces carrying 'Authorization: Bearer <ServiceCredentialSecret>' of an IAM service-specific credential minted for ServiceName xray.amazonaws.com, the headers x-aws-log-group / x-aws-log-stream, and an OTLP JSON resourceSpans body, is accepted with HTTP 200 and an EMPTY body when the key's user is allowed both xray:CallWithBearerToken and xray:PutTraceSegments; the exported span is then written into the log group and stream named by those headers (filter_log_events returns it, with the span's own name). When the key's user is missing one of those actions the POST is refused with HTTP 403 whose body is a protobuf google.rpc.Status carrying only field 2 (message) and whose message is 'User: <the key user's ARN> is not authorized to perform: xray:CallWithBearerToken because no identity-based policy allows the xray:CallWithBearerToken action' (and the same sentence with xray:PutTraceSegments for the other leg). The fixed text is 'User: ' / ' is not authorized to perform: ' / ' because no identity-based policy allows the ' / ' action'; the variable parts are the user ARN taken from the presented key and the action name taken from the permission actually missing. The refused span is never written to the log stream, and after the missing action is granted the very same key's export is accepted with 200 and its span does land in the stream.

Emulator: neither check ever gets past the first, positive export. Both are killed at the 60s budget inside the ingest retry loop. That loop returns on HTTP 200 and aborts at once on any status >= 500 ('the endpoint answered server error <status>'), so what the emulator answers to a bearer-token POST is a non-2xx status below 500, retried with exponential backoff (1, 2, 4, 8, 16, 32s) until the budget is gone; the alternative reading — a 200 whose span never appears in the x-aws-log-group stream within the 180s poll — is equally the emulator's and equally unreachable inside the budget. Hypothesis: the front door treats a request whose Authorization header is 'Bearer ...' rather than a SigV4 'AWS4-HMAC-SHA256 ...' as unauthenticated and refuses it before the OTLP route is reached.

Why: an OpenTelemetry exporter configured with an X-Ray API key — the documented bearer-token export path — can never deliver a span, and because the refusal is neither a 200 nor an AccessDenied naming the missing action, a client cannot tell a missing xray:CallWithBearerToken grant from an endpoint that does not serve bearer tokens at all. The log-group destination behavior (spans landing in the group/stream named by the request headers, refused spans landing nowhere) is likewise unobservable.

Fix: the X-Ray OTLP ingest route for POST /v1/traces — its bearer-token authentication against IAM service-specific credentials issued for xray.amazonaws.com, its authorization of xray:CallWithBearerToken and xray:PutTraceSegments (HTTP 403 with a google.rpc.Status message body in AWS's wording), and the delivery of accepted spans to the x-aws-log-group / x-aws-log-stream destination.

Traces: iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-call-with-bearer-token and iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-put-trace-segments. Open issue 20261217T010516Z-iam-logs-xray-the-x-ray-otlp-trace-endpoint-post-v1.md records the SigV4-signed legs of this endpoint answering HTTP 501 NotImplemented; it does not carry these two checks' replay keys, and these bearer-token legs no longer observe a 501 (a 5xx would have aborted their retry loop immediately instead of timing out).

## Evidence
Expected (AWS): POST /v1/traces with 'Authorization: Bearer <X-Ray API key>', x-aws-log-group/<group>, x-aws-log-stream/<stream> and an OTLP resourceSpans JSON body -> HTTP 200 with an empty body for a user holding xray:CallWithBearerToken + xray:PutTraceSegments, and the span readable from that log stream; HTTP 403 with a google.rpc.Status message 'User: <arn> is not authorized to perform: xray:CallWithBearerToken because no identity-based policy allows the xray:CallWithBearerToken action' for a user missing that action, with no span written.

Actual (emulator): the positive export is never accepted. Suite report: [mismatch] iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-call-with-bearer-token — 'Error: Check timed out after 60.0s'; [mismatch] iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-put-trace-segments — 'Error: Check timed out after 60.0s'. The retry loop that consumed the budget exits on 200 and raises on >= 500, so the answered status is a non-2xx below 500.

## Steps to Reproduce
1. CreateLogGroup <group> and read its ARN from DescribeLogGroups.
2. CreateUser, PutUserPolicy allowing xray:CallWithBearerToken + xray:PutTraceSegments on * plus logs:CreateLogStream/logs:PutLogEvents on <group ARN>:*, then CreateServiceSpecificCredential(UserName, ServiceName='xray.amazonaws.com', CredentialAgeDays=1) and keep ServiceCredentialSecret.
3. POST an OTLP JSON body {resourceSpans:[...]} to https://xray.<region>.amazonaws.com/v1/traces with headers Content-Type: application/json, Authorization: Bearer <secret>, x-aws-log-group: <group>, x-aws-log-stream: allowed. Expected HTTP 200 with an empty body; observed a non-2xx below 500, so the export is retried until the check's budget expires.
4. Repeat with a second user whose policy omits xray:CallWithBearerToken (and, in the twin check, omits xray:PutTraceSegments): expected HTTP 403 whose protobuf google.rpc.Status message names the missing action, and no span in the stream.
5. Grant the missing action to that user and repeat the POST: expected HTTP 200 and the later span present in the log stream while the refused span is absent.
