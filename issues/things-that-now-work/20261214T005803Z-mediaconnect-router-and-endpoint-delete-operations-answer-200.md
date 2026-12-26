Issue-Source: trace-sweep-divergence
Issue-Trace: mediaconnect-destination-endpoint-registry-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediaconnect-destination-endpoint-registry-lifecycle mediaconnect-endpoint-registry-connect-disconnect mediaconnect-source-endpoint-registry-lifecycle mediaconnect-router-input-name-filtered-listing mediaconnect-router-output-batch-get mediaconnect-router-output-stop-while-standby
Issue-Shape-Id: com.amazonaws.mediaconnect#MediaConnect
Issue-Key: mediaconnect|DeregisterDestinationEndpoint|2xx->2xx|status
Issue-Key: mediaconnect|DeregisterSourceEndpoint|2xx->2xx|status
Issue-Key: mediaconnect|DeleteRouterInput|2xx->2xx|status
Issue-Key: mediaconnect|DeleteRouterOutput|2xx->2xx|status
Issue-Finder-Service: com.amazonaws.mediaconnect#MediaConnect
Issue-Trace-Services: com.amazonaws.mediaconnect#MediaConnect
Issue-Commit: c4902906fab6c184bef3dcc28153e11bd2a8533d

# mediaconnect: router and endpoint delete operations answer 200 instead of 202 Accepted

> _Note: this issue was identified against the code base at commit `c4902906fab6c184bef3dcc28153e11bd2a8533d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeregisterDestinationEndpoint

## Description
4 causes. Every asynchronous MediaConnect removal operation — the two endpoint deregistrations and the two router resource deletions — returns HTTP 200 where AWS returns 202 Accepted. The response body matches in all four cases; only the status line diverges.

Shared statement of the fault --
AWS: the recorded responses for DeregisterDestinationEndpoint, DeregisterSourceEndpoint, DeleteRouterInput and DeleteRouterOutput all carry status 202. That is the status a caller must treat as authoritative here: the operations are asynchronous teardowns (the modeled registration/state enums include the transient DEREGISTERING state for endpoints, and the Delete* outputs return a `state` member precisely so the caller can observe the resource winding down), so AWS acknowledges the request with 202 Accepted rather than reporting completion with 200. Note the on-disk Smithy model's `@http` trait on these four operations shows `code: 200` (e.g. com.amazonaws.mediaconnect#DeleteRouterInput `@http(method: "DELETE", uri: "/v1/routerInput/{Arn}", code: 200)`); the recorded wire behavior is 202 and the recording governs, so the emulator must serve 202 even though the model's declared code reads 200.
Emulator: all four return 200 with an otherwise-correct body (arn/name, and state for the router deletes).
Why: 202 versus 200 is the difference between "accepted, still tearing down" and "done". A client that keys on 202 to enter a poll-until-gone loop sees 200, concludes the resource is already gone, and skips the wait — then its next create of the same name, or its next read expecting a 404, races a resource that is still deregistering. SDK and IaC waiters built around the accepted-then-poll shape silently stop waiting.
Fix: the HTTP status wired into the DeregisterSourceEndpoint, DeregisterDestinationEndpoint, DeleteRouterInput and DeleteRouterOutput handlers' success responses — emit 202 for the acknowledged-asynchronous teardown instead of 200. The response bodies are already correct and need no change.

Cause 1 of 4: DeregisterDestinationEndpoint returns 200 where 202 is recorded. Fixture mediaconnect-destination-endpoint-registry-lifecycle, step task#5 (the same cluster also covers mediaconnect-endpoint-registry-connect-disconnect#task#19).
Cause 2 of 4: DeregisterSourceEndpoint returns 200 where 202 is recorded. Fixture mediaconnect-endpoint-registry-connect-disconnect, step task#18 (cluster also covers mediaconnect-source-endpoint-registry-lifecycle#task#4).
Cause 3 of 4: DeleteRouterInput returns 200 where 202 is recorded. Fixture mediaconnect-endpoint-registry-connect-disconnect, step teardown#25 (cluster also covers mediaconnect-router-input-name-filtered-listing#task#7).
Cause 4 of 4: DeleteRouterOutput returns 200 where 202 is recorded. Fixture mediaconnect-endpoint-registry-connect-disconnect, step teardown#26 (cluster also covers mediaconnect-router-output-batch-get#task#4 and mediaconnect-router-output-stop-while-standby#task#7).

No open mediaconnect issue covers these statuses (the open issues concern the router-interface union payload, PurchaseOffering, Source.IngestIp addressing, the union-typed Configuration input and RIST port validation).

## Evidence
Replay of trace set simparity-wire-aws-v1, 4 clusters, verdict=mismatch, each with detail `status: expected 202, got 200` and no body divergence:

- DeregisterDestinationEndpoint, mediaconnect-destination-endpoint-registry-lifecycle#task#5 — expected_status 202, actual_status 200 (cluster also covers mediaconnect-endpoint-registry-connect-disconnect#task#19)
- DeregisterSourceEndpoint, mediaconnect-endpoint-registry-connect-disconnect#task#18 — expected_status 202, actual_status 200 (also mediaconnect-source-endpoint-registry-lifecycle#task#4)
- DeleteRouterInput, mediaconnect-endpoint-registry-connect-disconnect#teardown#25 — expected_status 202, actual_status 200 (also mediaconnect-router-input-name-filtered-listing#task#7)
- DeleteRouterOutput, mediaconnect-endpoint-registry-connect-disconnect#teardown#26 — expected_status 202, actual_status 200 (also mediaconnect-router-output-batch-get#task#4, mediaconnect-router-output-stop-while-standby#task#7)

Expected: HTTP 202 Accepted on the success path of each of the four operations.
Actual: HTTP 200 on all four. No error code or error message is involved — these are success responses with the wrong status.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture mediaconnect-destination-endpoint-registry-lifecycle step task#5 (DELETE /v1/destinationEndpoint/{Arn}) and read the status line: 200, recorded 202.
4. Replay mediaconnect-endpoint-registry-connect-disconnect step task#18 (DELETE /v1/sourceEndpoint/{Arn}), step teardown#25 (DELETE /v1/routerInput/{Arn}) and step teardown#26 (DELETE /v1/routerOutput/{Arn}) — each answers 200 where 202 is recorded.
