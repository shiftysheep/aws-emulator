Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.delete-method-removes-integration apigateway.put-integration-without-method-not-found apigateway.get-integration-response-not-found-vs-badrequest
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.delete-method-removes-integration|run#9|AssertionError|assert message == "Invalid Integration identifier specified", f"unexpected message: {message!r}"
Issue-Key: apigateway.put-integration-without-method-not-found|run#15|AssertionError|assert absent_code_message == (
Issue-Key: apigateway.get-integration-response-not-found-vs-badrequest|run#17|AssertionError|assert msg_b == "Invalid Integration identifier specified", f"unexpected message B: {msg_b!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 9feb8b32d0f48c410ab4020a437d0ba939e4bc41

# apigateway: 2 causes — GetIntegration and GetIntegrationResponse report 'Invalid Method identifier specified' where AWS reports 'Invalid Integration identifier specified'

> _Note: this issue was identified against the code base at commit `9feb8b32d0f48c410ab4020a437d0ba939e4bc41`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIntegration

## Description
The integration-read path of the REST control plane answers a 404 NotFoundException whose message names the wrong resource kind: it reports the METHOD as the missing identifier whenever the lookup fails, including the cases where AWS names the INTEGRATION. The HTTP status (404) and the error code (NotFoundException) are correct in every case; only the message text diverges, so a client that keys on the refusal's message to tell 'this method has no integration' apart from 'this method does not exist' is misled. Three behavioral checks fail on exactly this substitution, across two operations.

Cause 1 of 2: GetIntegration on a method that does not exist (or no longer exists) returns the method-level message instead of the integration-level one.
  AWS:      Smithy (com-amazonaws-apigateway-backplanecontrolservice): GetIntegration, GET /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}/integration, errors BadRequestException(400), NotFoundException(404), TooManyRequestsException(429), UnauthorizedException(401). The model does not state message text, so this is recorded behavior only: AWS refuses GetIntegration with HTTP 404, code NotFoundException and the message 'Invalid Integration identifier specified'. That message is entirely fixed text — it carries no value taken from the request or from state — and AWS uses it both when the method was deleted (DeleteMethod removes the method together with its integration) and when the resource never had a method at all.
  Emulator: answers 404 NotFoundException with the message 'Invalid Method identifier specified'.
  Why:      a client distinguishing a missing integration from a missing method by the refusal message (the only thing that differs — code and status are identical) reads 'the method is gone' for a call AWS answers 'the integration is gone'. Tooling that reconciles a method's integration after a delete, or that probes a freshly created resource, branches the wrong way.
  Fix:      the GetIntegration handler's not-found path (its lookup/validation step) must emit the integration-identifier message when the integration cannot be resolved, including when the resolution fails because the enclosing method is absent — it must not fall through to the method handler's message.
  Traces:   apigateway.delete-method-removes-integration (GetIntegration after DeleteMethod on the same resource/httpMethod); apigateway.put-integration-without-method-not-found (GetIntegration on a resource that never had a method, read back after the refused PutIntegration).

Cause 2 of 2: GetIntegrationResponse for an httpMethod that was never defined on the resource returns the method-level message instead of the integration-level one.
  AWS:      Smithy: GetIntegrationResponse, GET /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}/integration/responses/{statusCode}, statusCode @pattern ^[1-5]\d\d$, errors BadRequestException(400), NotFoundException(404), TooManyRequestsException(429), UnauthorizedException(401). Message text is not modeled, so recorded behavior only: AWS splits the 404 by which identifier failed to resolve — an existing method+integration with no response for the requested status code is refused 404 NotFoundException 'Invalid Response status code specified', while an httpMethod with no method/integration at all is refused 404 NotFoundException 'Invalid Integration identifier specified'. Both messages are wholly fixed text with no request- or state-derived parts.
  Emulator: serves the status-code branch correctly ('Invalid Response status code specified') but answers the undefined-method branch 404 NotFoundException 'Invalid Method identifier specified'.
  Why:      the two 404 branches of one operation become indistinguishable from AWS's pair, so a caller cannot tell 'the method/integration is not configured' from 'that status code has no integration response' — the distinction AWS deliberately encodes in the message, since the code and status are the same for both.
  Fix:      the GetIntegrationResponse handler's not-found path must use the integration-identifier message when the method/integration cannot be resolved, keeping the existing status-code message only for the case where the integration exists but the requested status code has no response.
  Traces:   apigateway.get-integration-response-not-found-vs-badrequest (case B: GET on httpMethod=DELETE of a resource whose only method is GET).

No open issue covers this message wording; the apigateway issues the report marks as owners of other checks (e.g. 20261209T133528Z-apigateway-control-plane-10-causes-clientcertificateid-refuses-every.md and 20261216T212523Z-apigateway-10-causes-validator-reason-wording-escapejavascript-request.md) do not carry these three replay keys.

## Evidence
apigateway.delete-method-removes-integration — after PutMethod GET + PutIntegration MOCK + DeleteMethod, GetIntegration(restApiId, resourceId, httpMethod='GET'):
  expected: 404 NotFoundException, Message == 'Invalid Integration identifier specified'
  actual:   404 NotFoundException, Message == 'Invalid Method identifier specified'
  AssertionError: unexpected message: 'Invalid Method identifier specified'

apigateway.put-integration-without-method-not-found — on an orphan resource with no method, PutIntegration is correctly refused 404 NotFoundException 'Invalid Method identifier specified'; the follow-up GetIntegration(restApiId, resourceId, httpMethod='GET') then diverges:
  expected: 404 NotFoundException, Message == 'Invalid Integration identifier specified'
  actual:   404 NotFoundException, Message == 'Invalid Method identifier specified'
  AssertionError: unexpected NotFoundException message: 'Invalid Method identifier specified'

apigateway.get-integration-response-not-found-vs-badrequest — resource 'items' has only a GET method+MOCK integration with a 200 integration response.
  case A GetIntegrationResponse(httpMethod='GET', statusCode='404'): expected 404 NotFoundException 'Invalid Response status code specified' — matches.
  case B GetIntegrationResponse(httpMethod='DELETE', statusCode='200'):
    expected: 404 NotFoundException, Message == 'Invalid Integration identifier specified'
    actual:   404 NotFoundException, Message == 'Invalid Method identifier specified'
    AssertionError: unexpected message B: 'Invalid Method identifier specified'

In all three the status code and error code match AWS; only the message's fixed text is wrong.

## Steps to Reproduce
Cause 1 (GetIntegration):
1. CreateRestApi (REGIONAL), find the '/' root resource, CreateResource with any pathPart.
2. PutMethod(httpMethod='GET', authorizationType='NONE'); PutIntegration(httpMethod='GET', type='MOCK').
3. DeleteMethod(httpMethod='GET').
4. GetIntegration(restApiId, resourceId, httpMethod='GET') -> observe 404 NotFoundException with Message 'Invalid Method identifier specified'; AWS answers 'Invalid Integration identifier specified'.
5. Variant without the delete: CreateResource and do NOT call PutMethod, then GetIntegration(httpMethod='GET') -> same wrong message.

Cause 2 (GetIntegrationResponse):
1. CreateRestApi, CreateResource pathPart='items'.
2. PutMethod(httpMethod='GET', authorizationType='NONE'); PutIntegration(httpMethod='GET', type='MOCK', requestTemplates={'application/json': '{"statusCode": 200}'}); PutMethodResponse(statusCode='200'); PutIntegrationResponse(statusCode='200').
3. GetIntegrationResponse(httpMethod='GET', statusCode='404') -> 404 NotFoundException 'Invalid Response status code specified' (correct).
4. GetIntegrationResponse(httpMethod='DELETE', statusCode='200') -> observe 404 NotFoundException with Message 'Invalid Method identifier specified'; AWS answers 'Invalid Integration identifier specified'.
