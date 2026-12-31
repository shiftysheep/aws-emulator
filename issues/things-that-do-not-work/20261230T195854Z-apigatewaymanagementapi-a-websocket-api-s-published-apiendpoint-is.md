Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes
Issue-Shape-Id: com.amazonaws.apigatewaymanagementapi#ApiGatewayManagementApi
Issue-Key: apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes|run#10|AssertionError|assert endpoint.scheme == "wss" and (endpoint.hostname or "").startswith(
Issue-Finder-Service: com.amazonaws.apigatewaymanagementapi#ApiGatewayManagementApi
Issue-Trace-Services: com.amazonaws.apigatewaymanagementapi#ApiGatewayManagementApi
Issue-Commit: 18b73bc8ab2a15f401cc780f55dd2ab06d1eb303

# apigatewaymanagementapi: a WebSocket API's published ApiEndpoint is a loopback authority (wss://127.0.0.1...), not the {api-id}.execute-api.{region} host, so the @connections-during-$connect scenario cannot be driven

> _Note: this issue was identified against the code base at commit `18b73bc8ab2a15f401cc780f55dd2ab06d1eb303`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApi

## Description
Cause 1 of 1: the ApiEndpoint published for a WEBSOCKET API carries none of the documented execute-api host form, so a client that derives the socket address (and the management-API domainName/stage from it) from the API's own published endpoint cannot address the API at all. Failing check: apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes.

AWS: Smithy (com-amazonaws-apigatewayv2) documents Api$ApiEndpoint as "The URI of the API, of the form {api-id}.execute-api.{region}.amazonaws.com. The stage name is typically appended to this URI to form a complete path to a deployed API stage." For a WEBSOCKET protocol API the scheme is wss, so the value is of the form wss://{api-id}.execute-api.{region}.amazonaws.com — the first DNS label is the API id returned by CreateApi, the remainder is the execute-api service host for the API's region. The @connections management endpoint a $connect handler builds from requestContext (https://{domainName}/{stage}) is the same host.

Emulator: GetApi returns an ApiEndpoint whose scheme is wss but whose authority is the bare listener address — the host's first label is the loopback literal 127.0.0.1, not the API id, and nothing in it is an execute-api host. Replay output: "AssertionError: a WebSocket API's ApiEndpoint must be wss:// on the <api-id>.execute-api host; got scheme 'wss', host starting '127.0.0.1'" (the check compares the host's leading label against the api id it just created; the api id in a given run is a generated value, the requirement is the label/host SHAPE).

Why: a client that does what AWS's own docs and every SDK sample do — take ApiEndpoint, append the stage, and connect, or hand the host to boto3 as the apigatewaymanagementapi endpoint — gets an address that is not the API's. It cannot distinguish one API from another (every API is published on the same loopback authority), it cannot route by the api-id label, and anything keyed on the execute-api host (custom-domain mapping, SigV4 host canonicalization, DNS) has no host to key on. In this check the whole post-to-connection-during-$connect contract (whether @connections refuses with GoneException until the handshake completes) is unreachable because the endpoint under test is unaddressable.

Fix: the apigatewayv2 control-plane read/serialization path that composes Api$ApiEndpoint (and the value the WebSocket data plane reports as requestContext.domainName for the derived @connections endpoint). The composed value must be wss://{api-id}.execute-api.{region}.<suffix> with the api-id as the first label, and that host must be one the emulator actually serves, so the endpoint is both well-formed and reachable. Related open issues describe the same ApiEndpoint composition for HTTP APIs and should be reconciled with this one rather than treated as covering it: 20261229T231120Z-apigatewayv2-apiendpoint-is-published-as-a-bare-listener.md, 20261220T040007Z-apigatewayv2-cloudformation-api-apiendpoint-getapi-and-fn-getatt.md, 20261127T014922Z-apigatewayv2-cloudcontrol-cloudformation-apigatewayv2-getapi-publishes-apiendpoint-as-a-path-style.md — none of them is marked as owning this check's replay key, and none covers the WEBSOCKET/@connections path this check exercises.

Traces: apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes (mismatch), assertion raised at check line 269 before any @connections call could be made.

## Evidence
Expected (AWS, per Smithy doc on Api$ApiEndpoint): GetApi/CreateApi on a WEBSOCKET API publishes ApiEndpoint = wss://{api-id}.execute-api.{region}.amazonaws.com — scheme wss, host whose first label is the API id and whose remainder is the region's execute-api host; appending /{stage} yields the connectable stage URI, and the same host appears as requestContext.domainName for the @connections management endpoint.

Actual (emulator): scheme is wss but the host is the listener authority, first label '127.0.0.1'. Replay detail: `AssertionError: a WebSocket API's ApiEndpoint must be wss:// on the mp67t4dbd4.execute-api host; got scheme 'wss', host starting '127.0.0.1'` — 'mp67t4dbd4' is the api id generated in that run (a per-run value, not a requirement); the requirement is that the leading label equals the api id and the host is an execute-api host. The check aborts there, so the post-to-connection-during-$connect behaviour (GoneException vs success before the handshake completes) is never exercised.

## Steps to Reproduce
1. CreateApi(Name=<name>, ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action') and note the returned ApiId.
2. Create $connect and $default routes with an AWS_PROXY integration to a Lambda, then CreateStage/CreateDeployment for stage 'probe'.
3. Call GetApi(ApiId=<id>) and read ApiEndpoint.
4. Observe the value is wss://127.0.0.1:<port>... — its first DNS label is the loopback literal, not <ApiId>, and it is not an execute-api host. AWS returns wss://<ApiId>.execute-api.<region>.amazonaws.com.
5. Consequently, connecting to urlsplit(ApiEndpoint) + '/probe' cannot reach the API under its own identity, and the $connect handler's boto3 apigatewaymanagementapi client built from requestContext domainName/stage has no corresponding host.
Replay: run the behavioral suite and observe apigatewaymanagementapi.post-during-connect-route-refused-until-handshake-completes.
