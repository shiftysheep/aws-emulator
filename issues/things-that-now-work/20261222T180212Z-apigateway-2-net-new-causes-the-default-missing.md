Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals|run#25|AssertionError|assert unsigned == (403, None, '{"message":"Missing Authentication Token"}\n'), (
Issue-Key: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected|_refused#14|Timeout|time.sleep(3)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 012f4ac0c85e9ad844763f3d23dec2c71d527554

# apigateway: 2 net-new causes — the default MISSING_AUTHENTICATION_TOKEN gateway-response body on an execute-api stage omits its terminating newline, and a TLS 1.3-only securityPolicy REST API never reaches a verdict

> _Note: this issue was identified against the code base at commit `012f4ac0c85e9ad844763f3d23dec2c71d527554`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Two distinct net-new defects in the apigateway data plane, both grounded in failing behavioral checks that the suite did not mark ALREADY FILED or OWNED.

Cause 1 of 2: the DEFAULT MISSING_AUTHENTICATION_TOKEN gateway response served at an execute-api stage address omits the terminating newline of its body.
Check: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals
AWS: recorded behavior only — the Smithy model enumerates GatewayResponseType including MISSING_AUTHENTICATION_TOKEN but does not state the default body bytes. The recording shows that an unsigned (no Authorization header) request to a method whose authorizationType is AWS_IAM is answered 403 with body `{"message":"Missing Authentication Token"}` followed by a single LF (0x0A) and with no gateway-response header applied (the check customized ACCESS_DENIED/INVALID_SIGNATURE/EXPIRED_TOKEN only, so MISSING_AUTHENTICATION_TOKEN keeps its default representation). Fixed text of the message: `Missing Authentication Token`; it carries no variable part. The status 403 and the single-member JSON object `{"message":"<text>"}` plus the trailing newline are the requirement; the newline is part of the default body, not of a customized template.
Emulator: answers 403 with `{"message":"Missing Authentication Token"}` and NO trailing newline, so the body is one byte short of AWS's. Replay assertion: `an unsigned call to the AWS_IAM method answered (403, None, '{"message":"Missing Authentication Token"}')`.
Why: a client (or a proxy/test harness) that compares the refusal body byte-for-byte, hashes it, or length-delimits it sees a different payload than AWS sends, so the AWS_IAM refusal path cannot be verified against the emulator. Everything else in this check — the customized ACCESS_DENIED 451, the two INVALID_SIGNATURE 401s, and the signed 200 — matched, so this single byte is the whole divergence.
Fix: the gateway-response rendering for the built-in/default response types in the REST data-plane handler — the component that serializes a default gateway response body (as opposed to a customized responseTemplates body) must emit the terminating newline. NOTE: open issue 20261221T103824Z-acm-apigateway-the-missing-authentication-token-gateway-response--r2.md reports the same missing newline for a REST CUSTOM DOMAIN host; this cause is the same body served at the execute-api stage address and was not marked OWNED by it, so the two should be fixed together in that shared serializer.
Traces: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals

Cause 2 of 2: a REST API created with a TLS 1.3-only securityPolicy does not produce the modeled behavior; the scenario makes no progress and is killed at the replay budget.
Check: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected
AWS: Smithy: CreateRestApi input member `securityPolicy` targets enum SecurityPolicy, whose values include `SecurityPolicy_TLS13_1_3_2025_09`; `endpointAccessMode` targets enum EndpointAccessMode; the output shape RestApi echoes both members back, so GetRestApi must report `securityPolicy` as stored. Recorded behavior: an API on the default policy serves a SigV4-signed GET over a TLS 1.2-only handshake and returns the MOCK integration body; an API created with `securityPolicy=SecurityPolicy_TLS13_1_3_2025_09` serves the same signed GET over TLS 1.3 and refuses a TLS 1.2-only client with a TLS alert at the transport layer (no HTTP status at all), while TLS 1.3 keeps being served immediately afterwards.
Emulator: the check never reaches any of those assertions — it is killed by the 60 s replay cap (`Check timed out after 60.0s`) with no verdict, i.e. one of the stage-serving polls (`_served`, deadline 420 s) or the refusal poll (`_refused`, deadline 60 s) never satisfies its condition. Hypothesis: `securityPolicy`/`endpointAccessMode` are not carried through CreateRestApi/GetRestApi and the stage listener negotiates a single TLS version regardless of the policy, so either the TLS 1.3-pinned client is never served or the TLS 1.2-pinned client is never refused.
Why: a client that pins a minimum TLS version, or that reads back `securityPolicy` from GetRestApi to confirm its hardening posture, gets no answer at all from the emulator — the entire security-policy surface of a REST API is unobservable, and a caller cannot distinguish "policy enforced" from "policy ignored".
Fix: CreateRestApi/GetRestApi state (persist and echo securityPolicy and endpointAccessMode) plus the execute-api stage TLS listener, which must constrain the negotiated TLS version to the API's security policy and abort a handshake outside it with a TLS alert rather than hanging or serving it.
Traces: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected

## Evidence
Cause 1 — check apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals, assertion at line 171 of the check:
  expected: (403, None, '{"message":"Missing Authentication Token"}\n')
  actual:   (403, None, '{"message":"Missing Authentication Token"}')
  AssertionError: an unsigned call to the AWS_IAM method answered (403, None, '{"message":"Missing Authentication Token"}')
The status (403), the absence of the x-refusal header (the default type was not customized) and the JSON text all match; only the terminating LF is missing.

Cause 2 — check apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected:
  Error: Check timed out after 60.0s — no assertion was reached, so no verdict.
  Expected, per the check: GetRestApi reports securityPolicy == 'SecurityPolicy_TLS13_1_3_2025_09'; a TLS 1.2-only signed GET of the default-policy stage negotiates 'TLSv1.2' and returns {"served": "tls-policy-probe"}; a TLS 1.3-only signed GET of the strict stage negotiates 'TLSv1.3' and returns the same body; a TLS 1.2-only client against the strict stage raises ssl.SSLError (TLS alert, no HTTP response); a TLS 1.3 request right after that refusal still answers 200.
  Actual: the emulator produced none of these within the budget.

## Steps to Reproduce
Cause 1:
1. CreateRestApi with endpointConfiguration {"types": ["REGIONAL"]}.
2. UpdateRestApi to set /policy to a resource policy allowing execute-api:Invoke on <api-arn>/* and denying it on <api-arn>/*/GET/sealed.
3. Create resources `open`, `sealed` (authorizationType NONE) and `signed` (authorizationType AWS_IAM), each a MOCK integration returning 200 with a JSON response template.
4. PutGatewayResponse for ACCESS_DENIED (451), INVALID_SIGNATURE (401) and EXPIRED_TOKEN (419) with a responseParameters header and a responseTemplate — note MISSING_AUTHENTICATION_TOKEN is deliberately NOT customized.
5. CreateDeployment to stage `guarded`.
6. GET <stage-url>/signed with NO Authorization header.
7. Observe the body: AWS returns `{"message":"Missing Authentication Token"}` plus a trailing newline; the emulator returns it without the newline.

Cause 2:
1. CreateRestApi (REGIONAL) with a GET / AWS_IAM MOCK integration returning a JSON body; CreateDeployment to a stage. This is the default-policy control.
2. CreateRestApi again with securityPolicy='SecurityPolicy_TLS13_1_3_2025_09' and endpointAccessMode='BASIC', same method/integration, CreateDeployment to a stage.
3. GetRestApi on the second API and read `securityPolicy`.
4. Issue a SigV4-signed GET of the control stage over a client context pinned to TLS 1.2 only (ssl minimum_version == maximum_version == TLSv1_2) — expect TLSv1.2 and 200.
5. Issue the same signed GET of the strict stage pinned to TLS 1.3 only — expect TLSv1.3 and 200.
6. Issue it pinned to TLS 1.2 only against the strict stage — expect an ssl.SSLError (TLS alert), not an HTTP response.
7. Repeat step 5 — expect 200 again.
