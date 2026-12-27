Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-deploy-and-export-api-definition
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-deploy-and-export-api-definition apigateway-rest-api-import-export-and-put apigateway-rest-api-import-export-put apigateway-stage-method-settings-duplicate-spelling apigw-envelope-api-keys-position-walk apigateway-authorizer-cognito-test-invoke apigateway-iam-auth-agreement-endpoint-method-discovery apigateway-client-certificate-tag-refusals apigateway-get-client-certificates-errors
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|GetExport|2xx->2xx|$
Issue-Key: apigateway|GetExport|2xx->2xx|$.servers[*].url
Issue-Key: apigateway|DeleteRestApi|4xx->2xx|status
Issue-Key: apigateway|GetApiKeys|2xx->2xx|$.position
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.exp
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.iat
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.log
Issue-Key: apigateway|TestInvokeMethod|2xx->2xx|$.log
Issue-Key: apigateway|GenerateClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Key: apigateway|GetClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: d65b4567b508b2058828dcf3c590d02822b4dce5

# apigateway: 9 causes — GetExport publishes a loopback server URL, DeleteRestApi accepts an already-deleted api with 202, GetApiKeys position is a base64 envelope, the test-invoke log and Cognito claims diverge, and the client-certificate PEM fails its recorded shape

> _Note: this issue was identified against the code base at commit `d65b4567b508b2058828dcf3c590d02822b4dce5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetExport

## Description
Nine net-new divergence clusters in the API Gateway REST control plane, replayed from the simparity-wire-aws-v1 wire corpus against commit-of-record of this checkout. None of them is owned by an open issue: 20261206T060927Z-apigateway-control-plane-reads-are-refused-403-accessdenied.md carries the three Origin/403 admission keys (GetRestApi task#1, GetApiKeys task#2, GetRestApi task#8) and nothing else in this report, and 20261225T012822Z-apigateway-cloudformation-getclientcertificate-returns-pemencodedcertificate-with-lf-line.md is a behavioral issue about LF-vs-CRLF whose symptom is no longer what the wire shows (causes 8 and 9 below are what the PEM still gets wrong). Each cause names its own fixture and step; all nine must be closed before this issue is submitted.

Cause 1 of 9: GetExport (exportType=oas30, YAML) names this emulator's own listener as the exported API's server, so the document describes an address that is not the API's AWS endpoint.
AWS: Smithy — GetExport GET /restapis/{restApiId}/stages/{stageName}/exports/{exportType}, output ExportResponse{contentType, contentDisposition, body (httpPayload blob)}. The model says nothing about the document's contents, so this is recorded behavior only: the exported OpenAPI 3.0 document carries exactly ONE Server Object whose url is the API's own execute-api endpoint with the stage in the basePath variable — the fixed form `https://{restApiId}.execute-api.{region}.amazonaws.com/{basePath}` with `variables.basePath.default` = the stage name. The restApiId and the region are values taken from the request and from the API's record; the host suffix `.execute-api.<region>.amazonaws.com`, the scheme and the `{basePath}` template are fixed text. Everything else in the recorded body (openapi 3.0.1, info.title/version, paths, components, x-amazon-apigateway-security-policy) matched byte for byte.
Emulator: the same document with `servers[0].url: "https://127.0.0.1:45065/{basePath}"` — the loopback authority the export request happened to arrive on, carrying no API id, no region and no execute-api label. The whole-body compare for this step diverges in that one line only.
Why: the export is the artifact clients, SDK generators and spec importers are built from. A generated client, a re-import into another account, or a contract test built from this document dials a host that has nothing to do with the API, and the document cannot be used to reason about which API or region it describes — the api id is simply not recoverable from it.
Fix: the GetExport document builder's advertised-address composition (services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/get_export.rs: `AdvertisedAddresses` at ~line 793, `server_object` at ~line 952, and the `announced_invoke_address` call at ~line 1875). The exported document must state the API's own `{rest-api-id}.execute-api.{region}.amazonaws.com` authority regardless of which listener served the export request.
Traces: apigateway-deploy-and-export-api-definition#task#6 (expected status 200, got 200; `$` value_mismatch confined to the servers url).

Cause 2 of 9: the same exporter publishes the same loopback authority in the JSON-rendered OAS 3.0 export, on two further fixtures.
AWS: as cause 1 — `servers[0].url` is `https://{restApiId}.execute-api.{region}.amazonaws.com/{basePath}`.
Emulator: `servers[0].url` is `https://127.0.0.1:37015/{basePath}`; the replay classifies it `resource_not_identified` because the API id the url must carry is absent from it.
Why: same as cause 1. This cluster covers the import/export round-trip path (PutRestApi then GetExport), where the exported document is fed straight back into a re-import, so the wrong authority propagates into whatever is built from the round trip.
Fix: same component as cause 1; this cause is listed separately only because it is a separate replay cluster that must be re-run to confirm the fix.
Traces: apigateway-rest-api-import-export-and-put#task#5 (representative) and apigateway-rest-api-import-export-put#task#5.

Cause 3 of 9: DeleteRestApi answers 202 Accepted for a restApiId that no longer names an API, where AWS answers 404 NotFoundException.
AWS: Smithy — DeleteRestApi DELETE /restapis/{restApiId}, success status 202, errors BadRequestException(400), ConflictException(409), NotFoundException(404) "The requested resource is not found. Make sure that the request URI is correct.", TooManyRequestsException(429), UnauthorizedException(401). An identifier that resolves to no API of the account is NotFoundException with x-amzn-ErrorType NotFoundException and the message API Gateway words for an unresolvable API identifier: the fixed text "Invalid API identifier specified " followed by `<accountId>:<restApiId>`, the account id taken from the caller and the identifier taken verbatim from the request path. The recorded step is a teardown delete of an API that the session had already removed, and it is answered 404.
Emulator: HTTP 202 with an empty body — the delete is ACCEPTED, so a caller cannot tell a removal it performed from one it never performed, and no NotFoundException is produced.
Why: teardown and reconciliation logic (CloudFormation-style delete, Terraform destroy, test cleanup) is built on the 404: it is how a client learns the resource is already gone and stops, and how a client detects that it is deleting the WRONG id. An unconditional 202 silently confirms the deletion of an identifier that names nothing, so a typo'd or stale id reads as a successful delete.
Fix: DeleteRestApi's handler — services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/delete_rest_api.rs lines 171-176 already raise NotFoundException when `store.rest_apis` does not hold the id, so the id is still resolving at this step. Hypothesis: the record (or an alias of it) survives the earlier removal in this fixture — the fixture exercises duplicate/variant spellings of identifiers and stage/method-setting keys, so a spelling that is normalized on the delete path but not on the create/store path would leave the id resolvable after it should have gone. The requirement is the answer, not the mechanism: once the API is gone, every DeleteRestApi naming it is 404 NotFoundException.
Traces: apigateway-stage-method-settings-duplicate-spelling#teardown#12 (expected 404, got 202).

Cause 4 of 9: GetApiKeys returns a base64-encoded JSON envelope as `position` instead of the identifier-shaped cursor AWS returns.
AWS: Smithy — GetApiKeys GET /apikeys, output ApiKeys{warnings, items (jsonName "item"), position}, paginated {inputToken: position, outputToken: position, items, pageSize: limit}. The model constrains the member's type only, so the token's form is recorded behavior only: API Gateway's `position` is a plain API Gateway identifier-shaped token (the id of the last entry the page reached), passed back verbatim as the `position` query parameter of the next call.
Emulator: `position` is `eyJwb3NpdGlvbiI6ImRlbzMweHR1NnAifQ==`, i.e. base64 of `{"position":"<api-key-id>"}` — a structurally different token that fails the recorded shape (the `==` padding and the JSON envelope are not in AWS's vocabulary for this member; the id inside it is a state value, not part of the requirement).
Why: callers do not only round-trip this token. They persist it between processes, log it, compare it to an item id (the documented way to resume an API Gateway walk is to hand it the id of the last item seen), and hand it to tooling that validates the member against AWS's form. A caller that resumes with the last key's id — which AWS accepts — is refused by this emulator (`INVALID_POSITION`), and a caller that stores the emulator's envelope writes a token AWS would reject.
Fix: the GetApiKeys pagination cursor — services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/get_api_keys.rs (`minted_position` / `resolved_position`, used at lines 253-260 and 299). The cursor should be the position identifier itself, and resolution should accept the bare identifier.
Traces: apigw-envelope-api-keys-position-walk#task#3 (expected 200, got 200; `$.position` fails its recorded shape).

Cause 5 of 9: TestInvokeAuthorizer renders the Cognito identity token's numeric claims (`exp`, `iat`) as JSON strings, where AWS renders the claim values as they appear in the verified token.
AWS: Smithy — TestInvokeAuthorizer POST /restapis/{restApiId}/authorizers/{authorizerId}, output {clientStatus, log, latency, principalId, policy, authorization, claims (MapOfStringToString)} — "The open identity claims, with any supported custom attributes, returned from the Cognito Your User Pool configured for the API." The serialized form of an individual claim is recorded behavior only: API Gateway passes the verified token's claim set through, so the registered numeric claims `exp` and `iat` arrive as JSON numbers, not quoted strings. Only those two members of `claims` diverged in this step — every string claim in the same map matched — which is what identifies the fault as the rendering of numeric claims rather than their values (the instants themselves are per-run values and are asserted by shape, not literally).
Emulator: `$.claims.exp` = "1798308999" and `$.claims.iat` = "1798305399" — decimal strings. Hypothesis: the member is modelled MapOfStringToString, so every claim is serialized as a quoted string regardless of the claim's own JSON type in the token.
Why: a client that reads `claims["exp"]`/`claims["iat"]` as a number — which is what every JWT library and every consumer of a Cognito claim set does — fails to parse or silently coerces, so token-lifetime checks built on a test invoke behave differently against the emulator than against AWS.
Fix: the TestInvokeAuthorizer response serializer / the simulated-authorizer claim projection (services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/test_invoke_authorizer.rs ~line 535, `simulation.claims`, and the shared `crate::service::invoke::simulated_authorizer` it comes from): a claim that is numeric in the accepted token must be emitted as a JSON number.
Traces: apigateway-authorizer-cognito-test-invoke#task#9 (expected 200, got 200; `$.claims.exp` and `$.claims.iat` fail their recorded shape).

Cause 6 of 9: the execution log TestInvokeAuthorizer returns is not shaped like API Gateway's test-invoke log — it names the request by a freshly minted UUID and carries emulator-authored lines.
AWS: recorded behavior only (the model says only "The API Gateway execution log for the test authorizer request"). The recorded log is a fixed sequence of `<ddd MMM dd HH:mm:ss zzz yyyy> : <line>` entries introduced by `Execution log for request <request-id>`; for a TEST INVOKE the request is named by API Gateway's fixed test-invoke request identifier rather than a per-request UUID, and each line is one of API Gateway's own templates ("Starting execution for request: …", "Method request path: …", "Method request headers: …", "Unauthorized request: …", "Gateway response type: UNAUTHORIZED with status code: 401"). The timestamps are per-run values; the line templates and the request-id token are fixed text.
Emulator: `$.log` is introduced by `Execution log for request e7403278-75f5-433f-8a0d-339f8c43e47f` (a per-request UUID) and includes lines that are not API Gateway templates, notably `Authorizer g5igm6, type: COGNITO_USER_POOLS, identity source: method.request.header.Authorization` and `Authorizer g5igm6 did not accept the presented identity token`. Hypothesis: the UUID in place of the fixed test-invoke request id is what fails the recorded shape, with the emulator-authored sentences as the second divergence in the same text.
Why: the execution log is the only diagnostic a developer gets from a test invoke, and tooling greps it for AWS's own sentences to tell an authorizer deny from an authorizer error. A log written in different words, naming the request differently, is not a substitute, and the 401/UNAUTHORIZED verdict cannot be read out of it by anything written against AWS.
Fix: the test-invoke execution-log composer shared by TestInvokeAuthorizer and TestInvokeMethod (services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/test_invoke_authorizer.rs and `crate::service::invoke`'s log rendering): name the request with API Gateway's test-invoke request id and emit only AWS's line templates.
Traces: apigateway-authorizer-cognito-test-invoke#task#10 (expected 200, got 200; `$.log` fails its recorded shape).

Cause 7 of 9: the same defect on TestInvokeMethod's log.
AWS: recorded behavior only — same log vocabulary as cause 6 ("Starting execution for request: …", "HTTP Method: <verb>, Resource Path: <path template>", "Method request path: {…}", "Endpoint request body after transformations: …", "Received response. Status: <n>, Integration latency: <n> ms", "Method completed with status: <n>"), introduced by `Execution log for request <request-id>` naming the test-invoke request.
Emulator: `$.log` is introduced by a per-request UUID (`12e75057-6aba-4f09-ae48-b6c4613fa1c2`) and fails the recorded shape although the body of the log follows AWS's templates closely.
Why: as cause 6 — a test invoke is a debugging operation and its log is its product; a client that correlates the log with the request it issued, or that asserts on the AWS sentences, diverges.
Fix: same composer as cause 6; this is a separate replay cluster and must be re-run separately.
Traces: apigateway-iam-auth-agreement-endpoint-method-discovery#task#12 (expected 200, got 200; `$.log` fails its recorded shape).

Cause 8 of 9: GenerateClientCertificate returns a pemEncodedCertificate whose text does not match the recorded PEM shape.
AWS: Smithy — GenerateClientCertificate POST /clientcertificates (201), output ClientCertificate{clientCertificateId, description, pemEncodedCertificate, createdDate, expirationDate, tags}; `pemEncodedCertificate` is "The PEM-encoded public key of the client certificate, which can be used to configure certificate authentication in the integration endpoint." The document's exact text is recorded behavior only: API Gateway returns the certificate as PEM armor (`-----BEGIN CERTIFICATE-----`, 64-character base64 body lines, `-----END CERTIFICATE-----`) separated by CRLF, with no trailing separator past the END armor. The armor strings, the line width and the separator are fixed text; only the base64 body is a per-certificate value, which is why the corpus asserts this member by shape.
Emulator: the 201 body's `pemEncodedCertificate` fails that shape. The value is CRLF-separated with 64-character body lines and ends `-----END CERTIFICATE-----\r\n` — a trailing CRLF after the END armor. Hypothesis: that trailing separator is the residue (the earlier LF-vs-CRLF defect, 20261225T012822Z-apigateway-cloudformation-getclientcertificate-returns-pemencodedcertificate-with-lf-line.md, has evidently been addressed on the separator but not on the document's end); the other candidate is the certificate's own structure — the emulator mints a self-signed certificate whose subject CN is the clientCertificateId (services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/generate_client_certificate.rs lines 253-283, `state::mint_client_certificate_key_pair` + `state::mint_client_certificate_pem`) — where API Gateway issues the certificate itself.
Why: this PEM is copied verbatim into backend truststores and is hashed, fingerprinted and length-checked by the integration endpoints that authenticate API Gateway with it. Bytes that differ from AWS's produce a different fingerprint and a truststore bundle that is assembled differently, so a backend configured from the emulator's value is given something AWS would not have given it.
Fix: the client-certificate PEM encoder (`crate::state::mint_client_certificate_pem`), shared by GenerateClientCertificate, GetClientCertificate, GetClientCertificates and the CloudFormation AWS::ApiGateway::ClientCertificate handler.
Traces: apigateway-client-certificate-tag-refusals#task#3 (expected 201, got 201; `$.pemEncodedCertificate` fails its recorded shape).

Cause 9 of 9: GetClientCertificate reports the same non-conforming PEM on read, on two fixtures.
AWS: as cause 8 — the read reports exactly the document the generate call returned, in AWS's PEM form.
Emulator: `$.pemEncodedCertificate` on the 200 read fails the recorded shape in the same way as cause 8 (the read faithfully reports what the generator stored, so the two clusters are one root cause seen through two operations).
Why: as cause 8; the read is the path CloudFormation round trips and the path most clients use to fetch the certificate for a truststore.
Fix: same encoder as cause 8 — no separate serializer is involved; this cause is listed separately because it is a separate replay cluster covering GetClientCertificate and GetClientCertificates.
Traces: apigateway-client-certificate-tag-refusals#task#4 (representative) and apigateway-get-client-certificates-errors#task#2.

## Evidence
Replay: trace_set simparity-wire-aws-v1, 270 fixtures, 2602 steps, 2587 passed, 15 mismatched, score 99.4%; emulator_up true (/__admin/health 200). 13 divergence clusters, 3 of them owned by 20261206T060927Z-apigateway-control-plane-reads-are-refused-403-accessdenied.md and 1 (TestInvokeMethod `$.latency` 3 vs 1) excluded as a per-run timing value. The nine filed here:

Cause 1 — apigateway-deploy-and-export-api-definition#task#6, GetExport: expected 200 with the OAS 3.0 YAML whose `servers[0].url` is `https://{restApiId}.execute-api.{region}.amazonaws.com/{basePath}` (recorded: https://kr6jb2smqu.execute-api.us-west-2.amazonaws.com/{basePath}; the id and region are state values); got 200 with `https://127.0.0.1:45065/{basePath}`. All other lines of the document identical.

Cause 2 — apigateway-rest-api-import-export-and-put#task#5 (and apigateway-rest-api-import-export-put#task#5), GetExport: expected `$.servers[0].url` = https://1jmro1fkr7.execute-api.us-west-2.amazonaws.com/{basePath}; got https://127.0.0.1:37015/{basePath} — classified `resource_not_identified` (the API id is not in the url).

Cause 3 — apigateway-stage-method-settings-duplicate-spelling#teardown#12, DeleteRestApi: expected status 404 (NotFoundException, x-amzn-ErrorType NotFoundException, message "Invalid API identifier specified <accountId>:<restApiId>"); got status 202 with an empty body.

Cause 4 — apigw-envelope-api-keys-position-walk#task#3, GetApiKeys: expected 200 with `$.position` an API Gateway identifier-shaped cursor; got 200 with `$.position` = "eyJwb3NpdGlvbiI6ImRlbzMweHR1NnAifQ==" (base64 of {"position":"deo30xtu6p"}).

Cause 5 — apigateway-authorizer-cognito-test-invoke#task#9, TestInvokeAuthorizer: expected 200 with `$.claims.exp` / `$.claims.iat` in their recorded (numeric) form; got the quoted strings "1798308999" and "1798305399". Only the two numeric claims of the map diverged.

Cause 6 — apigateway-authorizer-cognito-test-invoke#task#10, TestInvokeAuthorizer: expected 200 with `$.log` in API Gateway's test-invoke log shape; got a log headed `Execution log for request e7403278-75f5-433f-8a0d-339f8c43e47f` and containing `Authorizer g5igm6, type: COGNITO_USER_POOLS, identity source: method.request.header.Authorization` and `Authorizer g5igm6 did not accept the presented identity token`. (The timestamps and the authorizer id in that text are per-run/state values; the request-id token and the line templates are the requirement.)

Cause 7 — apigateway-iam-auth-agreement-endpoint-method-discovery#task#12, TestInvokeMethod: expected 200 with `$.log` in the same shape; got a log headed `Execution log for request 12e75057-6aba-4f09-ae48-b6c4613fa1c2`.

Cause 8 — apigateway-client-certificate-tag-refusals#task#3, GenerateClientCertificate: expected 201 with `$.pemEncodedCertificate` in AWS's PEM shape; got 201 with a CRLF PEM ending `-----END CERTIFICATE-----\r\n` that fails the recorded shape (the base64 body shown in the replay is this run's certificate, not part of the requirement).

Cause 9 — apigateway-client-certificate-tag-refusals#task#4 (and apigateway-get-client-certificates-errors#task#2), GetClientCertificate: expected 200 with the same PEM shape; got the same non-conforming document.

## Steps to Reproduce
Cause 1: CreateRestApi, add a /pets GET with a method response, CreateDeployment to stage `prod`, then GET /restapis/<id>/stages/prod/exports/oas30 with Accept: application/yaml. Expect servers[0].url = https://<id>.execute-api.<region>.amazonaws.com/{basePath}; observe https://127.0.0.1:<listener-port>/{basePath}.
Cause 2: PutRestApi/ImportRestApi a definition, deploy it, then GET /restapis/<id>/stages/<stage>/exports/oas30 with Accept: application/json and read $.servers[0].url — same loopback authority.
Cause 3: CreateRestApi, DELETE /restapis/<id> (202), then DELETE /restapis/<id> again, or delete it once and issue the teardown delete after the id has stopped naming an API. Expect 404 NotFoundException "Invalid API identifier specified <accountId>:<id>"; observe 202.
Cause 4: CreateApiKey several times, then GET /apikeys?limit=1 and read `position` — it is base64 of a JSON envelope rather than an identifier-shaped cursor; pass the last listed key's id as `position` and the call is refused as an invalid position.
Cause 5: create a Cognito user pool and a COGNITO_USER_POOLS authorizer on a REST API, then POST /restapis/<id>/authorizers/<authorizerId> with an Authorization header carrying an identity token, and inspect `claims.exp` / `claims.iat` — they are quoted strings.
Cause 6: same call; inspect `log` — it is headed by a per-request UUID and carries `Authorizer <id>, type: COGNITO_USER_POOLS, identity source: …` / `Authorizer <id> did not accept the presented identity token`.
Cause 7: POST /restapis/<id>/resources/<resourceId>/methods/GET (TestInvokeMethod) on a method with a MOCK integration and inspect `log` — likewise headed by a per-request UUID.
Cause 8: POST /clientcertificates and inspect pemEncodedCertificate — the document ends with a CRLF after `-----END CERTIFICATE-----`.
Cause 9: GET /clientcertificates/<clientCertificateId> (and GET /clientcertificates) and inspect pemEncodedCertificate — the same document.
