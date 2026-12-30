Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__s3outposts.list-endpoints-event-records-its-request-id-and-an-empty-signature-version cloudtrail__s3outposts.delete-endpoint-on-an-absent-outpost-rejected-and-audited cloudtrail__s3outposts.sigv4a-signed-list-outposts-with-s3-is-served-and-audited
Issue-Key: cloudtrail__s3outposts.list-endpoints-event-records-its-request-id-and-an-empty-signature-version|run#5|KeyError|request_id = listed["ResponseMetadata"]["RequestId"]
Issue-Key: cloudtrail__s3outposts.delete-endpoint-on-an-absent-outpost-rejected-and-audited|run#15|KeyError|request_id = exc.response["ResponseMetadata"]["RequestId"]
Issue-Key: s3outposts|ListOutpostsWithS3|UnknownService
Issue-Finder-Service: com.amazonaws.s3outposts#S3Outposts
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.s3outposts#S3Outposts
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# cloudtrail__s3outposts: 2 net-new causes — S3Outposts responses carry no request id, and a SigV4A-signed request is refused as UnknownService

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEndpoints

## Description
Two independent net-new root causes found replaying the cloudtrail__s3outposts audit checks against the emulator. Both are in the S3 on Outposts request path; neither is covered by the one open s3outposts issue (20261029T191652Z-s3outposts-resourcenotfoundexception-for-an-unresolvable-outpostid-carries-a-descriptive.md), which is only about the ResourceNotFoundException *message* for an unresolvable OutpostId — that message assertion passed in this sweep.

Cause 1 of 2: S3Outposts responses carry no request id, so ResponseMetadata has no RequestId (on both served and refused calls).
AWS: S3Outposts is a restJson1 service (Smithy: sdkId S3Outposts, protocols [restJson1], authSchemes [sigv4]; operations ListEndpoints GET /S3Outposts/ListEndpoints, DeleteEndpoint DELETE /S3Outposts/DeleteEndpoint). Every AWS response — 2xx and error alike — carries a request-id header (x-amzn-RequestId / x-amz-request-id), which botocore surfaces as response["ResponseMetadata"]["RequestId"]. Its value is a lowercase UUID of the form 8-4-4-4-12 hex (recorded behavior: the checks match it against ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$). The id itself is per-call; its PRESENCE and its shape are the requirement. The same id is the correlation key CloudTrail records as the event's requestID field.
Emulator: the response headers returned for S3Outposts contain only content-type, content-length and date (see the recorded refusal dump in the iam checks: {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '16', 'date': ...}}). No request-id header is emitted, so ResponseMetadata has no 'RequestId' key at all and the client raises KeyError: 'RequestId' — on the 200 from ListEndpoints and on the 404 ResourceNotFoundException from DeleteEndpoint alike.
Why: a client cannot read the request id of any S3Outposts call. Support escalation, request/response logging and retry bookkeeping all lose their handle, and nothing can be correlated with its CloudTrail record, because the audit record is matched on requestID. Code reading ResponseMetadata["RequestId"] — including the AWS SDKs' own retry/telemetry paths — crashes with KeyError rather than reading an id.
Fix: the S3Outposts response serialization / the shared HTTP response layer that builds ResponseMetadata headers for this service — a request id must be minted per request and emitted on every response, success and error, and the same id must be the one CloudTrail records as requestID. The same defect has been filed for two other services (20261229T114228Z-cloudtrail-identitystore-... and 20261229T120718Z-autoscaling-plans-cloudtrail-...); if the header is emitted by a shared layer, those may share a fix, but this one is grounded in S3Outposts replays and must be confirmed there.
Traces: cloudtrail__s3outposts.list-endpoints-event-records-its-request-id-and-an-empty-signature-version (KeyError: 'RequestId' at the 200 from ListEndpoints), cloudtrail__s3outposts.delete-endpoint-on-an-absent-outpost-rejected-and-audited (KeyError: 'RequestId' at the 404 ResourceNotFoundException from DeleteEndpoint; the code, message and status assertions before it passed).

Cause 2 of 2: a SigV4A-signed (AWS4-ECDSA-P256-SHA256) request is not routed to S3Outposts and is refused as UnknownService.
AWS: the request is an ordinary ListOutpostsWithS3 call (Smithy: GET /S3Outposts/ListOutpostsWithS3, no modeled errors of its own; service authSchemes [sigv4]) differing only in its Authorization scheme: it carries 'AWS4-ECDSA-P256-SHA256 ...' plus an X-Amz-Region-Set header instead of 'AWS4-HMAC-SHA256'. AWS serves it: recorded behavior is HTTP 200 with an Outposts list. The service to dispatch to is determined by the endpoint/Host the request was sent to, not by the HMAC credential scope.
Emulator: the call is refused with error code 'UnknownService' and message 'could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)'. Fixed text of that message is the whole sentence; it names no value from the request. The emulator's router therefore never reaches the S3Outposts handler. Hypothesis: the router extracts the target service only from an 'AWS4-HMAC-SHA256 Credential=<key>/<date>/<region>/<service>/aws4_request' Authorization header and does not recognise the ECDSA-P256 variant (whose Authorization value also carries Credential=, but without the region component), and its Host-header fallback does not fire.
Why: any SDK or client configured with signature_version='v4a' — the default for several multi-region/global flows — cannot call S3Outposts at all. A correctly signed request is answered with a non-AWS error code that no S3Outposts caller models, instead of the 200 AWS returns.
Fix: the request router's service-resolution step (the code that derives the target service from the SigV4 credential scope / X-Amz-Target / Host), which must accept the AWS4-ECDSA-P256-SHA256 scheme and fall back to the Host header, so the request lands on the S3Outposts ListOutpostsWithS3 handler.
Traces: cloudtrail__s3outposts.sigv4a-signed-list-outposts-with-s3-is-served-and-audited (botocore.exceptions.ClientError: An error occurred (UnknownService) when calling the ListOutpostsWithS3 operation).

## Evidence
Cause 1 — expected: every S3Outposts response carries a request-id header so botocore exposes ResponseMetadata.RequestId as a lowercase 8-4-4-4-12 UUID. Actual: HTTPHeaders are only {'content-type': 'application/json', 'content-length': '16', 'date': '...'}; ResponseMetadata = {'HTTPStatusCode': 200, 'HTTPHeaders': {...}, 'RetryAttempts': 0} with no RequestId key, so the check raises KeyError: 'RequestId' both after ListEndpoints returned 200 and after DeleteEndpoint was refused 404 ResourceNotFoundException.

Cause 2 — expected: a ListOutpostsWithS3 request signed 'AWS4-ECDSA-P256-SHA256' with X-Amz-Region-Set answers HTTP 200 with an Outposts list. Actual: botocore.exceptions.ClientError: An error occurred (UnknownService) when calling the ListOutpostsWithS3 operation: could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header).

## Steps to Reproduce
1. Boot the emulator. 2. Cause 1: with a normal SigV4 client, call s3outposts ListEndpoints and read response['ResponseMetadata']['RequestId'] -> KeyError; then call DeleteEndpoint(OutpostId='op-<17 hex>', EndpointId='<19 chars>') for an Outpost the account does not have and read exc.response['ResponseMetadata']['RequestId'] on the 404 ResourceNotFoundException -> KeyError. 3. Cause 2: build the s3outposts client with botocore Config(signature_version='v4a') and call ListOutpostsWithS3 -> ClientError (UnknownService) instead of HTTP 200.
