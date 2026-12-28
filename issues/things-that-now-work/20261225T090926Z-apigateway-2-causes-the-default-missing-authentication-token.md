Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals|run#26|AssertionError|assert missing == (403, None, '{"message":"Missing Authentication Token"}'), (
Issue-Key: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected|_refused#14|Timeout|time.sleep(3)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 51845c6b37e41634e036837b5520a19a726506a9

# apigateway: 2 causes — the default MISSING_AUTHENTICATION_TOKEN gateway-response body is served with a trailing newline, and a REST API's TLS-1.3-only securityPolicy is never enforced at the stage endpoint

> _Note: this issue was identified against the code base at commit `51845c6b37e41634e036837b5520a19a726506a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Two net-new root causes in the apigateway data plane.

Cause 1 of 2: the default MISSING_AUTHENTICATION_TOKEN gateway-response body carries a trailing newline AWS does not send.
AWS: an invoke of a path the deployed REST stage has no resource for is refused by the built-in MISSING_AUTHENTICATION_TOKEN gateway response (Smithy: apigateway GatewayResponseType enum includes MISSING_AUTHENTICATION_TOKEN; the type is one of the built-ins PutGatewayResponse can customize). Its default answer is HTTP 403 with x-amzn-ErrorType: MissingAuthenticationTokenException and the body exactly `{"message":"Missing Authentication Token"}` — a single JSON object, no trailing whitespace and no terminating newline. The fixed text is the whole document: `{"message":` and the literal message `Missing Authentication Token`; there is no variable part at all for this type (the only per-request values on this answer live in headers, e.g. x-amzn-RequestId).
Emulator: it serves the same status, the same error type and the same JSON, but appends a 0x0A byte: the body read back is `'{"message":"Missing Authentication Token"}\n'`. The replayed check compares `(status, header, text)` and diverges only on that byte.
Why: a client that byte-compares the refusal body, hashes it, or asserts Content-Length / $context.responseLength against the documented document sees a 42-byte body where AWS sends 41, and any equality test on the gateway-response document fails. Because the same answer is what a customized gateway response replaces, a caller cannot distinguish "uncustomized default" from "customized to add a newline".
Fix: the data-plane gateway-response serializer for the built-in (uncustomized) response types in the apigateway invoke path — it must emit the default body verbatim with no line terminator appended. Note this is the same defect class as the open issues 20261220T141403Z-apigateway-lambda-every-default-gateway-response-body-on.md and 20261220T141403Z-apigateway-lambda-secretsmanager-the-403-authorizer-deny-and.md, which cover the Lambda-integration and authorizer paths; neither covers MISSING_AUTHENTICATION_TOKEN on a MOCK-integration REST stage, so this is filed separately.
Traces: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals (the check's customized THROTTLED/QUOTA_EXCEEDED assertions all passed; only the uncustomized MISSING_AUTHENTICATION_TOKEN body diverged).

Cause 2 of 2: a REST API created with a TLS-1.3-only securityPolicy still completes a TLS 1.2 handshake, so the check makes no progress inside its budget.
AWS: CreateRestApi accepts `securityPolicy` (Smithy: CreateRestApiRequest.securityPolicy -> SecurityPolicy enum, whose values include SecurityPolicy_TLS13_1_3_2025_09) together with `endpointAccessMode` ("Only available for RestApis that use security policies that start with SecurityPolicy_"), and GetRestApi echoes the stored value back on RestApi.securityPolicy. Under SecurityPolicy_TLS13_1_3_2025_09 the API's endpoint negotiates TLS 1.3 only: a client pinned to TLS 1.2 is refused at the TLS layer with an alert (no HTTP answer at all), while the same signed request over TLS 1.3 is served 200; an API left on the default policy still serves a TLS-1.2-only client.
Emulator: the check never reaches a verdict — it is reported as `Check timed out after 60.0s`. Hypothesis: the emulator stores securityPolicy but does not bind it to the endpoint's TLS parameters, so the `_refused` probe (which polls a TLS-1.2-pinned signed GET for up to 60 s waiting for an ssl.SSLError and treats a reset or timeout as NOT the policy's refusal) keeps being answered over TLS 1.2 and burns the entire check budget. The alternative reading — that the stage never served 200 over either version — is equally the emulator's data plane.
Why: a client or test that relies on the security policy to keep legacy TLS off an endpoint gets a connection AWS would have rejected; a compliance assertion ("TLS 1.2 is refused") silently passes against an endpoint that accepts it, and the stored securityPolicy becomes decoration rather than configuration.
Fix: the REST API endpoint's TLS termination in the data plane must derive its minimum/maximum protocol version from the API's stored securityPolicy (and honour endpointAccessMode), and the CreateRestApi/GetRestApi handlers must persist and echo it.
Traces: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected.

## Evidence
Cause 1 — apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals:
  assert missing == (403, None, '{"message":"Missing Authentication Token"}')
  AssertionError: an unmapped path answered (403, None, '{"message":"Missing Authentication Token"}\n')
  Expected body (AWS): {"message":"Missing Authentication Token"}   (41 bytes, no terminator)
  Actual body (emulator): {"message":"Missing Authentication Token"}\n (42 bytes, trailing LF)
  Status 403 and x-amzn-ErrorType MissingAuthenticationTokenException both matched.

Cause 2 — apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected:
  Error: Check timed out after 60.0s
  Expected: a TLS-1.2-pinned SigV4 GET of the stage under securityPolicy SecurityPolicy_TLS13_1_3_2025_09 raises ssl.SSLError (TLS alert, no HTTP response), while the same request over TLS 1.3 returns 200 with the MOCK payload, and a default-policy API serves the TLS-1.2 client.
  Actual: no verdict reached — the TLS-1.2 refusal is never observed; the check's 60 s refusal poll (which explicitly does not accept a reset or timeout as a refusal) exhausts the whole check budget.

## Steps to Reproduce
Cause 1:
1. CreateRestApi (endpointConfiguration types=[REGIONAL]); add a MOCK GET resource and CreateDeployment to a stage.
2. GET https://<stage-base>/nowhere — a path no resource matches.
3. Observe the 403 refusal body byte-for-byte: the emulator returns `{"message":"Missing Authentication Token"}\n`; AWS returns `{"message":"Missing Authentication Token"}` with no trailing newline.

Cause 2:
1. CreateRestApi with securityPolicy="SecurityPolicy_TLS13_1_3_2025_09" and endpointAccessMode="BASIC"; add a MOCK GET on the root resource and CreateDeployment to stage "probe".
2. GetRestApi and confirm securityPolicy is echoed back.
3. Issue a SigV4-signed GET of the stage URL with an ssl.SSLContext pinned to minimum_version=maximum_version=TLSv1_2.
4. AWS fails the handshake with a TLS alert (ssl.SSLError); the emulator answers the request, and a TLS 1.3 request immediately afterwards must still be served 200.
