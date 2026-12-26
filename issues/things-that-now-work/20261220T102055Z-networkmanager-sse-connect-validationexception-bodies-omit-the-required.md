Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-get-sse-connect-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-get-sse-connect-refusals networkmanager-sse-connect-routes-unknown-sse-connect networkmanager-sse-connect-tgw-attachment-delete-unknown-id networkmanager-sse-connect-tgw-attachment-get-unknown-id networkmanager-update-sse-connect-refusals sse-connect-tgw-attachment-listing-and-unknown-connect
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|GetSseConnect|4xx->4xx|$.Message
Issue-Key: networkmanager|GetSseConnectRoutes|4xx->4xx|$.Message
Issue-Key: networkmanager|DeleteSseConnectTransitGatewayAttachment|4xx->4xx|$.Message
Issue-Key: networkmanager|GetSseConnectTransitGatewayAttachment|4xx->4xx|$.Message
Issue-Key: networkmanager|UpdateSseConnect|4xx->4xx|$.Message
Issue-Key: networkmanager|ListSseConnectTransitGatewayAttachments|4xx->4xx|$.Message
Issue-Related: 20261217T030949Z-networkmanager-sse-connect-validation-refusals-carry-no-message.md
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: 2b758137ea3be32a79ec467e1854923b75596e42

# networkmanager SSE Connect ValidationException bodies omit the required Message member

> _Note: this issue was identified against the code base at commit `2b758137ea3be32a79ec467e1854923b75596e42`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSseConnect

## Description
Six net-new root causes from the wire replay of simparity-wire-aws-v1, all on the SSE Connect input-validation path of networkmanager. They share one fault: the emulator rejects the request with the correct HTTP 400, but serialises a ValidationException body with NO Message member at all, so the refusal AWS words is simply absent. Smithy: com.amazonaws.networkmanager#ValidationException has member Message with @required (target ServerSideString), so a 400 body without Message is not a well-formed modeled error. Each of the six causes must be closed before this issue is submitted.

Related open issue: 20261217T030949Z-networkmanager-sse-connect-validation-refusals-carry-no-message.md describes the same family, but the replay reports NO owner for any of the six clusters below (their replay keys — e.g. networkmanager|GetSseConnect|status=400->400|keys=$.Message — are not among that issue's Issue-Key lines), so that issue's replay pointer does not exercise them and does not cover them. They are filed here so a fixer re-replays them.

Cause 1 of 6: GetSseConnect with a malformed SSE Connect id. AWS: Smithy: GetSseConnect GET /sse-connects/{SseConnectId}; the @httpLabel member SseConnectId is @required, length 1..50, pattern ^sse-connect-[0-9a-f]{8,17}$; the operation models ValidationException (httpError 400, required Message). Recorded response: 400 with Message "Invalid value for 'sseConnectId': must match sse-connect-<17hex>" — the fixed text is "Invalid value for '" + "': must match " + the documented id form; the only variable part is the wire-cased member name taken from the request's offending member. Emulator: 400 with $.Message missing entirely (expected the message above, got None). Traces: networkmanager-get-sse-connect-refusals#task#2.

Cause 2 of 6: GetSseConnectRoutes called without the required RegionName. AWS: Smithy: GetSseConnectRoutes POST /sse-connects/{SseConnectId}/routes; member RegionName is @required (ExternalRegionCode, length 1..63); models ValidationException (400, required Message). Recorded response: 400 with Message "The request must include the RegionName parameter. Add the required parameter and retry the request." — entirely fixed text apart from the member name taken from the model/request. Emulator: 400 with $.Message missing, and the x-amzn-errortype header does not match the recorded shape (emulator sends 'ValidationException' where the recording carries a shaped, non-asserted value). Traces: networkmanager-sse-connect-routes-unknown-sse-connect#task#2.

Cause 3 of 6: DeleteSseConnectTransitGatewayAttachment with a malformed attachment id. AWS: Smithy: DELETE /sse-connect-tgw-attachments/{SseConnectTransitGatewayAttachmentId}; the @httpLabel member is @required, length 1..50, pattern ^sse-connect-tgw-attach-[0-9a-f]{17}$; models ValidationException (400, required Message). Recorded response: 400 with Message "Invalid value for 'sseConnectTransitGatewayAttachmentId': must match sse-connect-tgw-attach-<17hex>" — same fixed template as cause 1, with the wire-cased member name as the variable part. Emulator: 400 with $.Message missing. Traces: networkmanager-sse-connect-tgw-attachment-delete-unknown-id#task#3.

Cause 4 of 6: GetSseConnectTransitGatewayAttachment with a malformed attachment id. AWS: Smithy: GET /sse-connect-tgw-attachments/{SseConnectTransitGatewayAttachmentId}, same @required @httpLabel member and same pattern ^sse-connect-tgw-attach-[0-9a-f]{17}$; models ValidationException (400, required Message). Recorded response: 400 with Message "Invalid value for 'sseConnectTransitGatewayAttachmentId': must match sse-connect-tgw-attach-<17hex>". Emulator: 400 with $.Message missing. Traces: networkmanager-sse-connect-tgw-attachment-get-unknown-id#task#2.

Cause 5 of 6: UpdateSseConnect with fewer regions than the list minimum. AWS: Smithy: PATCH /sse-connects/{SseConnectId}; member SseRegions targets SseRegionNameList with @length min 2, max 30; models ValidationException (400, required Message). Recorded response: 400 with Message "sseRegions must contain at least 2 regions." — fixed text whose variable parts are the wire-cased member name and the list's modeled minimum. Emulator: 400 with $.Message missing. Traces: networkmanager-update-sse-connect-refusals#task#3.

Cause 6 of 6: ListSseConnectTransitGatewayAttachments with a malformed sseConnectId query parameter. AWS: Smithy: GET /sse-connect-tgw-attachments; the @httpQuery("sseConnectId") member targets SseConnectId, length 1..50, pattern ^sse-connect-[0-9a-f]{8,17}$; models ValidationException (400, required Message). Recorded response: 400 with Message "Invalid value for 'sseConnectId': must match sse-connect-<17hex>". Emulator: 400 with $.Message missing. Traces: sse-connect-tgw-attachment-listing-and-unknown-connect#task#6.

Why (shared): Message is a required member of ValidationException, so these bodies are not well-formed refusals. Every AWS SDK surfaces the modeled error with an empty message, so a caller is told it sent something invalid but never which member, which pattern or which bound it violated; repair and retry logic that reads the message has nothing to read, and operators debugging a 400 get no diagnostic at all. Because the status and error type are right, the failure is silent: clients only discover the gap at the point where the message should have explained the rejection.

Fix (shared): the service's request-validation layer, where a failed input walk (required-member missing, @pattern mismatch on an httpLabel/httpQuery member, @length violation on a list) is turned into a ValidationException — it must populate the required Message with AWS's wording for that violation class, parameterized by the wire-cased member name and the model's own constraint (pattern form, list minimum), rather than constructing the error with the member unset. The same builder must also emit the x-amzn-errortype header in the shape the recording carries for GetSseConnectRoutes. This is serialisation/validation, not per-operation handler logic: one shared constructor fixes all six operations.

Traces (shared): networkmanager-get-sse-connect-refusals#task#2, networkmanager-sse-connect-routes-unknown-sse-connect#task#2, networkmanager-sse-connect-tgw-attachment-delete-unknown-id#task#3, networkmanager-sse-connect-tgw-attachment-get-unknown-id#task#2, networkmanager-update-sse-connect-refusals#task#3, sse-connect-tgw-attachment-listing-and-unknown-connect#task#6.

## Evidence
Replay of simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 475/522 steps passed, score 91%). Status is 400 expected and 400 actual in every cause below; the divergence is the absent Message (and, in cause 2, the errortype header):
- GetSseConnect — networkmanager-get-sse-connect-refusals#task#2: "$.Message: missing (expected \"Invalid value for 'sseConnectId': must match sse-connect-<17hex>\", got None)". Divergence key: service=networkmanager|GetSseConnect|status=400->400|keys=$.Message. owned_by: [] (no open issue carries this key).
- GetSseConnectRoutes — networkmanager-sse-connect-routes-unknown-sse-connect#task#2: "$.Message: missing (expected 'The request must include the RegionName parameter. Add the required parameter and retry the request.', got None)" and "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')". Divergence key: service=networkmanager|GetSseConnectRoutes|status=400->400|keys=$.Message,$headers.x-amzn-errortype. owned_by: [].
- DeleteSseConnectTransitGatewayAttachment — networkmanager-sse-connect-tgw-attachment-delete-unknown-id#task#3: "$.Message: missing (expected \"Invalid value for 'sseConnectTransitGatewayAttachmentId': must match sse-connect-tgw-attach-<17hex>\", got None)". owned_by: [].
- GetSseConnectTransitGatewayAttachment — networkmanager-sse-connect-tgw-attachment-get-unknown-id#task#2: same expected Message, got None. owned_by: [].
- UpdateSseConnect — networkmanager-update-sse-connect-refusals#task#3: "$.Message: missing (expected 'sseRegions must contain at least 2 regions.', got None)". owned_by: [].
- ListSseConnectTransitGatewayAttachments — sse-connect-tgw-attachment-listing-and-unknown-connect#task#6: "$.Message: missing (expected \"Invalid value for 'sseConnectId': must match sse-connect-<17hex>\", got None)". owned_by: [].

Model evidence: ValidationException.Message is @required (ServerSideString); SseConnectId pattern ^sse-connect-[0-9a-f]{8,17}$; SseConnectTransitGatewayAttachmentId pattern ^sse-connect-tgw-attach-[0-9a-f]{17}$; SseRegionNameList @length min 2 max 30; GetSseConnectRoutes.RegionName @required. All six operations bind ValidationException with httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 fixtures named in Issue-Trace/Issue-Step and trace_ids; each step must now return a 400 whose body carries the Message quoted for its cause.
2. By hand (networkmanager endpoint): GET /sse-connects/sse-connect-zzz (id not matching ^sse-connect-[0-9a-f]{8,17}$) — expect 400 ValidationException with Message "Invalid value for 'sseConnectId': must match sse-connect-<17hex>"; observe the Message member absent.
3. POST /sse-connects/{valid-id}/routes with no RegionName in the body — expect 400 with Message "The request must include the RegionName parameter. Add the required parameter and retry the request." and a shaped x-amzn-errortype header.
4. GET and DELETE /sse-connect-tgw-attachments/sse-connect-tgw-attach-zzz — expect 400 with Message "Invalid value for 'sseConnectTransitGatewayAttachmentId': must match sse-connect-tgw-attach-<17hex>" from both.
5. PATCH /sse-connects/{valid-id} with SseRegions containing a single region — expect 400 with Message "sseRegions must contain at least 2 regions.".
6. GET /sse-connect-tgw-attachments?sseConnectId=sse-connect-zzz — expect 400 with Message "Invalid value for 'sseConnectId': must match sse-connect-<17hex>".
7. In every case assert the response body contains the required ValidationException Message member, not just the 400 status.
