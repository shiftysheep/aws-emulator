Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-product-page-lifecycle
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-product-page-lifecycle
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|GetProductPage|4xx->4xx|$.message
Issue-Key: apiportal|CreateProductPage|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 850f5483f5495942be8694c92a2bf6e18913ba4f

# apiportal product-page not-found refusals name the wrong resource and reuse the shape doc as the message

> _Note: this issue was identified against the code base at commit `850f5483f5495942be8694c92a2bf6e18913ba4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductPage

## Description
Two distinct defects in how the API Portal control plane words its ResourceNotFoundException on the product-page operations. 2 causes, 2 divergence clusters. Both operations DO answer - neither is blocked by a scaffold stub, and both clusters are reported by the wire replay with an EMPTY owned_by, so no open issue carries their replay key.

Cause 1 of 2: GetProductPage reports the child resource as missing when the parent product is the resource that cannot be resolved.
  AWS: Smithy: GetProductPage (GET /products/{productId}/productpages/{productPageId}) models ResourceNotFoundException with httpError 404; the shape's doc reads "The requested resource does not exist, or you do not have access to it." and its single member is `message` (@required, String). The model does not state which resource is named, so: recorded behavior only - when the page cannot be resolved because its parent product is gone, the refusal is 404 with the message `Product not found`. The entire message is FIXED TEXT: there are no variable parts, and neither the productId nor the productPageId appears in it. Hypothesis: the handler resolves the path's parent product first and refuses on that resource, so the child page is never reached and never named.
  Emulator: answers 404 with `$.message` = `ProductPage not found` - correct status and correct fixed-text form, but it names the child resource, i.e. it resolves (or labels) the page without first resolving the product in the path.
  Why: a client that branches on the not-found message cannot tell whether the product or only the page is gone. A caller seeing `ProductPage not found` re-creates just the page under a productId that no longer exists and gets a second, unexplained failure, where AWS's `Product not found` tells it to re-create the product.
  Fix: the GetProductPage handler's resource resolution - resolve the `productId` path label against stored products BEFORE looking up the page, and raise ResourceNotFoundException("Product not found") from that branch; keep `ProductPage not found` only for a page missing under a product that does exist.
  Traces: apiportal-product-page-lifecycle#task#11.

Cause 2 of 2: CreateProductPage under a missing product emits the ResourceNotFoundException shape's DOCUMENTATION sentence, with the product id interpolated, instead of AWS's fixed message.
  AWS: Smithy: CreateProductPage (POST /products/{productId}/productpages, success code 201) models ResourceNotFoundException with httpError 404; `productId` is a required httpLabel of ProductId (@length min 10 max 30, @pattern ^[a-z0-9]+$). Recorded behavior: creating a page under a product that does not exist is refused 404 with message `Product not found` - the whole message is fixed text, and the request's productId is NOT part of it.
  Emulator: answers 404 with `$.message` = `Product <productId> does not exist, or you do not have access to it.` - the ResourceNotFoundException shape's doc sentence reused verbatim as the wire message, with the request's product id interpolated into it. The doc sentence describes the error CLASS; it is not the message AWS puts on the wire for this refusal.
  Why: an exact-match client or log scraper keyed on `Product not found` never matches, and the emulator's message varies with every request where AWS's is constant - so no client can treat it as a stable signal.
  Fix: the CreateProductPage handler's parent-product resolution, and the shared helper that builds ResourceNotFoundException from the shape's documentation - emit the fixed sentence `Product not found`, with no interpolated identifier.
  Traces: apiportal-product-page-lifecycle#task#13.

Related but NOT covering: open issue 20261216T210929Z-apiportal-refusal-paths-wrong-status-missing-refusals-and.md reports the same doc-sentence-as-message defect for GetProduct and DeleteProduct (its Cause 2), and the `ProductPage not found` wording for UpdateProduct.displayOrder (its Cause 7). It does not mention GetProductPage or CreateProductPage, and the replay reports both clusters here as unowned, so neither of these two steps is gated by that issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator up; 185 steps, 69 passed, score 37.3%). Both clusters: verdict mismatch, owned_by empty, stub_path empty.

Cause 1 - apiportal-product-page-lifecycle#task#11, GetProductPage, status 404 -> 404 (status class is correct):
  expected $.message: 'Product not found'
  actual   $.message: 'ProductPage not found'
  Fixed text of the expected message: the whole string. Variable parts: none.

Cause 2 - apiportal-product-page-lifecycle#task#13, CreateProductPage, status 404 -> 404 (status class is correct):
  expected $.message: 'Product not found'
  actual   $.message: 'Product p000000001 does not exist, or you do not have access to it.'
  Fixed text of the expected message: the whole string. In the ACTUAL message, 'does not exist, or you do not have access to it.' is the ResourceNotFoundException shape's doc sentence and 'p000000001' is the request's productId taken from emulator state - neither belongs on the wire; the recorded id itself is a per-run value and is not part of any requirement.

Model evidence (services/service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/com-amazonaws-apiportal-apiportalcontrolservice.json):
  GetProductPage  http {GET /products/{productId}/productpages/{productPageId}, code 200}; errors AccessDeniedException 403, BadRequestException 400, LimitExceededException 429, ResourceNotFoundException 404.
  CreateProductPage http {POST /products/{productId}/productpages, code 201}; same error set.
  com.amazonaws.apiportal#ResourceNotFoundException: errorKind client, httpError 404, member message (String, @required), doc "The requested resource does not exist, or you do not have access to it."

## Steps to Reproduce
Against the emulator's apiportal endpoint:

Cause 1: CreateProduct -> CreateProductPage under it -> DeleteProduct (so the parent product no longer resolves) -> GET /products/{productId}/productpages/{productPageId}. Expect 404 with $.message 'Product not found'; observe 404 with 'ProductPage not found'.

Cause 2: POST /products/{productId}/productpages with a syntactically valid productId (10-30 chars, ^[a-z0-9]+$) that names no stored product. Expect 404 with $.message 'Product not found'; observe 404 with 'Product <productId> does not exist, or you do not have access to it.'

Or replay fixture apiportal-product-page-lifecycle, steps task#11 and task#13.
