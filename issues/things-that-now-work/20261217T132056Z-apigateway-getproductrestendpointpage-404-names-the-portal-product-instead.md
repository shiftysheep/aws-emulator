Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-portal-product-error-paths
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-portal-product-error-paths
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|GetProductRestEndpointPage|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# apigateway GetProductRestEndpointPage 404 names the portal product instead of the page and interpolates account and id

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductRestEndpointPage

## Description
One net-new apigateway divergence in this replay (1 cause). It is the only cluster in the whole corpus the replay reports unowned (owned_by []) and unblocked (stub_path ''); every other divergence this run is already carried by an open issue.

Cause 1 of 1: GetProductRestEndpointPage's not-found refusal reports the wrong resource kind and appends per-request/per-account values to the message (fixture apigatewayv2-portal-product-error-paths, step task#5).

AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json) -- GetProductRestEndpointPage is GET /v2/portalproducts/{PortalProductId}/productrestendpointpages/{ProductRestEndpointPageId}, success code 200, and models AccessDeniedException 403, BadRequestException 400, NotFoundException 404, TooManyRequestsException 429. NotFoundException (httpError 404; shape doc 'The resource specified in the request was not found. See the message field for more information.') carries Message (jsonName message, doc 'Describes the error encountered.') and ResourceType (jsonName resourceType). The model does not fix the message text, so: recorded behavior only -- when the addressed REST endpoint page cannot be resolved (here because the portal product in the path does not exist), AWS answers HTTP 404 with the message 'ProductRestEndpointPage not found'. That message is ENTIRELY fixed text: it is the <ResourceKind> not found sentence API Gateway's portal surface uses, naming the resource kind the request addressed -- the endpoint page -- and it contains NO variable parts at all: no account id, no resource id, no path echo. Sibling resources in this surface follow the same template with their own kind name.

Emulator: answers the right status (404) but with the message 'Product not found in account 000000000000 with id zzzz999999zzzz9999'. Its fixed text is 'Product not found in account ' / ' with id ', and its variable parts are the caller's account id and the portal product id taken from the request path -- both invented slots that AWS's message does not have. Two things diverge: (a) the resource kind is reported as 'Product' (the parent portal product) rather than 'ProductRestEndpointPage' (the resource the operation addresses), and (b) the message is interpolated per request where AWS's is constant. Hypothesis: the handler resolves the PortalProductId first and raises the generic portal-product not-found helper, returning before the endpoint-page lookup can produce its own kind-specific refusal.

Why: a client branching on the refusal text cannot tell which resource was missing -- it is told the product is absent when the API it called was asking about a page -- so recovery logic re-creates or re-reads the wrong resource. Any exact-match assertion on 'ProductRestEndpointPage not found' fails, and because the emulator folds the account id and the requested id into the sentence, the message also varies per request where AWS's does not, defeating message matching entirely.

Fix: the GetProductRestEndpointPage handler in the apigatewayv2 service crate -- specifically the not-found path it shares with the portal-product lookup. It must raise NotFoundException with the endpoint-page resource-kind sentence rather than delegating to the portal-product not-found helper, and must not interpolate the account id or the requested id into the message.

Traces: apigatewayv2-portal-product-error-paths#task#5 (cluster representative; affected_count 1, no other members).

Related open issues that do NOT cover this cluster: 20261215T015641Z-apigateway-getproductrestendpointpage-returns-an-emulator-authored-unable-to.md concerns the same operation but a different replay key (apigateway|GetProductRestEndpointPage|2xx->2xx|$.statusException.message -- a 200 whose statusException reports an internal rendering failure), not this 404 message; 20261216T191929Z-apiportal-5-net-new-causes-product-validation-and.md Cause 4 describes an interpolated 'Product not found' in the apiportal service's GetProduct/UpdateProduct, a different service and different operations. The replay confirms this cluster is unowned.

## Evidence
Replay cluster: service=apigateway | GetProductRestEndpointPage | status=404->404 | keys=$.message; verdict mismatch; stub_path ''; owned_by [] (unowned -- no OPEN issue carries this replay key); affected_count 1 (apigatewayv2-portal-product-error-paths#task#5).

Expected (recorded AWS behavior): HTTP 404, NotFoundException, $.message = 'ProductRestEndpointPage not found'.

Actual (emulator): HTTP 404, $.message = 'Product not found in account 000000000000 with id zzzz999999zzzz9999'.

Replay detail verbatim: "$.message: value_mismatch (expected 'ProductRestEndpointPage not found', got 'Product not found in account 000000000000 with id zzzz999999zzzz9999')".

Fixed text vs per-run values: AWS's whole message 'ProductRestEndpointPage not found' is fixed text with no slots. In the emulator's message, 'Product not found in account ' and ' with id ' are its own fixed text, while '000000000000' (the account) and 'zzzz999999zzzz9999' (the portal product id from the request path) are values of this run filling slots AWS does not have -- they are not part of any requirement. The HTTP status (404) matches; the divergence is entirely the error message's wording and shape.

Model citation: GetProductRestEndpointPage errors = [AccessDeniedException 403, BadRequestException 400, NotFoundException 404, TooManyRequestsException 429]; NotFoundException.message jsonName 'message'.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus().
2. Replay fixture apigatewayv2-portal-product-error-paths; steps task#1..task#4 pass.
3. At task#5 the fixture calls GetProductRestEndpointPage -- GET /v2/portalproducts/{PortalProductId}/productrestendpointpages/{ProductRestEndpointPageId} -- addressing a portal product id that does not exist in the account (the recording uses the sentinel id 'zzzz999999zzzz9999').
4. Expect HTTP 404 NotFoundException with the exact message 'ProductRestEndpointPage not found'.
5. Observe HTTP 404 with 'Product not found in account <accountId> with id <portalProductId>' instead: the wrong resource kind, plus an account id and a request id interpolated into a message AWS keeps constant.
