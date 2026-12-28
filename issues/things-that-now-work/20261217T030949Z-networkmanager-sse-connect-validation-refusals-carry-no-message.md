Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-get-sse-connect-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-get-sse-connect-refusals networkmanager-create-sse-connect-refusals networkmanager-sse-connect-routes-unknown-sse-connect networkmanager-sse-connect-tgw-attachment-delete-unknown-id networkmanager-sse-connect-tgw-attachment-get-unknown-id networkmanager-update-sse-connect-refusals sse-connect-tgw-attachment-listing-and-unknown-connect sse-regions-vendor-refusals
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|CreateSseConnect|4xx->4xx|$.Message
Issue-Key: networkmanager|GetSseConnectRoutes|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|ListSSERegions|4xx->4xx|$.Message
Issue-Key: networkmanager|ListSSERegions|4xx->5xx|$.Message
Issue-Key: networkmanager|ListSSERegions|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|ListSSERegions|4xx->5xx|status
Issue-Related: 20261217T030949Z-networkmanager-sse-connect-not-found-refusals-return-the.md
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# networkmanager SSE Connect validation refusals carry no Message, and GET /sse-regions answers 501

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSseConnect

## Description
Nine net-new root causes from the wire replay on the SSE Connect input-validation path. They share one fault: when an input fails a modeled constraint the emulator answers 400 with a body that carries NO Message member — ValidationException.Message is a REQUIRED member, so the refusal AWS words is simply absent — and in one case the route is not served at all. Each must be closed before this issue is submitted. No open networkmanager issue covers any of them.

Cause 1 of 9: GetSseConnect with a malformed sseConnectId. AWS: Smithy: SseConnectId has pattern ^sse-connect-[0-9a-f]{8,17}$ and GetSseConnect models ValidationException (400, required Message). Recorded message: "Invalid value for 'sseConnectId': must match sse-connect-<17hex>" — fixed text "Invalid value for '", "': must match " and the expected form; the variable part is the wire-cased member name. Emulator: 400 with $.Message absent. Traces: networkmanager-get-sse-connect-refusals#task#2.

Cause 2 of 9: CreateSseConnect without SseVendor. AWS: Smithy: CreateSseConnect (POST /sse-connects) requires SseVendor (len 1..64) and SseRegions; models ValidationException (400). Recorded message: "sseVendor is required." — fixed text apart from the wire-cased member name. Emulator: 400 with no Message. Traces: networkmanager-create-sse-connect-refusals#task#1 (cluster also covers that fixture's task#2).

Cause 3 of 9: GetSseConnectRoutes without RegionName. AWS: Smithy: GetSseConnectRoutes (POST /sse-connects/{SseConnectId}/routes) requires RegionName (ExternalRegionCode, len 1..63); models ValidationException (400). Recorded message: "The request must include the RegionName parameter. Add the required parameter and retry the request." — entirely fixed text apart from the member name. Emulator: 400 with no Message, and an x-amzn-errortype header whose shape does not match the recorded one (emulator sends 'ValidationException'). Traces: networkmanager-sse-connect-routes-unknown-sse-connect#task#2.

Cause 4 of 9: DeleteSseConnectTransitGatewayAttachment with a malformed attachment id. AWS: Smithy: SseConnectTransitGatewayAttachmentId pattern ^sse-connect-tgw-attach-[0-9a-f]{17}$; models ValidationException (400). Recorded message: "Invalid value for 'sseConnectTransitGatewayAttachmentId': must match sse-connect-tgw-attach-<17hex>". Emulator: 400 with no Message. Traces: networkmanager-sse-connect-tgw-attachment-delete-unknown-id#task#3.

Cause 5 of 9: GetSseConnectTransitGatewayAttachment with a malformed attachment id — same model constraint and same recorded message as cause 4. Emulator: 400 with no Message. Traces: networkmanager-sse-connect-tgw-attachment-get-unknown-id#task#2.

Cause 6 of 9: ListSseConnectTransitGatewayAttachments with a malformed sseConnectId query parameter. AWS: Smithy: the httpQuery sseConnectId targets SseConnectId (pattern ^sse-connect-[0-9a-f]{8,17}$); models ValidationException (400). Recorded message: "Invalid value for 'sseConnectId': must match sse-connect-<17hex>". Emulator: 400 with no Message. Traces: sse-connect-tgw-attachment-listing-and-unknown-connect#task#6.

Cause 7 of 9: UpdateSseConnect with fewer than two SseRegions. AWS: Smithy: SseRegionNameList has length 2..30 on both CreateSseConnect.SseRegions and UpdateSseConnect.SseRegions; models ValidationException (400). Recorded message: "sseRegions must contain at least 2 regions." — fixed text; the limit is the model's list minimum and the member name is the wire-cased one. Emulator: 400 with no Message. Traces: networkmanager-update-sse-connect-refusals#task#3.

Cause 8 of 9: ListSSERegions with an unusable sseVendor. AWS: Smithy: ListSSERegions (GET /sse-regions) requires the httpQuery sseVendor (SseVendor, len 1..64); models ValidationException (400). Recorded message: "sseVendor is required.". Emulator: 400 with no Message. Traces: sse-regions-vendor-refusals#task#2.

Cause 9 of 9: ListSSERegions with sseVendor omitted answers 501 NotImplemented — the route is not served. AWS: Smithy: GET /sse-regions, required query sseVendor; models ValidationException (400). Recorded message: "The request must include the SseVendor parameter. Add the required parameter and retry the request." Emulator: HTTP 501 with x-amzn-errortype NotImplemented and Message "operation GET /sse-regions is not implemented in this emulator", i.e. a request missing the required query parameter does not reach the operation at all. Note the replay reports no stub record for this cluster, so it is not covered by an auto-filed unimplemented-operation issue. Traces: sse-regions-vendor-refusals#task#1.

Why (shared): ValidationException.Message is required by the model, so a body without it is not a well-formed refusal — SDK error objects come back with an empty message, clients cannot tell which member they got wrong, retry/repair logic that parses the message has nothing to parse, and operators debugging a 400 are told nothing. Cause 9 is worse still: a missing required parameter is reported as "this operation does not exist", so a caller concludes the API is unavailable rather than fixing its request.

Fix (shared): the service's request-validation layer — the builder that turns a failed input walk (required-member missing, pattern mismatch, list-length violation) into ValidationException must populate the required Message with AWS's wording for that class, parameterized by the wire-cased member name and the model's constraint. Routing must also dispatch GET /sse-regions to ListSSERegions and let validation produce the 400, instead of falling through to the scaffold's not-implemented response.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator; status is 400/400 unless noted, and the divergence is $.Message missing (expected ..., got None):
- GetSseConnect networkmanager-get-sse-connect-refusals#task#2 — expected "Invalid value for 'sseConnectId': must match sse-connect-<17hex>"
- CreateSseConnect networkmanager-create-sse-connect-refusals#task#1 (+task#2) — expected 'sseVendor is required.'
- GetSseConnectRoutes networkmanager-sse-connect-routes-unknown-sse-connect#task#2 — expected 'The request must include the RegionName parameter. Add the required parameter and retry the request.'; x-amzn-errortype shape_mismatch, got 'ValidationException'
- DeleteSseConnectTransitGatewayAttachment networkmanager-sse-connect-tgw-attachment-delete-unknown-id#task#3 — expected "Invalid value for 'sseConnectTransitGatewayAttachmentId': must match sse-connect-tgw-attach-<17hex>"
- GetSseConnectTransitGatewayAttachment networkmanager-sse-connect-tgw-attachment-get-unknown-id#task#2 — same expected message
- ListSseConnectTransitGatewayAttachments sse-connect-tgw-attachment-listing-and-unknown-connect#task#6 — expected "Invalid value for 'sseConnectId': must match sse-connect-<17hex>"
- UpdateSseConnect networkmanager-update-sse-connect-refusals#task#3 — expected 'sseRegions must contain at least 2 regions.'
- ListSSERegions sse-regions-vendor-refusals#task#2 — expected 'sseVendor is required.'
- ListSSERegions sse-regions-vendor-refusals#task#1 — status expected 400, got 501; expected Message 'The request must include the SseVendor parameter. Add the required parameter and retry the request.', got 'operation GET /sse-regions is not implemented in this emulator'; x-amzn-errortype got 'NotImplemented'.

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 fixtures listed in trace_ids.
2. By hand: GetSseConnect with SseConnectId="sse-connect-zzz" (not matching ^sse-connect-[0-9a-f]{8,17}$) — expect 400 ValidationException with Message "Invalid value for 'sseConnectId': must match sse-connect-<17hex>".
3. CreateSseConnect with no SseVendor — expect 400 "sseVendor is required.".
4. GetSseConnectRoutes with no RegionName — expect 400 "The request must include the RegionName parameter. Add the required parameter and retry the request.".
5. Get/DeleteSseConnectTransitGatewayAttachment with a malformed attachment id, and ListSseConnectTransitGatewayAttachments with a malformed sseConnectId — expect the matching "Invalid value for '<member>': must match ..." messages.
6. UpdateSseConnect with SseRegions of length 1 — expect 400 "sseRegions must contain at least 2 regions.".
7. GET /sse-regions with no sseVendor query parameter — expect 400 ValidationException "The request must include the SseVendor parameter. Add the required parameter and retry the request.", not 501 NotImplemented; with an unusable sseVendor expect 400 "sseVendor is required.".
