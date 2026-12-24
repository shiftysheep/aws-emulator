Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__lambda.gateway-http-request-interceptor-method-change-rejected bedrock-agentcore__lambda.gateway-http-target-interceptor-reads-gateway-client-context bedrock-agentcore__lambda.gateway-http-target-request-interceptor-refusal-short-circuits-target-rejected bedrock-agentcore__lambda.gateway-http-target-response-interceptor-receives-buffered-target-response bedrock-agentcore__lambda.gateway-passthrough-targets-reach-each-iam-auth-function-url-signed-by-the-gateway-role
Issue-Key: bedrock-agentcore__lambda.gateway-http-request-interceptor-method-change-rejected|run#27|AssertionError|assert json.loads(seen["body"]) == {**sent, "methodSeen": "POST"}, (
Issue-Key: bedrock-agentcore__lambda.gateway-http-target-interceptor-reads-gateway-client-context|run#30|JSONDecodeError|report = json.loads(text)
Issue-Key: bedrock-agentcore__lambda.gateway-http-target-request-interceptor-refusal-short-circuits-target-rejected|run#36|AssertionError|assert _body(control_answer, passed) == passed, (
Issue-Key: bedrock-agentcore__lambda.gateway-http-target-response-interceptor-receives-buffered-target-response|run#31|AssertionError|assert got == expected, (
Issue-Key: bedrock-agentcore__lambda.gateway-passthrough-targets-reach-each-iam-auth-function-url-signed-by-the-gateway-role|run#14|AssertionError|assert (seen["callerArn"] or "").startswith(caller_prefix), (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57c5ecca6b558798f61704856355d336835049aa

# bedrock-agentcore__lambda: 4 net-new gateway-interceptor causes — REQUEST interceptor rewrites and short-circuit responses are discarded, RESPONSE interceptor rewrites are discarded, and targets are called with the caller's identity instead of the gateway role

> _Note: this issue was identified against the code base at commit `57c5ecca6b558798f61704856355d336835049aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeGatewayTarget

## Description
Four independent net-new root causes in the AgentCore gateway's HTTP-target data plane. The open issues 20261201T120000Z-bedrock-agentcore-lambda-gateway-http-passthrough-gatewayurl-host-openapi-tools.md and 20261222T133952Z-bedrock-agentcore-lambda-the-gateway-s-http-target.md cover neighbouring gateway failures and own other checks in this service; they do not carry the replay keys below, so these causes are filed here and those issues are named for cross-reference.

Cause 1 of 4: a REQUEST interceptor's rewritten request is discarded — the target receives the caller's original request.
AWS: recorded behavior only (interceptorConfigurations / interceptionPoints are a gateway control-plane concept with no request shape in the bedrock-agentcore Smithy model). An interceptor registered at interceptionPoint REQUEST is invoked with the gateway request and returns a modified request; the gateway forwards THAT request — its method, path, headers and body — to the target. Recorded behavior: the target reports the interceptor's rewritten body (and the method the interceptor set).
Emulator: the target receives the caller's untouched body; the interceptor's rewrite is dropped. The interceptor Lambda is invoked (so the wiring exists) but its output is never read back into the outbound request.
Why: every request-shaping use of an interceptor — header injection, body enrichment, path or method normalisation — silently has no effect. A client testing an interceptor against the emulator sees a target that behaves as if no interceptor were configured, so a broken interceptor and a correct one are indistinguishable.
Fix: the gateway's HTTP-target invocation path — apply the REQUEST interceptor's returned request (method, path, headers, body) to the outbound target call.
Traces: bedrock-agentcore__lambda.gateway-http-request-interceptor-method-change-rejected.

Cause 2 of 4: a REQUEST interceptor that answers the request itself produces an empty gateway response.
AWS: recorded behavior only — an interceptor at REQUEST may answer the request instead of letting it reach the target; the gateway then returns the interceptor's own status, headers and body to the caller. Recorded behavior: HTTP 200 with the interceptor's JSON body, which carries what the interceptor was handed (the payload's top-level keys — ['http'] for an HTTP target — the request method, path and body, and the gateway values GATEWAY_ARN, GATEWAY_ACCOUNT_ID and REQUEST_ID from the invocation's client context).
Emulator: HTTP 200 with an EMPTY body — nothing parses as JSON (json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)). The status line is right and the body is gone.
Why: a caller receives a 200 it cannot parse; a success status with no payload is worse than a refusal, because client code treats it as a valid answer. It also makes the gateway's interceptor client-context contract (GATEWAY_ARN / GATEWAY_ACCOUNT_ID / REQUEST_ID) unobservable.
Fix: the gateway's HTTP-target invocation path — return the REQUEST interceptor's own response body and headers to the caller when the interceptor short-circuits, and populate the interceptor invocation's client context with the gateway ARN, account id and request id.
Traces: bedrock-agentcore__lambda.gateway-http-target-interceptor-reads-gateway-client-context.

Cause 3 of 4: a RESPONSE interceptor's rewritten response is discarded — the caller receives the target's raw response.
AWS: recorded behavior only — an interceptor registered at interceptionPoint RESPONSE is invoked with the buffered target response (its status, a streaming flag and the decoded body) together with the request, and the body it returns is what the gateway sends to the caller. Recorded behavior: the caller sees the interceptor's rewrite (e.g. a document wrapping the target body alongside the status the interceptor saw), not the target's own body.
Emulator: the caller receives the target's unmodified body; the RESPONSE interceptor's output is dropped. This holds both for a plain target call and for the un-short-circuited leg of a request whose REQUEST interceptor refused a sibling request.
Why: response shaping — redaction, envelope wrapping, status translation, payload filtering — has no effect at all, so a gateway that leaks an unfiltered target response is indistinguishable from one that filters correctly.
Fix: the gateway's HTTP-target invocation path — pass the buffered target response to the RESPONSE interceptor and return the interceptor's response to the caller.
Traces: bedrock-agentcore__lambda.gateway-http-target-request-interceptor-refusal-short-circuits-target-rejected, bedrock-agentcore__lambda.gateway-http-target-response-interceptor-receives-buffered-target-response.

Cause 4 of 4: the gateway calls an IAM-auth target with the CALLER's identity instead of a session of its own role.
AWS: recorded behavior only — a gateway target configured with credentialProviderType GATEWAY_IAM_ROLE and an iamCredentialProvider is reached with SigV4 credentials of the gateway's own roleArn, so the target's authorizer reports a caller ARN that is an assumed-role session of that role (arn:aws:sts::<account>:assumed-role/<gateway-role>/<session>). The caller's own principal is never presented to the target.
Emulator: the target's function-URL authorizer reports the end caller's principal — an IAM user ARN of the form arn:aws:iam::<account>:user/<caller> — so the gateway forwarded the caller's credentials rather than assuming its role.
Why: the gateway's credential-isolation contract is broken. A target whose resource policy or authorizer trusts only the gateway role is reached by the caller's principal, so authorization decisions made in the emulator are the opposite of AWS's: calls that AWS permits can be denied, and calls AWS denies can succeed.
Fix: the gateway target invocation's credential provider — for GATEWAY_IAM_ROLE, assume the gateway's roleArn and sign the outbound target request with that session.
Traces: bedrock-agentcore__lambda.gateway-passthrough-targets-reach-each-iam-auth-function-url-signed-by-the-gateway-role.

## Evidence
Cause 1 — check gateway-http-request-interceptor-method-change-rejected: "the target got body '{\"order\": \"<id>\", \"quantity\": 4}', expected the interceptor's rewrite of {'order': '<id>', 'quantity': 4}" — the target echoed the caller's body verbatim instead of the interceptor's rewritten body with methodSeen 'POST'.

Cause 2 — check gateway-http-target-interceptor-reads-gateway-client-context: the POST to /<target>/invocations answered HTTP 200 (that assertion passed), then `json.loads(text)` raised "json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)" — the body was empty. Expected the interceptor's own JSON report with payloadKeys ['http'], the request path/method/body, and contextKeys including GATEWAY_ARN, GATEWAY_ACCOUNT_ID and REQUEST_ID.

Cause 3 — check gateway-http-target-response-interceptor-receives-buffered-target-response: "the gateway answered {'order': '<id>', 'lines': [1, 2, 3], 'state': 'accepted'}, expected the interceptor's rewrite of the buffered target response {'point': 'RESPONSE', 'targetStatus': 200, 'streaming': False, 'targetBody': {...}, 'requestMethod': 'POST'}". check gateway-http-target-request-interceptor-refusal-short-circuits-target-rejected: "the unheld POST answered '{\"order\": \"<id>\", \"lines\": [1, 2, 3], \"state\": \"accepted\"}', expected the target's body wrapped by the RESPONSE interceptor {'responseSaw': 200, 'inner': {...}}".

Cause 4 — check gateway-passthrough-targets-reach-each-iam-auth-function-url-signed-by-the-gateway-role: "the control function URL saw caller 'arn:aws:iam::<account>:user/<caller>', expected a session of the gateway's own role" — the authorizer's iam.userArn is the end caller's IAM user, not an assumed-role session of the gateway roleArn.

## Steps to Reproduce
1. Common setup: create a Lambda target behind a function URL, create a gateway (CreateGateway with roleArn and authorizerType AWS_IAM) and a gateway target (CreateGatewayTarget with targetConfiguration.http.passthrough.endpoint = the function URL and credentialProviderConfigurations=[{credentialProviderType: 'GATEWAY_IAM_ROLE', credentialProvider.iamCredentialProvider}]); wait for both to read READY, then SigV4-POST to <gatewayUrl>/<targetName>/invocations.
2. Cause 1: register an interceptor Lambda at interceptionPoints ['REQUEST'] that returns a MODIFIED request body (and method), then POST. Expect the target to report the interceptor's rewritten body; observe the caller's original body.
3. Cause 2: register an interceptor Lambda at interceptionPoints ['REQUEST'] that ANSWERS the request itself with a JSON body describing the payload keys, request line, body and its client-context gateway values, then POST. Expect HTTP 200 carrying that JSON; observe HTTP 200 with an empty body.
4. Cause 3: register an interceptor at interceptionPoints ['RESPONSE'] that wraps the buffered target response, then POST. Expect the caller to receive the wrapper document; observe the target's raw body.
5. Cause 4: give the Lambda function URL AuthType AWS_IAM and have the handler echo requestContext.authorizer.iam.userArn, then POST through the gateway. Expect an assumed-role session ARN of the gateway's roleArn; observe the end caller's IAM user ARN.
