Issue-Source: trace-sweep-divergence
Issue-Trace: create-access-point-name-past-modelled-maximum
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-access-point-name-past-modelled-maximum s3control-get-access-point-policy-name-length-edge
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|CreateAccessPoint|4xx->4xx|$.ErrorResponse.Error.URI
Issue-Key: s3control|GetAccessPointPolicy|4xx->4xx|$.ErrorResponse.Error.URI
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 5992addd8e58f0c1865e43f00a9b3719b3ebfefa

# s3control InvalidURI responses echo the raw request path including the /v20180820 prefix

> _Note: this issue was identified against the code base at commit `5992addd8e58f0c1865e43f00a9b3719b3ebfefa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessPoint

## Description
The `<URI>` member of an S3 Control `InvalidURI` error names the RESOURCE-relative URI that failed to parse — the path with the `/v20180820` API-version stage prefix stripped and with no leading slash (e.g. `accesspoint/<name>`, `accesspoint/<name>/policy`, `storagelens/<id>`). The emulator instead copies the raw HTTP request target verbatim, so the member comes back as `/v20180820/accesspoint/<name>`. The status, code and message are right; only the member's value is constructed wrongly, and it is wrong the same way everywhere a body IS emitted. This bundle collects 2 causes of that one fault.

Cause 1 of 2: CreateAccessPoint with a Name past the modeled maximum.
AWS: Smithy: CreateAccessPoint uri PUT /v20180820/accesspoint/{Name}, Name @httpLabel @length(min 3, max 255); the service models no errors, so the error contract is recorded behavior only. Recording: 400, Code `InvalidURI`, Message "Couldn't parse the specified URI.", `<URI>` = `accesspoint/<the name from the request path>` — fixed text is the `accesspoint/` segment, the name is the value taken from the request.
Emulator: 400 with the correct code and message but `<URI>` = `/v20180820/accesspoint/<name>` — a leading slash plus the stage prefix that AWS never includes.
Why: a client that logs, parses or re-derives the resource from `<URI>` (which is the member's only purpose) gets a path that does not identify an S3 Control resource; string comparisons against the resource URI it sent fail.
Fix: the s3control error serializer's URI member construction — strip the `/v20180820` stage prefix and the leading slash when populating `Error/URI`.
Traces: create-access-point-name-past-modelled-maximum#task#2

Cause 2 of 2: GetAccessPointPolicy with a Name at the access-point name length edge.
AWS: Smithy: GetAccessPointPolicy uri GET /v20180820/accesspoint/{Name}/policy, Name @httpLabel; no modeled errors. Recorded behavior only: 400, Code `InvalidURI`, Message "Couldn't parse the specified URI.", `<URI>` = `accesspoint/<name>/policy`.
Emulator: `<URI>` = `/v20180820/accesspoint/<name>/policy`.
Why/Fix: as cause 1 — the same serializer, so a sub-resource suffix is preserved correctly but the prefix still leaks.
Traces: s3control-get-access-point-policy-name-length-edge#task#6 (cluster also covers task#7 and task#8 of the same fixture)

## Evidence
Replay of trace set simparity-wire-aws-v1, 2 clusters, both service=s3control, both differing only in $.ErrorResponse.Error.URI.
1) create-access-point-name-past-modelled-maximum#task#2 (cluster also covers task#3): expected URI 'accesspoint/sim2real-probe-s3c-nm-past-<...>'; got '/v20180820/accesspoint/sim2real-probe-s3c-nm-past-<...>'. Status 400, Code and Message matched.
2) s3control-get-access-point-policy-name-length-edge#task#6 (cluster also covers task#7, task#8): expected URI 'accesspoint/<name>/policy'; got '/v20180820/accesspoint/<name>/policy'.

## Steps to Reproduce
1. Boot the emulator and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Fixture create-access-point-name-past-modelled-maximum, step task#2: PUT /v20180820/accesspoint/<name longer than 255 characters> on the {AccountId}. host. Read Error/URI out of the 400 <ErrorResponse> and compare it with the recorded value.
3. Fixture s3control-get-access-point-policy-name-length-edge, step task#6: GET /v20180820/accesspoint/<overlong name>/policy and compare Error/URI the same way.
