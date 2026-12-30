Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals|run#25|AssertionError|assert unsigned == (403, None, '{"message":"Missing Authentication Token"}\n'), (
Issue-Key: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected|_refused#14|Timeout|time.sleep(3)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: f3a6f41d428450193b5969617bbb32766a905c1f
Issue-Resolution: PARTIAL — cause 1, the default MISSING_AUTHENTICATION_TOKEN body's terminator, is fixed (its replay key reports `fixed`); cause 2, the TLS-1.3-only `securityPolicy` at the stage endpoint, stays still_failing and is blocked in the read-only core at `vendor/server/src/listeners.rs:192` (see "Resolution" below)

# apigateway: 2 causes — the default MISSING_AUTHENTICATION_TOKEN body is served without its terminating newline, and a REST API's TLS-1.3-only securityPolicy is still not enforced at the stage endpoint

## Resolution — one cause fixed, one blocked in the core

* **Cause 1 (the default MISSING_AUTHENTICATION_TOKEN body's terminator) — fixed.** Where a
  gateway-response default body ENDS is now a property of the REFUSAL rather than of its response
  type (`src/service/invoke/gateway_refusal.rs`: `GatewayRefusal::document_ending`, appended by
  `default_refusal_body` to each of its three renderings). A refusal about the request's
  CREDENTIAL — a method whose authorization required one, reached with none
  (`MISSING_AUTHENTICATION_CREDENTIAL`, raised by `method_authorization::authorization_refusal`
  for an `AWS_IAM` method reached unsigned and by `response_cache::invalidation_refusal` for the
  cache-invalidation ask a stage requires authorization for) — is served as the rendered document
  followed by one line terminator, while the refusal of a request the deployment can place no
  ROUTE for, answered through that same response type, still ends at its document, as does every
  other class and every body an api's own `responseTemplates` rendered. That is what the two
  recordings this tree holds for the type show, and it is why the ending could not be a single
  shared body constant. Pinned by the unit table
  `a_default_refusal_body_carries_the_ending_its_class_states` and by the suites
  `tests/all/default_gateway_response_body_terminator.rs` and
  `tests/all/default_body_terminator_beside_other_customizations.rs`, which read the served bytes
  and the announced length for both halves of the type across three apis.
* **Cause 2 (a TLS-1.3-only `securityPolicy` at the stage endpoint) — NOT fixed, blocked in
  `vendor/`.** The control-plane half is already correct: `securityPolicy` and
  `endpointAccessMode` are persisted and echoed (`src/ops/create_rest_api.rs`,
  `src/ops/get_rest_api.rs`, `src/ops/update_rest_api.rs`, validated by
  `src/state/rest_api_security_policy.rs` and `src/state/endpoint_access_mode.rs`), and the replay
  gets past the `GetRestApi` echo and the TLS-1.3 `200` before timing out in its TLS-1.2 refusal
  poll. What cannot be built from a service crate is the TLS termination. A REST API's stage is
  reached at the api's own `execute-api` host, which resolves to the emulator's OWN data port —
  the port `core/router/src/main.rs` serves — whose rustls configuration is built in the read-only
  core by `Listeners::rustls_server_config` (`vendor/server/src/listeners.rs:192`, all that
  `Listeners::tls_upgrader` at line 244 lends out): it takes no minimum or maximum protocol
  version and exposes none per connection or per SNI name, and no service ever sees the handshake.
  The one way a service in this tree binds TLS versions is a listener of its OWN whose `host:port`
  a MODEL MEMBER publishes for a client to dial — `DomainName$regionalDomainName` does that
  (`src/state/custom_domain_endpoint.rs`, with the floor derived from `securityPolicy` in
  `src/service/custom_domain_socket.rs`) — and a REST API models no such member, so a per-api
  listener here would be an address no client resolves or dials. **Required core change:** have
  the emulator's own data port take a minimum and maximum TLS protocol version a service can
  register per endpoint host (SNI), so the floor a stored `securityPolicy` states is applied to
  the handshake and a `ClientHello` offering no admitted version is refused with an alert. Nothing
  was changed for this cause: no refusal re-worded, no endpoint announced.

> _Note: this issue was identified against the code base at commit `f3a6f41d428450193b5969617bbb32766a905c1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRestApi

## Description
Two net-new root causes in the apigateway data plane. Both must be closed before submitting.

Cause 1 of 2: the default MISSING_AUTHENTICATION_TOKEN gateway-response body is served without the terminating newline AWS sends.
AWS: an unsigned request to a method whose authorizationType is AWS_IAM is refused by the built-in MISSING_AUTHENTICATION_TOKEN gateway response (Smithy: com.amazonaws.apigateway#GatewayResponseType enum includes MISSING_AUTHENTICATION_TOKEN). The answer is HTTP 403 and, per the recorded behavior for this path, the body `{"message":"Missing Authentication Token"}` followed by a single 0x0A line terminator. The whole document is fixed text for this response type — `{"message":` plus the literal message `Missing Authentication Token` plus the terminator — with no variable part in the body at all; per-request values appear only in headers.
Emulator: the status 403 is right and the JSON text is right, but the 0x0A is not emitted — the body is `'{"message":"Missing Authentication Token"}'` (41 bytes) where AWS sends 42. Every customized gateway response this check installs (its reshaped templates for the policy and signature refusal types) matched, so the divergence is confined to the uncustomized built-in default.
Why: a client that byte-compares the refusal document, hashes it, or asserts Content-Length / $context.responseLength against the document AWS serves sees one byte fewer than AWS sends, and any equality test on the gateway-response body fails.
Regression note: the resolved issue 20261219T194101Z-apigateway-3-causes-the-default-missing-authentication-token.md already claimed this exact terminator, and the resolved 20261225T090926Z-apigateway-2-causes-the-default-missing-authentication-token.md then removed it; the byte is now absent again. Do NOT fix by flipping a global flag — the still-open 20261225T090926Z-apigateway-lambda-logs-the-default-missing-authentication-token.md reports the OPPOSITE direction (a trailing newline AWS does not send) on the no-matching-resource refusal of a MOCK stage, so the terminator differs per refusal path and the AWS_IAM/unsigned-invoke path must be corrected on its own rather than by changing one shared body constant.
Fix: the data-plane gateway-response serializer for uncustomized built-in response types on the execute-api invoke path.
Traces: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals.

Cause 2 of 2: a REST API created with a TLS-1.3-only securityPolicy still answers a TLS-1.2-pinned client, so the scenario never reaches a verdict.
AWS: CreateRestApi accepts `securityPolicy` (Smithy: CreateRestApiRequest.securityPolicy -> SecurityPolicy enum, whose values include SecurityPolicy_TLS13_1_3_2025_09) alongside `endpointAccessMode` (EndpointAccessMode enum), and GetRestApi echoes the stored value back on RestApi.securityPolicy. Under SecurityPolicy_TLS13_1_3_2025_09 the API's stage endpoint negotiates TLS 1.3 only: a client pinned to minimum_version=maximum_version=TLSv1_2 is refused at the TLS layer with an alert and gets no HTTP answer at all, while the same SigV4-signed request over TLS 1.3 is served 200; an API left on the default policy still serves the TLS-1.2-only client.
Emulator: the check produces no verdict — it is reported as `Check timed out after 60.0s`. Hypothesis: the emulator stores securityPolicy but never binds it to the endpoint's TLS parameters, so the check's refusal probe — which polls a TLS-1.2-pinned signed GET waiting for an ssl.SSLError and deliberately does NOT accept a reset or a timeout as the policy's refusal — keeps being answered over TLS 1.2 and consumes the whole check budget. The alternative reading, that the stage never served 200 over either version, is equally this emulator's data plane.
Why: a client relying on the security policy to keep legacy TLS off the endpoint gets a connection AWS would have rejected at the handshake; a compliance assertion of the form "TLS 1.2 is refused" passes against an endpoint that in fact accepts it, and the stored securityPolicy is decoration rather than configuration. This is the overly-permissive direction, which is why this bundle is HIGH.
Regression note: the resolved issue 20261225T090926Z-apigateway-2-causes-the-default-missing-authentication-token.md carried this same check as its Cause 2; the behavior is unchanged.
Fix: TLS termination for the REST stage endpoint in the data plane must derive its minimum/maximum protocol version from the API's stored securityPolicy (and honour endpointAccessMode), and the CreateRestApi/GetRestApi handlers must persist and echo both members.
Traces: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected.

## Evidence
Cause 1 — apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals, check_apigateway_custom_gateway_responses_reshape_policy_and_signature_refusals.py line 171:
  assert unsigned == (403, None, '{"message":"Missing Authentication Token"}\n')
  AssertionError: an unsigned call to the AWS_IAM method answered (403, None, '{"message":"Missing Authentication Token"}')
  Expected body (AWS):      {"message":"Missing Authentication Token"}\n   (42 bytes, trailing LF)
  Actual body (emulator):   {"message":"Missing Authentication Token"}     (41 bytes, no terminator)
  Status 403 matched; the sole divergence is the missing 0x0A. The check's customized gateway responses all matched.

Cause 2 — apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected:
  Error: Check timed out after 60.0s
  Expected: with securityPolicy=SecurityPolicy_TLS13_1_3_2025_09 and endpointAccessMode=BASIC, a TLS-1.2-pinned SigV4 GET of the stage raises ssl.SSLError (a TLS alert, no HTTP response), the same request over TLS 1.3 returns 200 with the MOCK payload, and a default-policy API still serves the TLS-1.2 client.
  Actual: no verdict reached — the TLS-1.2 refusal is never observed; the check's refusal poll, which explicitly rejects a reset or a timeout as a refusal, exhausts the whole 60 s check budget.

## Steps to Reproduce
Cause 1:
1. CreateRestApi (endpointConfiguration types=[REGIONAL]); CreateResource + PutMethod(httpMethod=GET, authorizationType="AWS_IAM") + PutIntegration(type=MOCK) + PutMethodResponse/PutIntegrationResponse; CreateDeployment to a stage.
2. PutGatewayResponse for the policy and signature refusal types with a custom responseTemplate (these are the check's positive controls and pass).
3. GET the AWS_IAM method on the stage with NO SigV4 signature.
4. Read the 403 body byte-for-byte: the emulator returns `{"message":"Missing Authentication Token"}` with no line terminator; AWS returns the same document followed by a single 0x0A.

Cause 2:
1. CreateRestApi with securityPolicy="SecurityPolicy_TLS13_1_3_2025_09" and endpointAccessMode="BASIC"; PutMethod(GET, AWS_IAM) + PutIntegration(MOCK) on the root resource; CreateDeployment to stage "probe".
2. GetRestApi and confirm securityPolicy is echoed back on the RestApi.
3. Issue a SigV4-signed GET of the stage URL through an ssl.SSLContext pinned to minimum_version=maximum_version=TLSv1_2.
4. AWS fails the handshake with a TLS alert (ssl.SSLError) and returns no HTTP response; the emulator answers the request instead. Immediately afterwards a TLS-1.3 request must still be served 200, proving the refusal is the version's and not an outage.
