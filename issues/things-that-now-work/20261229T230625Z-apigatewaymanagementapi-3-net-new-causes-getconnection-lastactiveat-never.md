Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewaymanagementapi.get-connection-connected-at-is-an-iso8601-instant-of-the-handshake apigatewaymanagementapi.get-connection-last-active-at-is-an-iso8601-instant-of-client-traffic apigatewaymanagementapi.post-to-own-connection-inside-disconnect-route-rejected-gone apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes
Issue-Shape-Id: com.amazonaws.apigatewaymanagementapi#ApiGatewayManagementApi
Issue-Key: apigatewaymanagementapi.get-connection-connected-at-is-an-iso8601-instant-of-the-handshake|run#28|AssertionError|assert active - instant >= _APART, (
Issue-Key: apigatewaymanagementapi.get-connection-last-active-at-is-an-iso8601-instant-of-client-traffic|run#26|AssertionError|assert active - first_active >= _APART, (
Issue-Key: apigatewaymanagementapi.post-to-own-connection-inside-disconnect-route-rejected-gone|run#49|AssertionError|assert got == ("GoneException", ""), f"posting inside $disconnect answered {got!r}"
Issue-Key: apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes|run#10|AssertionError|assert endpoint.scheme == "wss" and (endpoint.hostname or "").startswith(
Issue-Finder-Service: com.amazonaws.apigatewaymanagementapi#ApiGatewayManagementApi
Issue-Trace-Services: com.amazonaws.apigatewaymanagementapi#ApiGatewayManagementApi
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# apigatewaymanagementapi: 3 net-new causes — GetConnection lastActiveAt never advances with client traffic, PostToConnection inside $disconnect succeeds instead of 410 GoneException, and a WEBSOCKET API's ApiEndpoint is not an execute-api host

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConnection

## Description
Three independent root causes found replaying the apigatewaymanagementapi behavioral checks against the emulator. All three are in this service's heading in the suite report; cause 3 is served by the apigatewayv2 CreateApi handler but is only observable (and only graded) on this service's checks. None of them is covered by the two open issues 20261023T223918Z-apigatewaymanagementapi-is-untestable-end-to-end-the-websocket.md and 20261213T012219Z-acm-apigatewaymanagementapi-apigatewayv2-...-the-connections-data-plane-is-unreachable.md: in this run the WebSocket upgrade DID complete and the @connections data plane DID answer for these four checks, so these are fidelity divergences behind that reachability work, not instances of it.

Cause 1 of 3: GetConnection's lastActiveAt is frozen — it is stamped once when the connection is established and never advanced by later client traffic.
AWS: Smithy (restJson1) GetConnection -> GetConnectionResponse.LastActiveAt, member jsonName 'lastActiveAt', target __timestampIso8601 with @timestampFormat date-time; ConnectedAt, jsonName 'connectedAt', same target. AWS documents connectedAt as the instant the WebSocket handshake completed and lastActiveAt as the instant of the client's most recent traffic on the connection, so the two are distinct clocks: connectedAt is immutable for the life of the connection while lastActiveAt moves forward each time the client sends a frame. After an idle spell of N seconds followed by one client frame, lastActiveAt must be approximately N seconds past both its own previous value and connectedAt.
Emulator: both values are stamped at connect time and never updated. GetConnection returned connectedAt and lastActiveAt as the SAME instant ('2026-12-29T22:51:16.7373Z' for both) after the client had sent a second frame 12 s later, and in the second check lastActiveAt read '2026-12-29T22:59:49.360148Z' both before and after a frame sent 12 s later — zero advance across client traffic. The ISO 8601 rendering itself is correct; only the value's mutation is missing.
Why: a client that uses lastActiveAt to reap idle connections (the documented use: compare lastActiveAt to now and DeleteConnection the stale ones) sees every live, actively-sending connection as idle since the handshake, so it tears down healthy sockets; and a client that distinguishes handshake time from last-traffic time cannot, since both fields carry one value.
Fix: the connection-state store behind the @connections data plane in the apigatewaymanagementapi service — the WebSocket frame-receive path must restamp the connection's last_active_at on each inbound client frame, and the GetConnection handler must serialize that field rather than the connect timestamp.
Traces: apigatewaymanagementapi.get-connection-connected-at-is-an-iso8601-instant-of-the-handshake, apigatewaymanagementapi.get-connection-last-active-at-is-an-iso8601-instant-of-client-traffic.

Cause 2 of 3: PostToConnection to the closing connection from inside its own $disconnect route is accepted (200) instead of refused 410 GoneException.
AWS: Smithy PostToConnection, POST /@connections/{ConnectionId}, service-common error GoneException with @httpError 410. By the time the $disconnect route runs, the connection no longer exists, so a post to that connection id from the $disconnect integration is refused with HTTP 410 and error code GoneException; the recorded answer carries an empty error message (message ""), i.e. the requirement here is status 410 + code 'GoneException' with no message text — there is no fixed-text template and no request-derived values in it. GetConnection on the same id after $disconnect is likewise refused 410 GoneException with an empty message.
Emulator: the integration's PostToConnection call succeeded — the handler recorded outcome ('OK', '') where AWS records ('GoneException', '') — so the emulator still considers the connection postable while/after its $disconnect route runs.
Why: a client whose $disconnect handler flushes a final message and relies on 410 to detect that the socket is gone (the standard connection-registry cleanup pattern: post, catch GoneException, delete the registry row) never sees the refusal, so it believes the payload was delivered to a client that is no longer attached and leaves stale rows in its registry; conversely it never exercises its GoneException branch.
Fix: the PostToConnection handler's connection lookup / the connection lifecycle in this service's state — the connection must be removed from (or marked gone in) the postable set before the $disconnect route is invoked, so PostToConnection and GetConnection for that id both answer 410 GoneException.
Traces: apigatewaymanagementapi.post-to-own-connection-inside-disconnect-route-rejected-gone.

Cause 3 of 3: a WEBSOCKET API's ApiEndpoint does not name the api's execute-api host.
AWS: apigatewayv2 CreateApi on ProtocolType=WEBSOCKET answers ApiEndpoint as a wss:// URL whose host is '<ApiId>.execute-api.<region>.<dns-suffix>' — the api id (10 lowercase alphanumerics, which the emulator does get right) followed by the literal label 'execute-api'. The requirement is that shape, not any literal host: the host's leading label must be the ApiId returned by the same call and the next label must be 'execute-api'.
Emulator: CreateApi answered an ApiEndpoint whose scheme is wss but whose host begins '127.0.0.1' — it publishes a raw loopback authority instead of an execute-api name derived from the minted ApiId, so a caller cannot derive the api id, region or the @connections host from the endpoint. (The project has already fixed the same class of defect for apigatewayv2 custom domains — see fixed 20261224T044022Z-apigatewayv2-cloudfront-...-apigatewaydomainname-is.md, where an '<ip>:<port>' authority was published for ApiGatewayDomainName; ApiEndpoint on WEBSOCKET APIs still has it.)
Why: clients and the behavioral harness build both the stage invoke URL and the @connections management URL by rewriting ApiEndpoint; code that parses the id or region out of the endpoint, or that asserts the endpoint belongs to the api it just created, is wrong, and the check aborts before the $connect-route GoneException behavior behind it can be exercised at all.
Fix: the apigatewayv2 CreateApi handler's ApiEndpoint construction (and the matching field on GetApi/UpdateApi) — compose the endpoint from the minted ApiId, the 'execute-api' label and the request's region rather than from the emulator's bind address.
Traces: apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes.

## Evidence
Cause 1 — suite report, apigatewaymanagementapi.get-connection-connected-at-is-an-iso8601-instant-of-the-handshake:
  AssertionError: connectedAt '2026-12-29T22:51:16.7373Z' is not the handshake: the frame sent 12 s later is at '2026-12-29T22:51:16.7373Z'
and apigatewaymanagementapi.get-connection-last-active-at-is-an-iso8601-instant-of-client-traffic:
  AssertionError: lastActiveAt went from '2026-12-29T22:59:49.360148Z' to '2026-12-29T22:59:49.360148Z' across a frame sent 12 s later
  Expected: lastActiveAt - previous lastActiveAt >= 5 s after an idle spell of 12 s and a further client frame, and lastActiveAt - connectedAt >= 5 s. Actual: identical instants; lastActiveAt == connectedAt and never advances. (The literal timestamps are this run's clock, not a requirement — the requirement is the advance.)

Cause 2 — suite report, apigatewaymanagementapi.post-to-own-connection-inside-disconnect-route-rejected-gone:
  AssertionError: posting inside $disconnect answered ('OK', '')
  Expected (error code, message) == ('GoneException', '') / HTTP 410 for PostToConnection issued from the $disconnect integration to the id whose socket just closed. Actual: the call succeeded, recorded as ('OK', ''). The positive control in the same check (a $default-route post to the same open connection) was recorded 'OK' and is correct, so the divergence is specific to the post-$disconnect state.

Cause 3 — suite report, apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes:
  AssertionError: a WebSocket API's ApiEndpoint must be wss:// on the <api-id>.execute-api host; got scheme 'wss', host starting '127.0.0.1'
  Expected: urlsplit(ApiEndpoint).hostname startswith f"{ApiId}.execute-api.". Actual: a loopback authority. The ApiId itself matched AWS's form (10 lowercase alphanumerics).

## Steps to Reproduce
Cause 1: create a WEBSOCKET apigatewayv2 API with a MOCK $default route that echoes $context.connectionId, create+deploy a stage, open a client WebSocket to the stage and send a frame to learn the connection id. Call GetConnection on the @connections endpoint and record connectedAt/lastActiveAt. Idle ~12 s (as measured on the emulator's own clock via GetConnection's Date header), send another frame, then call GetConnection again: lastActiveAt must be ~12 s later than its first value and >5 s past connectedAt, while connectedAt must be unchanged. The emulator returns the same instant for all three readings.

Cause 2: create a WEBSOCKET API with an AWS_PROXY Lambda integration bound to $default and $disconnect, where the handler calls PostToConnection on event.requestContext.connectionId and stores (code, message) of the outcome. Open a socket, send a frame (the $default post is accepted — positive control), then close the socket. Read the $disconnect outcome: AWS records ('GoneException', '') with HTTP 410; the emulator records ('OK', ''). Then call GetConnection on that id: AWS refuses 410 GoneException with an empty message.

Cause 3: call apigatewayv2 CreateApi with ProtocolType=WEBSOCKET and inspect ApiEndpoint in the response: its host must be '<ApiId>.execute-api.<region>.<dns-suffix>' with the ApiId from the same response; the emulator returns a wss:// URL on a loopback authority.

## Resolution

Causes 1 and 2 are FIXED: the WebSocket frame-receive path restamps the connection's last-active
instant on every frame its client sends (through the single writer of that field, which only moves
it forward), and a connection's registry record is removed before its $disconnect route is
performed, so a @connections call naming it from the close onward — that route's own integration
included — is refused 410 GoneException.

Cause 3 is DECLINED: an announced endpoint here has to be an address the caller can dial back into
this emulator, and an '<ApiId>.execute-api.<region>.<dns-suffix>' host is not one. The same member
family was twice reported the other way round and fixed accordingly
(20261110T024230Z-apigatewayv2-lambda-apigatewayv2-createapi-getapi-publish-apiendpoint-as-https-api.md
and 20261109T152222Z-apigateway-apigatewayv2-an-http-api-s-apiendpoint-is.md). Publishing the only
shape that carries both the required labels and an address this process answers at —
'<ApiId>.execute-api.<region>.<loopback zone>:<port>' — was implemented and replayed, and made all
four of this issue's checks fail at the published-URL guard ("its host is not one of the emulator's
own hosts"), including the three the fixes above repair, so it was reverted. The check keyed on
that assertion (apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes)
therefore still fails; the behaviour behind it is not blocked by this emulator's own code.
