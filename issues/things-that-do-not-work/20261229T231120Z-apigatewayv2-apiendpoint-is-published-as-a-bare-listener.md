Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin apigatewayv2.http-api-disable-schema-validation-rejected apigatewayv2.http-api-update-key-selection-expression-rejected apigatewayv2.websocket-api-key-selection-expression-off-list-rejected apigatewayv2.websocket-create-api-ignores-quick-create-target-and-credentials apigatewayv2.http-api-response-mapping-request-header-source-rejected-response-header-joined apigatewayv2.import-api-unsupported-request-body-reported-in-import-info
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a|run#26|AssertionError|assert parts.scheme == "https" and parts.path == "" and re.fullmatch(host_shape, parts.netloc), (
Issue-Key: apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not|socket_api#5|AssertionError|assert parts.scheme == "wss" and parts.path == "" and re.fullmatch(host_shape, parts.netloc), (
Issue-Key: apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host|run#11|AssertionError|assert parts.scheme == "https" and parts.path == "" and re.fullmatch(host_shape, parts.netloc), (
Issue-Key: apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin|run#7|AssertionError|assert published.scheme == "https" and (published.hostname or "").startswith(f"{api_id}."), (
Issue-Key: apigatewayv2.http-api-disable-schema-validation-rejected|_refused#7|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {answer!r}")
Issue-Key: apigatewayv2.http-api-update-key-selection-expression-rejected|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: apigatewayv2.websocket-api-key-selection-expression-off-list-rejected|_refused#4|AssertionError|raise AssertionError(f"the request was accepted, answering {answer!r}")
Issue-Key: apigatewayv2.websocket-create-api-ignores-quick-create-target-and-credentials|_refused#8|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {answer!r}")
Issue-Key: apigatewayv2.http-api-response-mapping-request-header-source-rejected-response-header-joined|_refusal#22|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: apigatewayv2|ImportApi|BadRequestException
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# apigatewayv2: ApiEndpoint is published as a bare listener authority, and six control-plane validations are missing (7 causes)

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
Seven net-new root causes in the apigatewayv2 control plane, all grounded in failing behavioral checks listed under the `apigatewayv2` heading. Each cause must be closed before this issue is submitted.

--- Cause 1 of 7: CreateApi/GetApi/ImportApi publish ApiEndpoint as a bare `<ip>:<port>` authority instead of an execute-api host whose first DNS label is the API id ---
AWS: Smithy: CreateApi.ApiEndpoint / ImportApi.ApiEndpoint -> `__string` (jsonName apiEndpoint); the model does not constrain the value, so recorded behavior only. Recorded behavior: for an HTTP API the value is `https://{api-id}.execute-api.{region}.amazonaws.com` and for a WEBSOCKET API `wss://{api-id}.execute-api.{region}.amazonaws.com` - a scheme, an empty path, and an authority that is a DNS name whose first label is the ten-character API id. The checks then resolve that name to assert the A/AAAA record set an `IpAddressType` of `ipv4` vs `dualstack` publishes.
Emulator: the value is the listener's own socket authority - `https://127.0.0.1:34013`, `wss://127.0.0.1:41341`, `https://127.0.0.1:36535`, `https://127.0.0.1:32881` across the four checks. The host is an IP literal, not a DNS name, and its first label is not the API id, so every assertion on the endpoint's shape fails and the dualstack/ipv4 DNS behaviour behind it is never reached.
Why: a client cannot derive the API id from the endpoint, cannot resolve it, and cannot observe the IpAddressType contract at all; any consumer that parses `{api-id}.execute-api...` or does a DNS lookup on the published endpoint breaks. (The host:port value itself is environment-specific and is not the requirement; the requirement is the SHAPE - scheme, empty path, DNS authority whose first label is the API id.)
Fix: the ApiEndpoint serializer/endpoint-publication component shared by CreateApi, GetApi, UpdateApi and ImportApi in the apigatewayv2 service, plus whatever front door must answer that name. Related open issues describe the same symptom reached through other service combinations and do NOT cover these checks: 20261127T014922Z-apigatewayv2-cloudcontrol-cloudformation-apigatewayv2-getapi-publishes-apiendpoint-as-a-path-style.md, 20261220T040007Z-apigatewayv2-cloudformation-api-apiendpoint-getapi-and-fn-getatt.md, 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md.
Traces: apigatewayv2.dualstack-http-api-host-answers-aaaa-and-ipv4-api-host-answers-only-a, apigatewayv2.dualstack-websocket-api-host-answers-aaaa-and-default-websocket-api-host-does-not, apigatewayv2.update-api-to-ipv4-withdraws-the-aaaa-records-of-a-dualstack-http-api-host, apigatewayv2.imported-cors-extension-preflight-refuses-unlisted-origin.

--- Cause 2 of 7: CreateApi/UpdateApi accept DisableSchemaValidation=true on an HTTP API instead of refusing it ---
AWS: Smithy: CreateApi.DisableSchemaValidation / UpdateApi.DisableSchemaValidation -> `__boolean`; modeled error BadRequestException (httpError 400). Recorded behavior: with ProtocolType=HTTP and DisableSchemaValidation=true both CreateApi and UpdateApi are refused HTTP 400 BadRequestException with the message `HTTP APIs currently do not support schema validation` (entirely fixed text - no request or state values), no API is created, and a refused UpdateApi applies none of its other members (Description stays at its stored value). The same flag is accepted for a WEBSOCKET API, and `false` is accepted for HTTP.
Emulator: CreateApi returns HTTP 201 with `DisableSchemaValidation: True` on an HTTP API, so the refusal never happens and the API is left behind.
Why: a client that relies on the refusal to detect an unsupported configuration gets a silently accepted API carrying a setting the real service rejects, and infrastructure tooling drifts from what AWS would have produced.
Fix: CreateApi/UpdateApi input validation in the apigatewayv2 service - a protocol-conditional check on DisableSchemaValidation that must run before any state is written.
Traces: apigatewayv2.http-api-disable-schema-validation-rejected.

--- Cause 3 of 7: UpdateApi accepts an ApiKeySelectionExpression change on an HTTP API instead of refusing it ---
AWS: Smithy: UpdateApi.ApiKeySelectionExpression -> SelectionExpression; modeled error BadRequestException (400). Recorded behavior: UpdateApi on a ProtocolType=HTTP API with ApiKeySelectionExpression is refused 400 BadRequestException `HTTP APIs currently do not support an ApiKeySelectionExpression` (entirely fixed text), the stored expression is unchanged, and the request's other members (Description) are not applied. The same update on a WEBSOCKET API succeeds.
Emulator: UpdateApi returns HTTP 200 and applies the new expression (`$request.header.x-api-key`) together with `Description: 'after'`.
Why: a client gets a value stored that AWS would never store, and the refusal's side-effect-free guarantee is broken - Description is mutated by a call that should have changed nothing.
Fix: UpdateApi input validation in the apigatewayv2 service, gated on the stored ProtocolType, applied before the partial update is merged.
Traces: apigatewayv2.http-api-update-key-selection-expression-rejected.

--- Cause 4 of 7: CreateApi/UpdateApi accept an off-list ApiKeySelectionExpression on a WEBSOCKET API ---
AWS: Smithy: CreateApi.ApiKeySelectionExpression -> SelectionExpression; modeled error BadRequestException (400). Recorded behavior: a WEBSOCKET API accepts only `$request.header.x-api-key` or `$context.authorizer.usageIdentifierKey`; any other expression is refused 400 BadRequestException with the message `Invalid api key selection expression. Valid values are $request.header.x-api-key and $context.authorizer.usageIdentifierKey` - the fixed text is `Invalid api key selection expression. Valid values are <a> and <b>`, whose variable parts are the two permitted expressions. The refusal applies to CreateApi and to UpdateApi, no API is left behind by the refused create, and a refused UpdateApi applies neither the expression nor its Description.
Emulator: CreateApi with `$request.header.x-client-key` returns HTTP 201 and stores that expression.
Why: an invalid key source is accepted and persisted, so a client believes its WebSocket API will select API keys from a header AWS never reads.
Fix: CreateApi/UpdateApi validation of ApiKeySelectionExpression against the permitted set for WEBSOCKET APIs, in the apigatewayv2 service.
Traces: apigatewayv2.websocket-api-key-selection-expression-off-list-rejected.

--- Cause 5 of 7: WEBSOCKET CreateApi does not validate the quick-create CredentialsArn as a role ARN ---
AWS: Smithy: CreateApi.CredentialsArn -> Arn; modeled error BadRequestException (400). Recorded behavior: a WEBSOCKET CreateApi carrying Target plus the caller pass-through CredentialsArn form `arn:aws:iam::*:user/*` is refused 400 BadRequestException with the message `Invalid role ARN` (entirely fixed text), and no API with that name is created. A role-form ARN (`arn:aws:iam::{account}:role/{name}`) passes validation, and WEBSOCKET Target is configuration only - no integration, route or stage is synthesised.
Emulator: CreateApi returns HTTP 201 for the pass-through ARN, so the ARN-form validation never runs.
Why: a malformed credentials ARN is persisted silently; a client discovers at invoke time rather than at create time, and the refused-create cleanup contract (nothing left behind) is broken.
Fix: CreateApi validation of CredentialsArn's ARN form in the apigatewayv2 service, for the WEBSOCKET quick-create path.
Traces: apigatewayv2.websocket-create-api-ignores-quick-create-target-and-credentials.

--- Cause 6 of 7: UpdateIntegration accepts a ResponseParameters mapping whose source is a $request value ---
AWS: Smithy: UpdateIntegration.ResponseParameters -> ResponseParameters; modeled error BadRequestException (400). Recorded behavior: a response parameter mapping whose source is a request value is refused 400 BadRequestException with the message `Invalid mapping expression specified: Validation Result: warnings : [], errors : [Request mappings in Response Parameters are prohibited: <expression>]` - the fixed text is everything but `<expression>`, which is the offending mapping source taken verbatim from the request (here `$request.header.x-in`). Nothing is stored: a following GetIntegration carries no ResponseParameters and the data plane serves no mapped header.
Emulator: UpdateIntegration returns HTTP 200 and stores `{'200': {'append:header.x-echo': '$request.header.x-in'}}`.
Why: a client gets a prohibited mapping accepted and persisted; parameter-mapping validation errors that AWS surfaces at configuration time are deferred to an invoke that then behaves differently from AWS.
Fix: UpdateIntegration (and CreateIntegration) ResponseParameters mapping-expression validation in the apigatewayv2 service.
Traces: apigatewayv2.http-api-response-mapping-request-header-source-rejected-response-header-joined.

--- Cause 7 of 7: ImportApi reports an ignored OpenAPI property as a failing warning instead of importing and listing it in ImportInfo ---
AWS: Smithy: ImportApi output carries both `ImportInfo` (__listOf__string, jsonName importInfo) and `Warnings` (__listOf__string); modeled error BadRequestException (400). Recorded behavior: importing an OpenAPI 3.0.1 document whose route carries a `requestBody` (which HTTP APIs do not validate) succeeds even with FailOnWarnings=true: the API is created, `Warnings` is empty, and `ImportInfo` lists the ignored keys - `components: key [schemas] will be ignored by API Gateway` and `paths./orders.post: key [requestBody] will be ignored by API Gateway`. The route `POST /orders` is created and `components.schemas` becomes no model. A bodyless twin returns no ImportInfo at all. The distinction is that an IGNORED property is informational, not a warning.
Emulator: ImportApi raises HTTP 400 BadRequestException `Warnings found during import:\nNo integration defined for route 'POST /orders'`. Two defects compound: the ignored `requestBody`/`components.schemas` keys are not classified as ImportInfo, and a route without an integration is treated as an import warning at all, which AWS does not do.
Why: a client cannot import any OpenAPI document that declares request bodies or integration-less routes; FailOnWarnings=true - the safe, recommended setting - becomes unusable, and ImportInfo, the only channel telling the caller which document keys the service discarded, is never populated.
Fix: the ImportApi handler's OpenAPI ingestion in the apigatewayv2 service - the warning/info classification of unsupported document keys and the removal of the integration-less-route warning.
Traces: apigatewayv2.import-api-unsupported-request-body-reported-in-import-info.

## Evidence
Cause 1 - expected ApiEndpoint `https://{api-id}.execute-api.{region}.amazonaws.com` (HTTP) / `wss://{api-id}.execute-api.{region}.amazonaws.com` (WEBSOCKET); got `https://127.0.0.1:34013`, `wss://127.0.0.1:41341`, `https://127.0.0.1:36535`, `https://127.0.0.1:32881`. Assertions: "GetApi for the dual API answered ApiEndpoint 'https://127.0.0.1:34013'", "CreateApi answered ApiEndpoint 'wss://127.0.0.1:41341'", "the API endpoint 'https://127.0.0.1:32881' is not an https host under the API id".

Cause 2 - expected ('BadRequestException', 'HTTP APIs currently do not support schema validation') at HTTP 400; got HTTP 201 with body containing 'DisableSchemaValidation': True, 'ProtocolType': 'HTTP'.

Cause 3 - expected ('BadRequestException', 'HTTP APIs currently do not support an ApiKeySelectionExpression') at HTTP 400; got HTTP 200 with 'ApiKeySelectionExpression': '$request.header.x-api-key' and 'Description': 'after' applied.

Cause 4 - expected ('BadRequestException', 'Invalid api key selection expression. Valid values are $request.header.x-api-key and $context.authorizer.usageIdentifierKey') at HTTP 400; got HTTP 201 with 'ApiKeySelectionExpression': '$request.header.x-client-key', 'ProtocolType': 'WEBSOCKET'.

Cause 5 - expected ('BadRequestException', 'Invalid role ARN') at HTTP 400 for CredentialsArn='arn:aws:iam::*:user/*'; got HTTP 201 with 'ProtocolType': 'WEBSOCKET'.

Cause 6 - expected ('BadRequestException', 'Invalid mapping expression specified: Validation Result: warnings : [], errors : [Request mappings in Response Parameters are prohibited: $request.header.x-in]') at HTTP 400; got HTTP 200 with 'ResponseParameters': {'200': {'append:header.x-echo': '$request.header.x-in'}}.

Cause 7 - expected HTTP 201 with Warnings empty and ImportInfo == ['components: key [schemas] will be ignored by API Gateway', 'paths./orders.post: key [requestBody] will be ignored by API Gateway']; got HTTP 400 BadRequestException "Warnings found during import:\nNo integration defined for route 'POST /orders'".

## Steps to Reproduce
1. Cause 1: CreateApi(ProtocolType=HTTP) and CreateApi(ProtocolType=WEBSOCKET, RouteSelectionExpression='$request.body.action'); read ApiEndpoint from the response and from GetApi. Expect a DNS authority whose first label is the returned ApiId; observe an <ip>:<port> authority.
2. Cause 2: CreateApi(Name=..., ProtocolType='HTTP', DisableSchemaValidation=True). Expect 400 BadRequestException 'HTTP APIs currently do not support schema validation'; observe 201. Repeat with UpdateApi(ApiId=<http api>, DisableSchemaValidation=True, Description='after').
3. Cause 3: CreateApi(ProtocolType='HTTP', ApiKeySelectionExpression='$context.authorizer.usageIdentifierKey'), then UpdateApi(ApiId=<that id>, ApiKeySelectionExpression='$request.header.x-api-key', Description='after'). Expect 400 BadRequestException 'HTTP APIs currently do not support an ApiKeySelectionExpression' and no change; observe 200 and both members applied.
4. Cause 4: CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action', ApiKeySelectionExpression='$request.header.x-client-key'). Expect 400 BadRequestException naming the two valid values; observe 201.
5. Cause 5: CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action', Target='https://example.com/inventory', CredentialsArn='arn:aws:iam::*:user/*'). Expect 400 BadRequestException 'Invalid role ARN'; observe 201.
6. Cause 6: create an HTTP API with an AWS_PROXY integration, then UpdateIntegration(ResponseParameters={'200': {'append:header.x-echo': '$request.header.x-in'}}). Expect the 400 prohibited-request-mapping refusal and nothing stored; observe 200 and the mapping stored.
7. Cause 7: ImportApi(FailOnWarnings=True, Body=<OpenAPI 3.0.1 with paths./orders.post.requestBody referencing components.schemas.Order>). Expect 201 with ImportInfo listing the two ignored keys and no Warnings; observe 400 BadRequestException 'Warnings found during import: ...'.
