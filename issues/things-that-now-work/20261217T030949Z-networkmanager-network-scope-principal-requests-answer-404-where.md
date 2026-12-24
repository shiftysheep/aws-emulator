Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-network-scope-principal-listing-of-unknown-scope-refused
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-network-scope-principal-listing-of-unknown-scope-refused networkmanager-network-scope-principal-disassociation-of-unknown-scope-refused
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|ListNetworkScopePrincipals|4xx->4xx|$.Message
Issue-Key: networkmanager|ListNetworkScopePrincipals|4xx->4xx|$.message
Issue-Key: networkmanager|ListNetworkScopePrincipals|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|ListNetworkScopePrincipals|4xx->4xx|status
Issue-Key: networkmanager|DisassociateNetworkScopePrincipal|4xx->4xx|$.message
Issue-Key: networkmanager|DisassociateNetworkScopePrincipal|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|DisassociateNetworkScopePrincipal|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# networkmanager network scope principal requests answer 404 where AWS refuses at the front door or names the scope

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNetworkScopePrincipals

## Description
Four net-new root causes from the wire replay on the network-scope principal operations. They share one fault: every request on these paths is answered by the operation handler with 404 ResourceNotFoundException "Resource not found.", including the two the recording shows being refused ahead of operation dispatch and the one whose 404 should name the scope. Each must be closed before this issue is submitted. No open networkmanager issue covers any of them.

Cause 1 of 4: ListNetworkScopePrincipals' not-found message does not name the network scope.
AWS: Smithy: ListNetworkScopePrincipals (GET /network-scopes/{NetworkScopeId}/principals) models ResourceNotFoundException (404), whose shape requires Message, ResourceId and ResourceType. Recorded behavior: a networkScopeId that names no scope is refused 404 with Message "Network scope <network-scope-id> not found." — fixed text "Network scope " and " not found.", the variable part being the id from the request path.
Emulator: 404 (status and ResourceId/ResourceType correct) with Message "Resource not found.".
Why: callers that display or match the refusal lose which scope it refers to; in a fan-out over several scope ids the responses become indistinguishable.
Fix: the shared not-found constructor in the service's state module (crate::state::resource_not_found) must render the per-resource message AWS words for a network scope.
Traces: networkmanager-network-scope-principal-listing-of-unknown-scope-refused#task#1.

Cause 2 of 4: a ListNetworkScopePrincipals request AWS refuses as unauthenticated is dispatched to the handler and answered 404.
AWS: Recorded behavior only (no modeled error covers it): the recorded response is HTTP 401 with a body carrying a lowercase `message` member whose value is the fixed text "Unauthorized" — the front-door envelope, not one of the service's modeled exceptions, which all use an upper-cased `Message`. Hypothesis: the recorded request carries no usable credentials, so it is refused before any operation is selected.
Emulator: 404 ResourceNotFoundException with upper-cased Message "Resource not found." and x-amzn-errortype ResourceNotFoundException — it routed the request into the operation and answered about the resource.
Why: a client that distinguishes an authentication problem (fix credentials, do not retry blindly) from a missing resource (create it) takes the wrong branch, and SDK credential-refresh logic keyed on 401 never fires.
Fix: the emulator's request front door (the authentication middleware ahead of operation dispatch) must refuse with the 401 envelope rather than letting the request reach the handler.
Traces: networkmanager-network-scope-principal-listing-of-unknown-scope-refused#task#2.

Cause 3 of 4: a DisassociateNetworkScopePrincipal request whose path AWS cannot bind to an operation is answered 404 instead of 403.
AWS: Recorded behavior only: the recorded response is HTTP 403 with a lowercase `message` of "Unable to determine service/operation name to be authorized" — again the front-door envelope. Hypothesis: the request's path does not resolve to an operation (DELETE /network-scopes/{NetworkScopeId}/principals/{Principal} has two path labels, and the Principal label can carry characters that break the match), so authorization cannot be performed and the request never reaches the operation.
Emulator: 404 ResourceNotFoundException "Resource not found.", x-amzn-errortype ResourceNotFoundException.
Why: the caller is told its resource is missing when the request was never routable, so it retries a request that can never be served instead of correcting the path it sent.
Fix: the front door's routing/authorization layer — a request that cannot be bound to an operation must produce the 403 envelope, not be dispatched to a handler.
Traces: networkmanager-network-scope-principal-disassociation-of-unknown-scope-refused#task#1.

Cause 4 of 4: the unauthenticated DisassociateNetworkScopePrincipal request is likewise answered 404 instead of 401.
AWS: Recorded behavior only: HTTP 401 with lowercase `message` "Unauthorized" (same front-door envelope as cause 2).
Emulator: 404 ResourceNotFoundException "Resource not found.".
Why: same as cause 2 — an authentication failure is reported as a missing resource, on a path whose principal the caller may be trying to remove.
Fix: same authentication middleware as cause 2 (listed separately because this is a distinct replay unit on a distinct operation).
Traces: networkmanager-network-scope-principal-disassociation-of-unknown-scope-refused#task#2.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator:

Cause 1 — networkmanager-network-scope-principal-listing-of-unknown-scope-refused task#1 ListNetworkScopePrincipals (404/404): $.Message expected 'Network scope <network-scope-id> not found.', got 'Resource not found.'.
Cause 2 — same fixture task#2: status expected 401, got 404; $.message expected 'Unauthorized', got 'Resource not found.'; x-amzn-errortype got 'ResourceNotFoundException'.
Cause 3 — networkmanager-network-scope-principal-disassociation-of-unknown-scope-refused task#1: status expected 403, got 404; $.message expected 'Unable to determine service/operation name to be authorized', got 'Resource not found.'; x-amzn-errortype got 'ResourceNotFoundException'.
Cause 4 — same fixture task#2: status expected 401, got 404; $.message expected 'Unauthorized', got 'Resource not found.'.

The lowercase `message` key in causes 2-4 is itself evidence that the recorded refusal came from the front door rather than from a modeled networkmanager exception (ResourceNotFoundException/ValidationException both use `Message`). The network-scope ids in the recordings are that run's values.

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 fixtures networkmanager-network-scope-principal-listing-of-unknown-scope-refused and networkmanager-network-scope-principal-disassociation-of-unknown-scope-refused.
2. By hand: ListNetworkScopePrincipals(NetworkScopeId="network-scope-0123456789abcdef0") with no such scope — expect 404 ResourceNotFoundException "Network scope <that id> not found.".
3. Re-send the same request with no (or invalid) SigV4 credentials — expect HTTP 401 with body {"message": "Unauthorized"}, not a 404 about the resource.
4. Send DELETE /network-scopes/{id}/principals/{principal} as the fixture does (principal segment that does not bind to the operation) — expect HTTP 403 with body {"message": "Unable to determine service/operation name to be authorized"}; and the same request unauthenticated — expect HTTP 401 {"message": "Unauthorized"}.
