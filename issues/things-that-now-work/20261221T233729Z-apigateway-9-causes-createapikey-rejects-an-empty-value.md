Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-api-key-empty-value-versus-omitted-value
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-api-key-empty-value-versus-omitted-value apigateway-authorizer-cognito-test-invoke apigateway-client-certificate-tag-refusals apigateway-get-client-certificates-errors apigateway-iam-auth-agreement-endpoint-method-discovery apigateway-import-rest-api-greedy-proxy-any-method-extension apigateway-rest-api-import-export-and-put apigateway-rest-api-import-export-put apigateway-stage-method-settings-duplicate-spelling apigw-envelope-api-keys-position-walk
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.createdDate
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.enabled
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.id
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.lastUpdatedDate
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.name
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.stageKeys
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.value
Issue-Key: apigateway|CreateApiKey|2xx->4xx|status
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.exp
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.iat
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.iss
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.log
Issue-Key: apigateway|GenerateClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Key: apigateway|GetClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Key: apigateway|TestInvokeMethod|2xx->2xx|$.log
Issue-Key: apigateway|GetIntegration|4xx->4xx|$.message
Issue-Key: apigateway|GetExport|2xx->2xx|$.servers[*].url
Issue-Key: apigateway|DeleteRestApi|4xx->2xx|status
Issue-Key: apigateway|GetApiKeys|2xx->2xx|$.position
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 2ed0416c92e868c999f414b452f3a130b414d2f9

# apigateway: 9 causes — CreateApiKey rejects an empty value, DeleteRestApi answers 202 for an unknown api, TestInvoke logs/claims and the client-certificate PEM diverge, and GetExport/authorizer claims publish real AWS hosts

> _Note: this issue was identified against the code base at commit `2ed0416c92e868c999f414b452f3a130b414d2f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApiKey

## Description
NINE net-new causes on the apigateway REST control plane, found by replaying the wire fixture corpus (10 divergence clusters; causes 4 covers two clusters). All nine must be closed before this issue is submitted; each cause names its own fixture step.

Cause 1 of 9: CreateApiKey refuses an empty `value` instead of minting one.
AWS: Smithy (services/service-com-amazonaws-apigateway-backplanecontrolservice) CreateApiKey -> POST /apikeys, success code 201, output shape ApiKey {id, value, name, enabled, createdDate, lastUpdatedDate, stageKeys, tags}; `value` is a plain String member with no length/pattern constraint; errors BadRequestException (400). For the empty-string case the model says nothing, so this is recorded behavior only: a CreateApiKey whose `value` is the empty string is treated as a value that was not supplied — AWS answers 201 with a minted `value`, the requested `name`, `enabled` as requested, `stageKeys` [] and both date members populated.
Emulator: answers 400 and serves no ApiKey body at all (every output member missing), so the key is never created.
Why: SDKs and IaC renderers that serialise an unset optional string as "" cannot create an API key at all; the caller gets a hard client error for a request AWS accepts, and the whole usage-plan/key provisioning flow stops at the first step.
Fix: the CreateApiKey handler's `value` validation — treat an empty `value` as absent and fall through to the generate-a-value path rather than refusing the request.
Traces: apigateway-api-key-empty-value-versus-omitted-value#task#1.

Cause 2 of 9: DeleteRestApi on a restApiId that does not exist answers 202 instead of 404.
AWS: Smithy DeleteRestApi -> DELETE /restapis/{restApiId}, success code 202, errors NotFoundException (httpError 404), BadRequestException (400), ConflictException (409). Deleting an id that names no REST API (already deleted, or never created) is refused 404 NotFoundException — apigateway's REST-API not-found refusal, whose message is the fixed text "Invalid REST API identifier specified" with no variable part; this fixture step asserts the status.
Emulator: answers 202 (success) for the unknown id, i.e. the delete is silently idempotent.
Why: a client cannot tell "deleted it" from "there was nothing there" — teardown and reconciliation logic that keys on the 404 to detect drift believes a stale id still existed, and a typo'd id is reported as a successful delete.
Fix: the DeleteRestApi handler's id resolution — resolve the restApiId before deleting and emit the 404 NotFoundException when it names nothing. NOTE this REOPENS resolved issue 20261116T063445Z-apigateway-duplicate-location-createdocumentationpart-mints-a-second-part.md ("DeleteRestApi accepts an unknown restApiId"); a resolved issue does not cover this failure.
Traces: apigateway-stage-method-settings-duplicate-spelling#teardown#12.

Cause 3 of 9: GetIntegration's 404 names the Integration where AWS names the Method for an imported greedy-proxy API.
AWS: Smithy GetIntegration -> GET /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}/integration, errors NotFoundException (httpError 404). The refusal text is not modelled, so recorded behavior only: on an API created by ImportRestApi carrying the greedy {proxy+} / ANY-method extension, reading an integration the import did not materialise is refused 404 NotFoundException with the fixed message "Invalid Method identifier specified" (no variable part — it never names the api id, resource id or httpMethod).
Emulator: right status and code, wrong message — "Invalid Integration identifier specified".
Why: the two messages exist precisely to tell a caller whether the METHOD or only its INTEGRATION is missing; after an import that silently dropped the ANY method, the emulator tells the caller the method is there and only the integration is gone, so a repair flow calls PutIntegration where it must call PutMethod.
Fix: the GetIntegration handler's lookup/refusal ordering — resolve the method first on this path and emit the method-level NotFoundException when the method is what cannot be resolved. Do NOT globally flip the message: resolved issues 20261208T122011Z and 20261218T082822Z show AWS sending "Invalid Integration identifier specified" for a method removed by DeleteMethod / never created on a hand-built resource, so the two cases must stay distinct instead of one message being chosen for the whole operation.
Traces: apigateway-import-rest-api-greedy-proxy-any-method-extension#task#3.

Cause 4 of 9: the client certificate's pemEncodedCertificate is serialised in the wrong shape class, on both the generate and the read path.
AWS: Smithy GenerateClientCertificate -> POST /clientcertificates (code 201) and GetClientCertificate -> GET /clientcertificates/{clientCertificateId} (code 200), both returning shape ClientCertificate with member pemEncodedCertificate: String. The exact bytes are not modelled, so recorded behavior only: AWS returns the generated client certificate as a PEM block whose shape the replay's shape check accepts; the emulator's rendering fails that check on both operations.
Emulator: serves the PEM with CRLF (\r\n) line separators throughout, including a trailing \r\n after the END CERTIFICATE line. Hypothesis: the line separator is the divergence — AWS's pemEncodedCertificate is LF-separated (\n), so a byte-for-byte PEM parse or a hash of the field differs. The certificate's subject, serial, validity dates and key material are per-run values and are not requirements; the PEM framing is.
Why: callers feed pemEncodedCertificate straight into a backend trust store or compare it across the generate/read pair; CRLF framing breaks strict PEM readers and any digest-based pinning of the certificate.
Fix: the ClientCertificate serializer shared by GenerateClientCertificate and GetClientCertificate (the apigateway crate's client-certificate state/rendering) — emit the PEM with the line framing AWS uses.
Traces: apigateway-client-certificate-tag-refusals#task#3 (GenerateClientCertificate), apigateway-client-certificate-tag-refusals#task#4 and apigateway-get-client-certificates-errors#task#2 (GetClientCertificate).

Cause 5 of 9: TestInvokeAuthorizer's Cognito claims announce a host the emulator does not serve.
AWS: Smithy TestInvokeAuthorizer -> POST /restapis/{restApiId}/authorizers/{authorizerId}, output TestInvokeAuthorizerResponse {clientStatus, log, latency, principalId, policy, authorization, claims: MapOfStringToString}. For a COGNITO_USER_POOLS authorizer the claims map carries the verified ID token's claims, including `iss`, which on real AWS is the issuer URL of the user pool.
Emulator: returns claims.iss = "https://cognito-idp.<region>.amazonaws.com/<pool-id>" — the replay flags it host_not_own: the emulator announces the real AWS Cognito endpoint rather than the address it is itself reached on, so nothing a client resolves from that claim reaches the emulator. (claims.exp/claims.iat are clock values and are not themselves requirements; they are reported in the same cluster.)
Why: a client or a downstream verifier that fetches the issuer's JWKS from `iss` leaves the emulated estate entirely and either fails to resolve or talks to real AWS, so token verification against the emulated pool is impossible.
Fix: the TestInvokeAuthorizer handler's Cognito claim construction (and the shared user-pool issuer-URL builder it uses) — build `iss` from the endpoint the emulator serves. Related but NOT covering: open issue 20261219T083309Z-apigateway-cognito-idp-lambda-2-causes-the-cognito.md names the same class of defect on the ID-token path; it does not carry this replay key.
Traces: apigateway-authorizer-cognito-test-invoke#task#9.

Cause 6 of 9: TestInvokeAuthorizer's execution log is emulator-authored prose, not AWS's log line set.
AWS: TestInvokeAuthorizer output member `log`: String — the authorizer execution log. Its contents are recorded behavior only: AWS's log is a fixed sequence of "<timestamp> : <sentence>" lines whose shape the replay's shape check accepts, identifying the authorizer consistently and stating the verification outcome in AWS's own wording.
Emulator: emits a log that fails that check. Within one log it identifies the authorizer two different ways — "Authorizer: <authorizerId>, type: COGNITO_USER_POOLS, identity source: method.request.header.Authorization" and then "Authorizer <authorizer NAME> did not accept the presented identity token" — the second being an emulator-composed sentence that names the authorizer by name where the rest of the log uses its id, followed by "Unauthorized request: <request id>" and "Gateway response type: UNAUTHORIZED with status code: 401". The timestamps and the request id in the log are per-run values and are not requirements; the line set and the sentences are.
Why: the authorizer log is the only diagnosis a developer gets for a rejected token, and tooling greps it; emulator-invented sentences give a wrong picture of which authorizer ran and why it refused.
Fix: the TestInvokeAuthorizer handler's log builder in the apigateway crate — emit AWS's line set and sentences for a COGNITO_USER_POOLS verification failure, identifying the authorizer the way AWS does.
Traces: apigateway-authorizer-cognito-test-invoke#task#10.

Cause 7 of 9: TestInvokeMethod's execution log diverges from AWS's for a successful MOCK-style invoke.
AWS: Smithy TestInvokeMethod -> POST /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}, output {status, body, headers, multiValueHeaders, log, latency}. The log contents are recorded behavior only: AWS emits a fixed sequence of "<timestamp> : <sentence>" lines covering the request, the endpoint exchange (including the received-response/integration-latency line), the method response and the completion status; the replay's shape check on $.log accepts AWS's and rejects the emulator's.
Emulator: emits its own sequence — Starting execution / HTTP Method / Method request path / query string / headers / body before transformations / Endpoint request body after transformations / Endpoint response body before transformations / Method response body after transformations / Method response headers / Successfully completed execution / Method completed with status: 200 — which omits the endpoint-response lines AWS records between the request and the method response. Timestamps, the request id and the X-Amzn-Trace-Id inside the log are per-run values and are not requirements.
Why: TestInvokeMethod exists to be read; a client or test that asserts on the documented lines (or a developer diagnosing an integration) is given a different log structure than AWS produces.
Fix: the TestInvokeMethod handler's log builder in the apigateway crate — emit AWS's line set for the integration kind being invoked.
Traces: apigateway-iam-auth-agreement-endpoint-method-discovery#task#12.

Cause 8 of 9: GetExport publishes a servers[0].url pointing at the real execute-api host rather than the emulator's own address.
AWS: Smithy GetExport -> GET /restapis/{restApiId}/stages/{stageName}/exports/{exportType}, body is the exported document (httpPayload Blob). For an oas30/swagger export AWS writes the stage's invoke address into the document (servers[0].url "https://<api-id>.execute-api.<region>.amazonaws.com/{basePath}").
Emulator: writes the same real-AWS execute-api authority — the replay flags it host_not_own, i.e. the emulator announces an address other than the one it is reached on, so nothing in the exported document resolves back to the emulator.
Why: an exported OpenAPI document is consumed directly by SDK generators, Postman and client code; every generated client built from it targets real AWS instead of the emulated API, which is the whole point of the export.
Fix: the GetExport serializer's server/host interpolation (the apigateway crate's export rendering) — compose servers[0].url from the invoke address the emulator actually serves for that api id and stage, keeping the {basePath} template.
Traces: apigateway-rest-api-import-export-and-put#task#5 (also apigateway-rest-api-import-export-put#task#5).

Cause 9 of 9: GetApiKeys returns a pagination `position` in the wrong shape class.
AWS: Smithy GetApiKeys -> GET /apikeys, paginated {inputToken: position, outputToken: position, items: items, pageSize: limit}; output member `position`: String, and the same value is accepted back as the request's `position` query parameter. The token's form is recorded behavior only: AWS returns an opaque position token whose shape the replay's shape check accepts, and the emulator's value fails it.
Emulator: returns the bare 10-character API-key id of the page boundary as the `position` (e.g. a value of exactly the ApiKey.id form), so the cursor is an entity id rather than AWS's opaque token.
Why: the token is part of the wire contract — a caller that round-trips it, logs it or persists it between pages gets a value of a different kind than AWS hands out, and anything that validates or reuses the cursor shape breaks. (The specific id value is per-run; its form is not.)
Fix: the GetApiKeys handler's pagination/cursor encoding in the apigateway crate — mint and parse an opaque position token of AWS's form instead of exposing the raw key id.
Traces: apigw-envelope-api-keys-position-walk#task#3.

Not covered by an already-filed report: the replay marked none of these ten clusters as blocked by an unimplemented operation, and none as OWNED by an open issue. The three clusters the replay DID report as owned (GetRestApi/GetApiKeys 403 AccessDenied, owned by 20261206T060927Z-apigateway-control-plane-reads-are-refused-403-accessdenied.md) are deliberately not included here.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 2602 steps, 2582 passed, 16 mismatched, 14 divergence clusters, score 99.2%, emulator_up true (bootstrap_signal false). All 14 clusters are service "apigateway". Verbatim per cause:

Cause 1 — apigateway-api-key-empty-value-versus-omitted-value#task#1, CreateApiKey, verdict mismatch:
  status: expected 201, got 400
  $.createdDate / $.id / $.lastUpdatedDate / $.value: missing (expected a shaped value, got None)
  $.enabled: missing (expected True, got None)
  $.name: missing (expected the requested key name, got None)
  $.stageKeys: missing (expected [], got None)

Cause 2 — apigateway-stage-method-settings-duplicate-spelling#teardown#12, DeleteRestApi, verdict mismatch:
  status: expected 404, got 202 (no other key diverged)

Cause 3 — apigateway-import-rest-api-greedy-proxy-any-method-extension#task#3, GetIntegration, verdict mismatch, status 404 on both sides:
  $.message: expected 'Invalid Method identifier specified', got 'Invalid Integration identifier specified'

Cause 4 — apigateway-client-certificate-tag-refusals#task#3, GenerateClientCertificate, status 201 both sides:
  $.pemEncodedCertificate: value_mismatch — emulator served '-----BEGIN CERTIFICATE-----\r\n<base64 lines each terminated \r\n>\r\n-----END CERTIFICATE-----\r\n'
  Same field, same rendering, on apigateway-client-certificate-tag-refusals#task#4 and apigateway-get-client-certificates-errors#task#2 (GetClientCertificate, status 200 both sides).

Cause 5 — apigateway-authorizer-cognito-test-invoke#task#9, TestInvokeAuthorizer, status 200 both sides:
  $.claims.iss: host_not_own — 'https://cognito-idp.us-west-2.amazonaws.com/<pool-id>' (the emulator announces the real AWS Cognito host, not the address it is reached on)
  $.claims.exp / $.claims.iat: value_mismatch (clock values, reported in the same cluster, not themselves a requirement)

Cause 6 — apigateway-authorizer-cognito-test-invoke#task#10, TestInvokeAuthorizer, status 200 both sides:
  $.log: value_mismatch. Emulator log lines (timestamps/request id elided as per-run): 'Execution log for request <id>' / 'Starting execution for request: <id>' / 'Authorizer: <authorizerId>, type: COGNITO_USER_POOLS, identity source: method.request.header.Authorization' / 'Method request path: /' / 'Method request query string: {}' / 'Method request headers: {Authorization=[TRUNCATED]}' / 'Method request body before transformations: ' / 'Authorizer <authorizer name> did not accept the presented identity token' / 'Unauthorized request: <id>' / 'Gateway response type: UNAUTHORIZED with status code: 401'.

Cause 7 — apigateway-iam-auth-agreement-endpoint-method-discovery#task#12, TestInvokeMethod, status 200 both sides:
  $.log: value_mismatch. Emulator log lines: 'Starting execution for request: <id>' / 'HTTP Method: GET, Resource Path: /data-agreements/{agreementId}' / 'Method request path: {agreementId=<value>}' / 'Method request query string: {}' / 'Method request headers: {}' / 'Method request body before transformations: ' / 'Endpoint request body after transformations: {"statusCode": 200}' / 'Endpoint response body before transformations: {"statusCode": 200}' / 'Method response body after transformations: <json>' / 'Method response headers: {Content-Type=application/json, X-Amzn-Trace-Id=<per-run>}' / 'Successfully completed execution' / 'Method completed with status: 200'.

Cause 8 — apigateway-rest-api-import-export-and-put#task#5 (and apigateway-rest-api-import-export-put#task#5), GetExport, status 200 both sides:
  $.servers[0].url: host_not_own — 'https://<api-id>.execute-api.us-west-2.amazonaws.com/{basePath}'

Cause 9 — apigw-envelope-api-keys-position-walk#task#3, GetApiKeys, status 200 both sides:
  $.position: value_mismatch — emulator returned a bare 10-character API-key id as the cursor.

All api ids, resource ids, key ids, pool ids, certificate material, timestamps, request ids and trace ids above are per-run values; the statuses, error codes, messages, field shapes and host ownership are the requirements.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() — all ten clusters below reproduce.
2. Cause 1 (apigateway-api-key-empty-value-versus-omitted-value#task#1): CreateApiKey(name=<unique>, enabled=true, value=""). AWS: 201 with a minted value, enabled true, stageKeys []. Emulator: 400 with no ApiKey body.
3. Cause 2 (apigateway-stage-method-settings-duplicate-spelling#teardown#12): DeleteRestApi(restApiId=<an id that names no REST API>). AWS: 404 NotFoundException. Emulator: 202.
4. Cause 3 (apigateway-import-rest-api-greedy-proxy-any-method-extension#task#3): ImportRestApi with a greedy {proxy+} / x-amazon-apigateway-any-method definition, then GetIntegration for the method the import did not materialise. AWS: 404 NotFoundException 'Invalid Method identifier specified'. Emulator: 'Invalid Integration identifier specified'.
5. Cause 4 (apigateway-client-certificate-tag-refusals#task#3 and #task#4, apigateway-get-client-certificates-errors#task#2): GenerateClientCertificate, then GetClientCertificate on the returned id; inspect pemEncodedCertificate's line framing. Emulator: CRLF-separated PEM.
6. Cause 5 (apigateway-authorizer-cognito-test-invoke#task#9): create a COGNITO_USER_POOLS authorizer and TestInvokeAuthorizer with an ID token; read claims.iss. Emulator: the real cognito-idp.<region>.amazonaws.com issuer URL, a host the emulator does not serve.
7. Cause 6 (apigateway-authorizer-cognito-test-invoke#task#10): TestInvokeAuthorizer with a token the authorizer refuses; read $.log.
8. Cause 7 (apigateway-iam-auth-agreement-endpoint-method-discovery#task#12): TestInvokeMethod on a resource/method whose integration answers 200; read $.log.
9. Cause 8 (apigateway-rest-api-import-export-and-put#task#5): GetExport(restApiId, stageName, exportType=oas30) and read servers[0].url.
10. Cause 9 (apigw-envelope-api-keys-position-walk#task#3): create several API keys and walk GetApiKeys with limit set; read $.position.
