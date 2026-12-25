Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__lambda.http-api-authorizer-payload-format-3-0-rejected-1-0-and-2-0-shape-the-event apigatewayv2__lambda.websocket-authorizer-event-has-no-path-parameters-and-a-connect-below-the-stage-rejected
Issue-Key: apigatewayv2__lambda.http-api-authorizer-payload-format-3-0-rejected-1-0-and-2-0-shape-the-event|run#11|AssertionError|assert got == want, f"CreateAuthorizer with payload format 3.0 answered {got!r}, want {want!r}"
Issue-Key: apigatewayv2__lambda.websocket-authorizer-event-has-no-path-parameters-and-a-connect-below-the-stage-rejected|run#24|AssertionError|raise AssertionError("a handshake on a path below the stage was upgraded")
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5c8463bb73772a0aec29148ce0bf3934685d04d6

# apigatewayv2__lambda: 2 net-new causes — CreateAuthorizer's unsupported-payload-format message is reworded, and a WebSocket handshake on a path below the stage is upgraded instead of refused

> _Note: this issue was identified against the code base at commit `5c8463bb73772a0aec29148ce0bf3934685d04d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Two distinct root causes.

Cause 1 of 2: the refusal message for an unsupported AuthorizerPayloadFormatVersion is not AWS's.
  AWS: a REQUEST authorizer on an HTTP API accepts only payload format 1.0 or 2.0; any other value is refused 400 BadRequestException "AuthorizerPayloadFormatVersion 3.0 is not supported" — fixed text around the rejected version, which is copied from the request (Smithy: CreateAuthorizer.AuthorizerPayloadFormatVersion is StringWithLengthBetween1And64; errors include BadRequestException httpError 400, so the wording is recorded behavior).
  Emulator: answers BadRequestException 'AuthorizerPayloadFormatVersion must be one of 1.0, 2.0, got 3.0' — its own enumeration-style message.
  Why: tooling that matches AWS's phrasing (or records it as a fixture) does not recognize the refusal; the code and status are right, so only the message diverges.
  Fix: the CreateAuthorizer handler's AuthorizerPayloadFormatVersion validation in the apigatewayv2 service crate.
  Traces: apigatewayv2__lambda.http-api-authorizer-payload-format-3-0-rejected-1-0-and-2-0-shape-the-event.

Cause 2 of 2: a WebSocket handshake addressed below the stage is upgraded.
  AWS: a WEBSOCKET stage is served at 'wss://<api-id>.execute-api.<region>.amazonaws.com/<stage>' exactly; a handshake whose request target carries any additional path segment under the stage does not reach the API and is NOT upgraded — the connection is refused rather than switched to 101, so a client never gets a socket below the stage. Recorded behavior only.
  Emulator: the handshake on a path below the stage completes the upgrade (AssertionError: a handshake on a path below the stage was upgraded).
  Why: a client that mis-forms its URL gets a working socket from the emulator and a failing one from AWS; worse, the $connect authorizer's event contract (which must carry no pathParameters) is graded against a connection AWS would never give.
  Fix: the execute-api WEBSOCKET front door's request-target matching in the apigatewayv2 service crate — only the exact '/<stage>' target may be upgraded.
  Traces: apigatewayv2__lambda.websocket-authorizer-event-has-no-path-parameters-and-a-connect-below-the-stage-rejected.

## Evidence
Cause 1: AssertionError: CreateAuthorizer with payload format 3.0 answered ('BadRequestException', 'AuthorizerPayloadFormatVersion must be one of 1.0, 2.0, got 3.0'), want ('BadRequestException', 'AuthorizerPayloadFormatVersion 3.0 is not supported').
Cause 2: AssertionError: a handshake on a path below the stage was upgraded — the check connects to <stage-url>/<extra-segment> and requires the upgrade to be refused.

## Steps to Reproduce
1. CreateApi(ProtocolType='HTTP'); CreateAuthorizer(AuthorizerType='REQUEST', AuthorizerUri=<lambda invoke arn>, IdentitySource=[...], AuthorizerPayloadFormatVersion='3.0') -> compare the refusal message; 1.0 and 2.0 are accepted.
2. CreateApi(ProtocolType='WEBSOCKET'); add a $connect route with a REQUEST authorizer and an 'inspect' route; CreateDeployment + CreateStage(StageName='fixed'); open a WebSocket to wss://<endpoint>/fixed/<extra> -> AWS does not upgrade it.
