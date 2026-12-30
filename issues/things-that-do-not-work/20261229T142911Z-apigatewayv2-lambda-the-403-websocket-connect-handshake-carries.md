Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__lambda.websocket-iam-route-grant-without-connect-grant-rejected
Issue-Key: apigatewayv2__lambda.websocket-iam-route-grant-without-connect-grant-rejected|run#38|AssertionError|assert message == expected, f"the 403 handshake said {message!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# apigatewayv2__lambda: the 403 WebSocket $connect handshake carries the bare body 'Forbidden' instead of AWS's execute-api authorization sentence

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: a SigV4 WebSocket handshake made by a principal that is granted execute-api:Invoke on a route but NOT on $connect is correctly refused 403, but the refusal body is a one-word message.
AWS: an execute-api authorization refusal carries the IAM authorization sentence, whose fixed text is 'User: <principal-arn> is not authorized to perform: execute-api:Invoke on resource: <api-id>/<stage>/<route-key> because no identity-based policy allows the execute-api:Invoke action'. The fixed parts are 'User: ', ' is not authorized to perform: execute-api:Invoke on resource: ', ' because no identity-based policy allows the execute-api:Invoke action'; the variable parts are the caller's assumed-role ARN with its session name, and the api-id/stage/route-key triple taken from the request and the emulator's state (the route key here is $connect). Recorded behavior confirms this text is the 403 body of the handshake. No modelled error shape applies — the WebSocket handshake is served by the execute-api data plane, not a modelled apigatewayv2 operation.
Emulator: the 403 handshake body is the single word 'Forbidden'.
Why: a client (or an operator debugging a grant) cannot tell WHICH principal, action or route was refused, so the common 'granted the route but not $connect' misconfiguration is indistinguishable from any other 403.
Fix: the execute-api WebSocket handshake authorizer's refusal serializer — it must render the IAM authorization sentence with the caller ARN and the api/stage/route it evaluated, not a status reason phrase.
Traces: apigatewayv2__lambda.websocket-iam-route-grant-without-connect-grant-rejected.

## Evidence
AssertionError: the 403 handshake said 'Forbidden', expected 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: execute-api:Invoke on resource: <api-id>/<stage>/$connect because no identity-based policy allows the execute-api:Invoke action'. Status 403 is correct; only the body/message diverges.

## Steps to Reproduce
1. Create a WEBSOCKET API with AWS_IAM authorization on a custom route and a Lambda integration.
2. Attach a policy to the caller role granting execute-api:Invoke on the custom route only, not on $connect.
3. Perform a SigV4-signed WebSocket handshake and read the 403 response body.
