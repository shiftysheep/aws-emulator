Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.update-websocket-api-cors-configuration-rejected
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.update-websocket-api-cors-configuration-rejected|run#6|AssertionError|assert stored == _CORS, f"the HTTP API stored CorsConfiguration {stored!r}, expected {_CORS!r}"
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 9feb8b32d0f48c410ab4020a437d0ba939e4bc41

# apigatewayv2 UpdateApi/GetApi injects AllowCredentials=false into an HTTP API's stored CorsConfiguration, which AWS leaves absent when it was not supplied

> _Note: this issue was identified against the code base at commit `9feb8b32d0f48c410ab4020a437d0ba939e4bc41`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
Cause 1 of 1: UpdateApi(ApiId=<http api>, CorsConfiguration={AllowOrigins, AllowMethods, MaxAge}) stores a CorsConfiguration that GetApi then returns with an extra member, AllowCredentials: false, that the request never supplied. Failing check: apigatewayv2.update-websocket-api-cors-configuration-rejected.

AWS: Smithy: apigatewayv2 UpdateApi (PATCH /v2/apis/{ApiId}) / GetApi (GET /v2/apis/{ApiId}) project member CorsConfiguration of shape com.amazonaws.apigatewayv2#Cors, whose members are AllowCredentials (__boolean, jsonName allowCredentials), AllowHeaders, AllowMethods, AllowOrigins, ExposeHeaders and MaxAge (IntegerWithLengthBetweenMinus1And86400, range -1..86400). None of these members carries a @default or @required, so an unsupplied member has no modeled value. Recorded behavior: after UpdateApi sets a CorsConfiguration consisting only of AllowOrigins, AllowMethods and MaxAge on an HTTP API, GetApi returns that CorsConfiguration member-for-member — AllowCredentials is ABSENT from the returned structure because it was never supplied, i.e. the API's stored CORS policy contains exactly the configured members. (Values in the recording — the origin string, the method and the max-age number — are request values filling the template, not part of the requirement; the requirement is that the returned CorsConfiguration has exactly the key set the request supplied.)

Emulator: GetApi returns {'AllowCredentials': False, 'AllowMethods': ['GET'], 'AllowOrigins': ['https://example.com'], 'MaxAge': 600} for a CorsConfiguration that was set as {'AllowOrigins': [...], 'AllowMethods': ['GET'], 'MaxAge': 600} — an AllowCredentials: false member has been materialised into the stored/returned structure. The HTTP call succeeds (2xx); the divergence is the extra member in the response body. Hypothesis: this is a side effect of the store-time defaulting suggested as an alternative fix in the resolved issue 20261211T133019Z-apigatewayv2-exportapi-the-exported-x-amazon-apigateway-cors.md (ExportApi's x-amazon-apigateway-cors must carry allowCredentials: false) — that defaulting belongs in the ExportApi OpenAPI serializer only, not in the CreateApi/UpdateApi state, because GetApi must echo back exactly the members configured. This issue does NOT reopen that one: the call is not refused, and ExportApi's rendering is not what diverges here.

Why: a client that reads back the CORS policy it just wrote — a drift detector, a CloudFormation/CDK/Terraform-style diff over GetApi, or any test asserting the configuration round-trips — sees a member it never set and reports spurious drift, and a client that treats the presence of AllowCredentials as 'credentials were explicitly configured' draws the wrong conclusion.

Fix: the UpdateApi (and CreateApi) handler's CorsConfiguration state write and/or the GetApi response projection for the Cors shape — unsupplied Cors members must be stored and projected as absent, with the allowCredentials: false materialisation confined to the ExportApi serializer.

Traces: apigatewayv2.update-websocket-api-cors-configuration-rejected (the check fails at its HTTP-API positive control, so the rest of its contract — UpdateApi on a WEBSOCKET API refusing with BadRequestException 'Cors is not supported for WEBSOCKET protocolType ' (note the trailing space, fixed text; 'WEBSOCKET' is the request's ProtocolType), the refused update leaving the WebSocket API's Description and CorsConfiguration untouched, and the same update without CORS then applying — is never reached and remains unverified by this run).

## Evidence
Check apigatewayv2.update-websocket-api-cors-configuration-rejected, assertion at check line 67 (positive control on the HTTP API):
AssertionError: the HTTP API stored CorsConfiguration {'AllowCredentials': False, 'AllowMethods': ['GET'], 'AllowOrigins': ['https://example.com'], 'MaxAge': 600}, expected {'AllowOrigins': ['https://example.com'], 'AllowMethods': ['GET'], 'MaxAge': 600}
Expected (AWS): GetApi().CorsConfiguration == the exact structure passed to UpdateApi — keys AllowOrigins, AllowMethods, MaxAge only.
Actual (emulator): the same three members plus AllowCredentials: False.
No error code or non-2xx status is involved; both UpdateApi and GetApi returned 200.

## Steps to Reproduce
1. apigatewayv2 CreateApi(Name=<unique>, ProtocolType='HTTP', Description='before') -> ApiId.
2. UpdateApi(ApiId=<id>, CorsConfiguration={'AllowOrigins': ['https://example.com'], 'AllowMethods': ['GET'], 'MaxAge': 600}) — AllowCredentials, AllowHeaders and ExposeHeaders are NOT supplied.
3. GetApi(ApiId=<id>) and read CorsConfiguration.
4. Observe the emulator returns an additional 'AllowCredentials': False member; AWS returns only the three configured members.
5. (Blocked downstream by the same cause: UpdateApi(ApiId=<websocket api>, CorsConfiguration=<same>, Description='after') must be refused BadRequestException 'Cors is not supported for WEBSOCKET protocolType ', must leave Description='before' and must leave no CorsConfiguration on the WebSocket API, and the same update without CORS must then set Description='after'.)
