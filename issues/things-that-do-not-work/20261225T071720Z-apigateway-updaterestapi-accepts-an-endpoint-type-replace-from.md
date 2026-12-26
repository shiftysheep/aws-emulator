Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.endpoint-type-edge-to-regional-update-and-private-to-edge-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.endpoint-type-edge-to-regional-update-and-private-to-edge-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected the update to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 628d8028b152713ca64c9e362c800141ce89d744

# apigateway UpdateRestApi accepts an endpoint-type replace from PRIVATE to EDGE instead of refusing it with BadRequestException

> _Note: this issue was identified against the code base at commit `628d8028b152713ca64c9e362c800141ce89d744`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRestApi

## Description
Cause 1 of 1: UpdateRestApi does not enforce the legal endpoint-type transitions of a REST API. A replace patch on /endpointConfiguration/types/PRIVATE with value EDGE is accepted and the API is actually moved to EDGE.

AWS: UpdateRestApi (Smithy: PATCH /restapis/{restApiId}, input patchOperations: ListOfPatchOperation, output RestApi, modeled error BadRequestException @httpError 400) permits only the migrations API Gateway documents (see apigateway-api-migration): EDGE<->REGIONAL and PRIVATE->REGIONAL. A PRIVATE API cannot become EDGE: AWS refuses the patch with HTTP 400 BadRequestException and the message "Cannot update endpoint from PRIVATE to EDGE" (fixed text; the two endpoint-type names in it are the current type taken from the API's stored endpointConfiguration and the requested target value taken from the patch operation). The refused call leaves the API's endpointConfiguration.types unchanged at [PRIVATE], and the neighbouring legal move PRIVATE->REGIONAL still succeeds.

Emulator: the same patch returns HTTP 200 with a full RestApi body whose endpointConfiguration.types reads ["EDGE"], i.e. the illegal transition is applied and no error is raised. The replay records the 200 response (endpointConfiguration {'types': ['EDGE'], 'ipAddressType': 'dualstack'}) where a BadRequestException was expected, so the subsequent read of the API also reports EDGE rather than PRIVATE.

Why: a client that relies on AWS rejecting the unsupported migration gets no signal that its change is invalid, and the emulated API silently leaves the private-endpoint regime: it keeps no vpcEndpointIds contract and is reported as an edge-optimized API that AWS could never have produced. Error-handling paths that catch BadRequestException (migration tooling, infrastructure reconcilers probing which transitions are allowed) take the success branch and diverge from real accounts.

Fix: the UpdateRestApi handler's patch application / validation for /endpointConfiguration/types — reject the PRIVATE->EDGE transition before mutating state, raising BadRequestException (400) with AWS's message, and leave the stored endpoint configuration untouched.

Traces: apigateway.endpoint-type-edge-to-regional-update-and-private-to-edge-rejected (the EDGE->REGIONAL leg of the same check passes; only the PRIVATE->EDGE refusal diverges).

## Evidence
Check apigateway.endpoint-type-edge-to-regional-update-and-private-to-edge-rejected:
Expected: ('BadRequestException', 'Cannot update endpoint from PRIVATE to EDGE') for update_rest_api(restApiId=<private api>, patchOperations=[{op: replace, path: /endpointConfiguration/types/PRIVATE, value: EDGE}]), and GetRestApi still reading types == ['PRIVATE'].
Actual: HTTP 200 with the RestApi body, e.g. {'id': '<api-id>', 'endpointConfiguration': {'types': ['EDGE'], 'ipAddressType': 'dualstack'}, 'apiStatus': 'AVAILABLE', ...}; harness raised AssertionError: "expected the update to be refused, but it succeeded".
Smithy: UpdateRestApi errors include BadRequestException (client, httpError 400).

## Steps to Reproduce
1. apigateway.create_rest_api(name=<unique>, endpointConfiguration={'types': ['PRIVATE']}).
2. apigateway.update_rest_api(restApiId=<id>, patchOperations=[{'op': 'replace', 'path': '/endpointConfiguration/types/PRIVATE', 'value': 'EDGE'}]).
3. Observe HTTP 200 and endpointConfiguration.types == ['EDGE']; AWS answers 400 BadRequestException 'Cannot update endpoint from PRIVATE to EDGE' and GetRestApi still reads ['PRIVATE'].
4. (Control) the legal move with value 'REGIONAL' must still succeed.
