Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__interconnect.refused-get-environment-recorded-with-error-code-beside-admitted-one
Issue-Key: cloudtrail__interconnect.refused-get-environment-recorded-with-error-code-beside-admitted-one|run#12|KeyError|admitted_id = admitted["ResponseMetadata"]["RequestId"]
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.interconnect#Interconnect
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# cloudtrail__interconnect: Interconnect responses carry no x-amzn-RequestId, so ResponseMetadata.RequestId is absent on every success and every refusal

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEnvironment

## Description
Cause 1 of 1: the Interconnect surface serves no request id, so a caller cannot correlate a call with its CloudTrail record.

AWS: Interconnect is an awsJson1_0 (and rpcv2Cbor) service — Smithy: com.amazonaws.interconnect#Interconnect, version 2022-07-26, sdkId Interconnect, sigv4Name interconnect, common errors AccessDeniedException / ConflictException / InterconnectClientException / InterconnectServerException / InterconnectValidationException / ResourceNotFoundException / ServiceQuotaExceededException / ThrottlingException. The request id is not a modelled member; it is a protocol-level response header: recorded behavior shows every AWS response — a 200 and a modelled 4xx alike — carries `x-amzn-RequestId`, which botocore surfaces as `response["ResponseMetadata"]["RequestId"]` on a success and `exc.response["ResponseMetadata"]["RequestId"]` on a ClientError. The recording shows that value is a lowercase UUID of the form `[0-9a-f]{8}-([0-9a-f]{4}-){3}[0-9a-f]{12}`, distinct per call (the admitted GetEnvironment and the refused one get different ids), and that the same value is the `requestID` of the CloudTrail management event the call produces (eventSource `interconnect.amazonaws.com`). The id VALUE is a per-run value and is NOT a requirement; the PRESENCE of the header, its per-call uniqueness, and its form are.

Emulator: no Interconnect response carries the header at all. The replayed check died at `admitted_id = admitted["ResponseMetadata"]["RequestId"]` for a 200 GetEnvironment with `KeyError: 'RequestId'`. A replayed ListEnvironments 200 in the same run came back with `ResponseMetadata: {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.0', 'content-length': '364', 'date': '...'}, 'RetryAttempts': 0}` — content-type, content-length and date are the only headers emitted and there is no `RequestId` key, so this is the whole surface's response framing, not one operation. The refusal path has the same hole: reading `exc.response["ResponseMetadata"]["RequestId"]` after a refused GetEnvironment has nothing to read.

Why: a client that logs, traces or retries by request id gets nothing to log, and any workflow that joins an API call to its audit record — the normal way a caller proves which call a CloudTrail event or an AWS Support case belongs to — cannot be written against the emulator. Generic SDK middleware (retry logging, tracing, X-Ray) silently loses its correlation key, and the whole CloudTrail-correlation class of behavior is unreachable: the check can never get as far as asserting that the refused GetEnvironment's event history record carries errorCode `UnknownError` / errorMessage `An unknown error occurred` while the admitted call's record carries none.

Fix: the service's response framing — the shared serializer/middleware that writes response headers for this crate's operations (services/service-com-amazonaws-interconnect-interconnect), on both the success path and the modelled-error path — must emit `x-amzn-RequestId` with a freshly generated lowercase UUID per request, and the CloudTrail event recorded for that call must report the same id as its requestID.

Traces: cloudtrail__interconnect.refused-get-environment-recorded-with-error-code-beside-admitted-one (KeyError: 'RequestId' at `admitted_id = admitted["ResponseMetadata"]["RequestId"]`, on the 200 GetEnvironment, before any audit assertion runs).

## Evidence
Expected: every Interconnect response, success or refusal, carries an `x-amzn-RequestId` header whose value is a lowercase UUID unique to that call, so botocore exposes `ResponseMetadata.RequestId`; the CloudTrail management event for the call (eventSource interconnect.amazonaws.com, eventName GetEnvironment, readOnly true) reports the same value as its requestID.
Actual: the header is absent on the whole surface. GetEnvironment 200 → `admitted["ResponseMetadata"]["RequestId"]` raises `KeyError: 'RequestId'` (run.py line 462 → check file line 90). ListEnvironments 200 ResponseMetadata observed in the same run: {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.0', 'content-length': '364', 'date': 'Tue, 29 Dec 2026 14:00:13 GMT'}, 'RetryAttempts': 0} — no RequestId key and no x-amzn-requestid header. The same hole applies to the refused GetEnvironment, so neither the admitted nor the refused call can be correlated with event history.

## Steps to Reproduce
1. ic = boto3.client('interconnect'); env_id = sorted(e['environmentId'] for p in ic.get_paginator('list_environments').paginate() for e in p['environments'])[0].
2. resp = ic.get_environment(id=env_id) — 200.
3. Read resp['ResponseMetadata']['RequestId'] → KeyError: 'RequestId'.
4. Inspect resp['ResponseMetadata']['HTTPHeaders'] — only content-type, content-length and date; x-amzn-requestid is absent.
5. Refuse a call: try ic.get_environment(id='sim2real-noenv-<unique>') and read exc.response['ResponseMetadata']['RequestId'] — likewise absent, so the refused call has no id of its own distinct from the admitted call's.
6. Consequently no CloudTrail lookup_events(LookupAttributes=[{'AttributeKey':'EventName','AttributeValue':'GetEnvironment'}]) record can be joined to either call by requestID.
