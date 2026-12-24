Issue-Source: trace-sweep-divergence
Issue-Trace: sse-connect-tgw-attachment-listing-and-unknown-connect
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sse-connect-tgw-attachment-listing-and-unknown-connect
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|ListSseConnectTransitGatewayAttachments|2xx->4xx|$.SseConnectTransitGatewayAttachments
Issue-Key: networkmanager|ListSseConnectTransitGatewayAttachments|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: 24e9f924c6e951017d8689ec58db40a19ea256b1

# networkmanager refuses ListSseConnectTransitGatewayAttachments with 400 where AWS answers an empty page

> _Note: this issue was identified against the code base at commit `24e9f924c6e951017d8689ec58db40a19ea256b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSseConnectTransitGatewayAttachments

## Description
One net-new root cause from the wire replay of simparity-wire-aws-v1, on the SSE connect transit gateway attachment listing path of networkmanager. The emulator turns a listing request AWS accepts into an HTTP 400 refusal, so the operation never answers the empty page AWS answers.

Cause 1 of 1: ListSseConnectTransitGatewayAttachments on an account/selector that matches no attachment is refused with 400 instead of answering 200 with an empty list.

AWS: Smithy: ListSseConnectTransitGatewayAttachments GET /sse-connect-tgw-attachments, success status 200. Its input members are ALL optional: SseConnectId (@httpQuery("sseConnectId"), target SseConnectId, length 1..50, pattern ^sse-connect-[0-9a-f]{8,17}$), MaxResults (@httpQuery("maxResults"), range 1..500) and NextToken (@httpQuery("nextToken"), length 0..2048, pattern ^[\s\S]*$). SseConnectId is documented purely as a narrowing selector ("The ID of an SSE connect. If you specify this parameter, only the attachments of this SSE connect are returned."), not as the resource the call is addressed through. The output member SseConnectTransitGatewayAttachments (SseConnectTransitGatewayAttachmentList) is @required, so a successful listing ALWAYS carries that member, and carries it as an empty list when nothing matches. The recorded response for this step is exactly that: HTTP 200 with SseConnectTransitGatewayAttachments = [] and no NextToken. The operation models ValidationException (400) only for input that fails its constraints, and ResourceNotFoundException (404) — neither applies to a listing whose selector simply matches nothing.

Emulator: HTTP 400. Replay detail: "status: expected 200, got 400" and "$.SseConnectTransitGatewayAttachments: missing (expected [], got None)" — the required output member is absent because no success body is produced at all. Divergence key: service=networkmanager|ListSseConnectTransitGatewayAttachments|status=200->400|keys=$.SseConnectTransitGatewayAttachments,status; owned_by: [] (no open issue carries this key).

Hypothesis: the refusal comes from the centralized constraint walk rather than the handler. crate::ops::list_sse_connect_transit_gateway_attachments::handle reads the selector through crate::state::optional_reference, whose own documentation records that a member "whose modelled shape does not admit the empty string at all (an id pattern, a minimum length) never reaches a handler empty, because the constraint walk refuses it first" — SseConnectId has length min 1 and an id pattern, so the no-selector spelling the recording exercises (an sseConnectId query parameter present with no value, i.e. "?sseConnectId=") is rejected with 400 before the handler can treat it as "narrow by nothing" and return the empty page. An unknown but well-formed connect would instead take the handler's 404 branch, and a token this listing did not mint would take page_start_or_reject's 400 — neither is the 200 the recording shows, so the pre-handler refusal of the empty selector is the behaviour that matches.

Why: a client enumerating SSE connect transit gateway attachments gets a client-error refusal for a perfectly legal request. Every AWS SDK raises the modeled ValidationException instead of handing back an empty list, so paginators abort, inventory/reconciliation loops treat an empty account as a hard failure, and "delete every attachment of this connect" style cleanup cannot even establish that there is nothing to delete. Because the status flips from 2xx to 4xx, the failure is not degraded fidelity but an outright loss of the read path; the absent @required output member also means nothing a client deserialises is well-formed.

Fix: the operation's input validation / request-walk layer for ListSseConnectTransitGatewayAttachments — the optional selector members must be normalised the way the handler already expects (an absent or valueless sseConnectId narrows by nothing) instead of being refused by the constraint walk, so the handler runs and the serializer emits a 200 whose @required SseConnectTransitGatewayAttachments member is present and empty when nothing matches. No state change is needed; the handler's own selector/pagination logic is already correct.

Related open issue: 20261220T102055Z-networkmanager-sse-connect-validationexception-bodies-omit-the-required.md covers cause 6 (the same operation refusing a MALFORMED sseConnectId with 400 but no Message). That issue is about the body of a refusal that is correct to make; this one is about a refusal that must not be made at all, and the replay reports no owner for this cluster's key.

Traces: sse-connect-tgw-attachment-listing-and-unknown-connect#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 485/522 steps passed, score 92.9%).
- Fixture sse-connect-tgw-attachment-listing-and-unknown-connect, step task#3, operation ListSseConnectTransitGatewayAttachments, verdict mismatch, expected_status 200, actual_status 400.
- Detail verbatim: "status: expected 200, got 400" / "$.SseConnectTransitGatewayAttachments: missing (expected [], got None)".
- Divergence key: service=networkmanager|ListSseConnectTransitGatewayAttachments|status=200->400|keys=$.SseConnectTransitGatewayAttachments,status. owned_by: [] — no open issue carries this replay key.
- Model evidence (services/service-com-amazonaws-networkmanager-networkmanager/smithy-model/com-amazonaws-networkmanager-networkmanager.json): ListSseConnectTransitGatewayAttachments http {method GET, uri /sse-connect-tgw-attachments, code 200}; every input member optional; output member SseConnectTransitGatewayAttachments required; errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400.
- Code evidence: services/service-com-amazonaws-networkmanager-networkmanager/src/ops/list_sse_connect_transit_gateway_attachments.rs lines 146-206 (handler treats SseConnectId as an optional selector and paginates, so it would answer an empty page); services/service-com-amazonaws-networkmanager-networkmanager/src/state.rs lines 603-630 (optional_reference, which documents that a member with a minimum length or id pattern "never reaches a handler empty, because the constraint walk refuses it first").

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture sse-connect-tgw-attachment-listing-and-unknown-connect, step task#3, from simparity-wire-aws-v1; it must return HTTP 200 with SseConnectTransitGatewayAttachments present and equal to [].
2. By hand against the networkmanager endpoint: GET /sse-connect-tgw-attachments with no attachments stored and the selector given in its no-value spelling (e.g. "GET /sse-connect-tgw-attachments?sseConnectId=") — expect 200 and a body carrying the required SseConnectTransitGatewayAttachments member as an empty list; observe HTTP 400 and no such member.
3. Also GET /sse-connect-tgw-attachments with the sseConnectId parameter omitted entirely — expect the same 200 with an empty (or full) list, confirming the two spellings of "no selector" agree.
4. Assert on the status AND on the presence of the required output member, not only on the absence of an error code; a 400 for this request is the defect even though ValidationException is a modeled error of the operation.
5. Regression guard: GET /sse-connect-tgw-attachments?sseConnectId=sse-connect-zzz must still be a 400 ValidationException (see 20261220T102055Z-networkmanager-sse-connect-validationexception-bodies-omit-the-required.md), so the fix must not relax the pattern check on a value that is actually present.
