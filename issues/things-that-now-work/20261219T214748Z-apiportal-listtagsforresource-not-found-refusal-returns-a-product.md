Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-product-tagging-lifecycle
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-product-tagging-lifecycle
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|ListTagsForResource|4xx->4xx|$.message
Issue-Key: apiportal|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 7c3685dfd1414d59bf756dcc310e80895279128f

# apiportal ListTagsForResource not-found refusal returns a product-specific message instead of AWS's fixed 'Resource was not found'

> _Note: this issue was identified against the code base at commit `7c3685dfd1414d59bf756dcc310e80895279128f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
The resource-agnostic tagging read path of the API Portal control plane answers a missing resource with the product handler's interpolated not-found sentence (and the shape documentation reused as a message) instead of the fixed, resource-agnostic sentence AWS returns from the tagging APIs. 1 cause, 1 divergence cluster. ListTagsForResource is implemented and DOES answer - it is not blocked by a scaffold stub.

Cause 1 of 1: ListTagsForResource against an ARN whose resource does not exist answers 404 with 'Product <productId> does not exist, or you do not have access to it.' instead of 'Resource was not found'.
  AWS: Smithy (services/service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/com-amazonaws-apiportal-apiportalcontrolservice.json): ListTagsForResource is GET /tags/{resourceArn} (success 200) with input resourceArn -> ResourceArn (@required, httpLabel, @length 20..2048, @pattern ^arn:aws[a-z\-]*:[a-z0-9\-]+:[a-z0-9\-]*:([0-9]{12})?:.+$); its modelled client errors are AccessDeniedException 403, BadRequestException 400, LimitExceededException 429 and ResourceNotFoundException 404 (ResourceNotFoundException has a single @required `message` member; its shape doc reads 'The requested resource does not exist, or you do not have access to it.' - that doc is the error CLASS description, not the wire message). Recorded behaviour: a ListTagsForResource on an ARN that names a resource which does not exist (here a product ARN for a deleted/never-created product) is refused 404 with message exactly `Resource was not found`. The whole message is FIXED text: there are no variable parts - the tagging API deliberately does not name the resource type or echo any id from the request, because /tags/{resourceArn} is shared by every taggable API Portal resource.
  Emulator: answers 404 with $.message `Product p000000001 does not exist, or you do not have access to it.` - i.e. the ResourceNotFoundException shape's documentation sentence reused verbatim as the wire message, with the resource TYPE hard-coded to 'Product' and the id parsed out of the request ARN interpolated into it. The same step also shows x-amzn-errortype: `ResourceNotFoundException`, which the fixture's recorded header does not match (Hypothesis: the recorded header carries a differently shaped identifier for this error; the fixture asserts its shape, not a literal, so only the shape divergence is observable here - the message divergence above is the grounded requirement).
  Why: a client of the tagging surface branches on a single, resource-independent refusal sentence, so an exact-match assertion on 'Resource was not found' never matches; worse, the emulator's message varies per request (it embeds a generated product id) where AWS's is constant, so nothing downstream can key, cache or compare on it. Clients tagging a non-product resource would also be told the resource is a 'Product'.
  Fix: the apiportal ListTagsForResource handler's resource-resolution path (and the shared helper that builds ResourceNotFoundException from the shape's doc string) - the tagging operations must raise ResourceNotFoundException with the fixed message 'Resource was not found' rather than delegating to the product-specific not-found formatter.
  Traces: apiportal-product-tagging-lifecycle#task#9 (ListTagsForResource, 404->404).

Related but NOT covering: open issue 20261216T210929Z-apiportal-refusal-paths-wrong-status-missing-refusals-and.md reports the same doc-as-message defect for GetProduct/DeleteProduct (Cause 2, where AWS's fixed sentence is 'Product not found') and for TagResource's empty-map refusal (Cause 4), but it carries no replay key for this ListTagsForResource step and its required sentence ('Product not found') is NOT the sentence the tagging read path must emit, so fixing it does not close this. Open issue 20261216T210929Z-apiportal-validation-refusals-answer-unmodeled-validationexception-with-non.md covers the 400-class ValidationException error-code defect only, not this 404.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200 and the :44443 data listener accepts; 185 steps, 74 passed, 101 mismatched, score 40.0%).

apiportal-product-tagging-lifecycle#task#9 - ListTagsForResource, expected status 404, actual status 404 (status class is correct):
  $.message: value_mismatch
    expected: 'Resource was not found'
    actual:   'Product p000000001 does not exist, or you do not have access to it.'
    (The literal `p000000001` is the fixture run's generated product id - it fills a slot AWS's message does not have; the requirement is the fixed sentence 'Resource was not found' with NO variable parts.)
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  divergence_key: service=apiportal|ListTagsForResource|status=404->404|keys=$.message,$headers.x-amzn-errortype
  affected_count: 1 (no other fixture step in the corpus exercises this cluster); owned_by: none - no open issue carries this replay key.

Model evidence (smithy_query on com-amazonaws-apiportal-apiportalcontrolservice.json):
  ListTagsForResource: http {GET /tags/{resourceArn}, code 200}, readonly; input resourceArn @required @httpLabel @length 20..2048 @pattern ^arn:aws[a-z\-]*:[a-z0-9\-]+:[a-z0-9\-]*:([0-9]{12})?:.+$; output tags (map, @length 1..50); errors AccessDeniedException 403, BadRequestException 400, LimitExceededException 429, ResourceNotFoundException 404.
  ResourceNotFoundException: structure, errorKind client, httpError 404, members {message: String @required}, doc 'The requested resource does not exist, or you do not have access to it.' - the emulator emits this doc sentence (with 'The requested resource' replaced by 'Product <id>') as the message.

## Steps to Reproduce
Against the emulator's apiportal endpoint:
1. CreateProduct -> note the returned productId and product ARN (arn:aws:apiportal:<region>:<account>:products/<productId>).
2. DeleteProduct(productId) (or simply use an ARN for a productId that was never created).
3. GET /tags/<that product ARN>  (ListTagsForResource).
4. Observe HTTP 404 with body message 'Product <productId> does not exist, or you do not have access to it.' where AWS answers HTTP 404 with the fixed message 'Resource was not found'; note that re-running with a different product id changes the emulator's message, which AWS's does not.

Or replay fixture apiportal-product-tagging-lifecycle, step task#9.
