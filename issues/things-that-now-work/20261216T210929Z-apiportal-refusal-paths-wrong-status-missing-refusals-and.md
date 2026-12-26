Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-managed-api-refusals-without-discovery
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-managed-api-refusals-without-discovery apiportal-product-api-page-update-refusals apiportal-custom-product-lifecycle apiportal-product-managed-api-association-and-discovery-defaults apiportal-product-request-list-and-length-limits apiportal-product-request-member-bounds apiportal-product-tagging-lifecycle apiportal-rule-based-product-filter-count apiportal-product-page-lifecycle-and-display-order apiportal-product-section-api-page-arn-length
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|GetManagedApi|4xx->4xx|$.message
Issue-Key: apiportal|GetManagedApi|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|UpdateProductApiPage|4xx->4xx|$.message
Issue-Key: apiportal|GetProduct|4xx->4xx|$.message
Issue-Key: apiportal|DeleteProduct|4xx->4xx|$.message
Issue-Key: apiportal|TagResource|4xx->4xx|$.message
Issue-Key: apiportal|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|UntagResource|2xx->4xx|$
Issue-Key: apiportal|UntagResource|2xx->4xx|status
Issue-Key: apiportal|GetProduct|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|GetProduct|4xx->4xx|status
Issue-Key: apiportal|UpdateProduct|4xx->2xx|$.message
Issue-Key: apiportal|UpdateProduct|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apiportal|UpdateProduct|4xx->2xx|status
Issue-Related: 20261216T210929Z-apiportal-validation-refusals-answer-unmodeled-validationexception-with-non.md
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apiportal refusal paths: wrong status, missing refusals and emulator-authored error messages

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetManagedApi

## Description
Eight distinct defects in how the API Portal control plane refuses (or fails to refuse) a request: message wording, one wrong status class, one spurious refusal, and two refusals the emulator never makes. 8 causes, 10 divergence clusters. All of these operations DO answer - none is blocked by a scaffold stub.

Cause 1 of 8: the regex-constraint sentence prints the model's ANCHORED pattern instead of AWS's unanchored one.
  AWS: Smithy: ProductId / ManagedApiId / ProductApiPageId all carry @pattern "^[a-z0-9]+$" with @length min 10 max 30. Recorded behavior: the refusal sentence is `Member must satisfy regular expression pattern: [a-z0-9]+` - AWS renders the pattern with the `^`/`$` anchors stripped. Fixed text: `<n> validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: `; variable parts: the request's value, the member name, and the pattern as rendered from the model.
  Emulator: emits `Member must satisfy regular expression pattern: ^[a-z0-9]+$` - the raw anchored trait value.
  Why: a client or test asserting on the documented sentence never matches, and a user shown `^[a-z0-9]+$` is being shown the service's internal trait rather than the pattern AWS publishes in its errors.
  Fix: the constraint-message formatter in the apiportal input validators - strip leading `^`/trailing `$` when rendering @pattern.
  Traces: apiportal-managed-api-refusals-without-discovery#task#5 (GetManagedApi, 2-error message), apiportal-product-api-page-update-refusals#task#6 (UpdateProductApiPage).

Cause 2 of 8: ResourceNotFoundException for a missing product carries an interpolated sentence instead of AWS's fixed `Product not found`.
  AWS: Smithy: GetProduct and DeleteProduct both model ResourceNotFoundException (httpError 404; shape doc "The requested resource does not exist, or you do not have access to it."). Recorded behavior: the message is exactly `Product not found` - the entire message is fixed text, and the product id is NOT part of it.
  Emulator: 404 with message `Product <productId> does not exist, or you do not have access to it.` - the SHAPE's documentation sentence reused as the wire message, with the request's productId interpolated.
  Why: the shape doc describes the error class, it is not the message; a client asserting on `Product not found` never matches, and the emulator's message varies per request where AWS's is constant.
  Fix: the not-found path shared by the product handlers (and the helper that builds ResourceNotFoundException from the shape doc) - emit `<Resource> not found`.
  Traces: apiportal-custom-product-lifecycle#task#6 (GetProduct; the cluster also covers apiportal-product-api-page-update-refusals#task#11, apiportal-product-managed-api-association-and-discovery-defaults#task#8, apiportal-product-request-list-and-length-limits#task#17, apiportal-product-request-member-bounds#task#17, apiportal-product-tagging-lifecycle#task#10, apiportal-rule-based-product-filter-count#task#6), apiportal-custom-product-lifecycle#task#7 (DeleteProduct).

Cause 3 of 8: CreateProduct refuses ruleFilters in CUSTOM mode with a re-worded, field-path-prefixed message.
  AWS: Smithy: CreateProduct.apiSelectionConfiguration -> ApiSelectionConfiguration.ruleFilters (RuleFilterList) is required for RULE_BASED and rejected for CUSTOM; the refusal is BadRequestException (400). Recorded behavior: the message is the single fixed sentence `ruleFilters is only allowed when apiSelectionMode is RULE_BASED` - all fixed text, no member-path prefix, no trailing period.
  Emulator: `The value of apiSelectionConfiguration.ruleFilters is not valid: ruleFilters is rejected when apiSelectionMode is CUSTOM.` - an emulator-authored `The value of <member path> is not valid: ` prefix around a differently-worded sentence naming the forbidden mode instead of the permitted one, plus a trailing period.
  Why: exact-match clients and log scrapers never match, and the human-facing text states the wrong half of the rule.
  Fix: the CreateProduct handler's apiSelectionConfiguration validation - emit AWS's sentence verbatim, not the generic field-path template.
  Traces: apiportal-custom-product-lifecycle#task#4.

Cause 4 of 8: TagResource with an empty tags map answers the generic length template instead of AWS's fixed sentence.
  AWS: Smithy: TagResource.tags -> Tags (@required, map, @length min 1 max 50). Recorded behavior: an empty map is refused 400 with the fixed message `Invalid request input, expected non-empty tags map` - the whole message is fixed text with no variable parts.
  Emulator: 400 with `1 validation error detected: Value '0 entries' at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1`.
  Why: this refusal has its own documented sentence; a client branching on it sees an unrelated constraint message instead.
  Fix: the TagResource handler's tags validation.
  Traces: apiportal-product-tagging-lifecycle#task#7.

Cause 5 of 8: UntagResource spuriously refuses more than 50 tagKeys.
  AWS: Smithy: UntagResource.tagKeys -> TagKeys, @required, httpQuery-bound, @length min 0 max 50; the operation's success is HTTP 204 with an empty body. Recorded behavior: a DELETE /tags/{resourceArn} carrying 51 tagKeys query values answers 204 with an empty body - the modeled list maximum is not enforced on this query-bound member.
  Emulator: answers 400 with body {"__type": "ValidationException", "message": "1 validation error detected: Value '51 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 50"}.
  Why: a client untagging many keys in one call gets a hard failure where AWS succeeds, and the resource keeps tags the caller believes it removed - a silent state divergence on top of the error.
  Fix: the UntagResource handler's tagKeys validation - do not enforce the list maximum on the query-bound member; answer 204 with an empty body.
  Traces: apiportal-product-request-list-and-length-limits#task#9.

Cause 6 of 8: GetProduct with a resourceOwnerAccountId that is not the caller's answers a 400 constraint error instead of 401 Unauthorized.
  AWS: Smithy: GetProduct.resourceOwnerAccountId -> AccountId, httpQuery `resourceOwnerAccountId`, @pattern ^[0-9]{12}$; GetProduct models AccessDeniedException/BadRequestException/LimitExceededException/ResourceNotFoundException - no 401 is modeled. Recorded behavior only: a GET /products/{productId}?resourceOwnerAccountId=<not the caller's 12-digit account> is answered with HTTP 401 and body message `Unauthorized` (the whole message is fixed text). Hypothesis: the resource-owner scope is authorized at the front door before member-level validation runs, so any owner id the caller is not entitled to read is refused as unauthenticated rather than validated.
  Emulator: HTTP 400, x-amzn-errortype ValidationException, message `1 validation error detected: Value '12345678901' at 'resourceOwnerAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]{12}$`.
  Why: 401 and 400 are different client contracts - a 401 tells an SDK to refresh credentials/abort, a 400 tells it the request body is wrong and must not be retried. A caller probing cross-account access sees a parameter error instead of an authorization failure.
  Fix: the GetProduct handler's request pipeline - authorize resourceOwnerAccountId ahead of member validation and answer 401 `Unauthorized`.
  Traces: apiportal-product-request-member-bounds#task#4 (cluster also covers #task#5).

Cause 7 of 8: UpdateProduct accepts a displayOrder referencing a ProductPage that does not exist, instead of refusing 404.
  AWS: Smithy: UpdateProduct.displayOrder -> DisplayOrder{overviewPageArn, productPageArns (ProductPageArnList, @length 0..40), contents}; UpdateProduct models ResourceNotFoundException (404). Recorded behavior: pointing displayOrder at a ProductPage ARN that has been deleted / never existed is refused 404 with message `ProductPage not found` - all fixed text, mirroring the `Product not found` sentence of Cause 2.
  Emulator: answers 200 and stores the dangling reference.
  Why: the client is told the update succeeded; the product's navigation then advertises a page that cannot be fetched, and the error that should have been raised at write time surfaces (if at all) as a broken read later.
  Fix: the UpdateProduct handler's displayOrder validation - resolve every overviewPageArn/productPageArns entry against stored product pages before committing, and raise ResourceNotFoundException("ProductPage not found").
  Traces: apiportal-product-page-lifecycle-and-display-order#task#8 (cluster also covers apiportal-product-request-list-and-length-limits#task#12).

Cause 8 of 8: UpdateProduct accepts a malformed ProductApiPage ARN instead of refusing 400.
  AWS: Smithy: ProductApiPageArn carries @length min 20 max 1011 and @pattern ^arn:aws[a-z\\-]*:apiportal:[a-z0-9\\-]+:[0-9]{12}:products/[a-z0-9]{10,30}/apipages/[a-z0-9]{10,30}$; UpdateProduct models BadRequestException (400). Recorded behavior: a displayOrder section whose productApiPageArns entry does not match that ARN form is refused 400 with the fixed message `ProductApiPage ARN is malformed`.
  Emulator: answers 200 and stores the malformed ARN (the subsequent GetProduct echoes it back verbatim).
  Why: the emulator lets a product reach a state AWS makes unreachable, so a client that relies on the write-time refusal only discovers the bad ARN when something downstream tries to dereference it.
  Fix: the UpdateProduct handler's displayOrder.contents[].productApiPageArns validation - enforce the ARN pattern/length and raise BadRequestException("ProductApiPage ARN is malformed").
  Traces: apiportal-product-section-api-page-arn-length#task#5.

Related but NOT covering: open issue 20261216T191929Z-apiportal-5-net-new-causes-product-validation-and.md reports Causes 2 and 3 from the BEHAVIORAL corpus; it carries no fixture/step replay key, so these wire steps are not gated by it. Causes 1 and 4-8 are not mentioned there at all. Every refusal above additionally carries the unmodeled `ValidationException` error code filed separately as the apiportal validation-refusal issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 185 steps, 43 passed, score 23.2%).

Cause 1 - apiportal-managed-api-refusals-without-discovery#task#5 (GetManagedApi, 400->400):
  expected: "2 validation errors detected: Value 'Short' at 'managedApiId' failed to satisfy constraint: Member must have length greater than or equal to 10; Value 'Short' at 'managedApiId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]+"
  actual:   same, but the second clause reads "... pattern: ^[a-z0-9]+$"
  apiportal-product-api-page-update-refusals#task#6 (UpdateProductApiPage): expected "... Value 'PageIdUpper01' at 'productApiPageId' ... pattern: [a-z0-9]+"; actual "... pattern: ^[a-z0-9]+$".

Cause 2 - apiportal-custom-product-lifecycle#task#6 (GetProduct, 404->404):
  expected $.message: 'Product not found'
  actual   $.message: 'Product p000000001 does not exist, or you do not have access to it.'  (the id shown is the fixture's generated product id; it fills a slot AWS's message does not have)
  apiportal-custom-product-lifecycle#task#7 (DeleteProduct, 404->404): identical expected/actual pair.

Cause 3 - apiportal-custom-product-lifecycle#task#4 (CreateProduct, 400->400):
  expected: 'ruleFilters is only allowed when apiSelectionMode is RULE_BASED'
  actual:   'The value of apiSelectionConfiguration.ruleFilters is not valid: ruleFilters is rejected when apiSelectionMode is CUSTOM.'

Cause 4 - apiportal-product-tagging-lifecycle#task#7 (TagResource, 400->400):
  expected: 'Invalid request input, expected non-empty tags map'
  actual:   "1 validation error detected: Value '0 entries' at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1"

Cause 5 - apiportal-product-request-list-and-length-limits#task#9 (UntagResource):
  expected: status 204, body {}
  actual:   status 400, body {'__type': 'ValidationException', 'message': "1 validation error detected: Value '51 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 50"}

Cause 6 - apiportal-product-request-member-bounds#task#4 (GetProduct):
  expected: status 401, $.message 'Unauthorized'
  actual:   status 400, $.message "1 validation error detected: Value '12345678901' at 'resourceOwnerAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]{12}$", x-amzn-errortype 'ValidationException'

Cause 7 - apiportal-product-page-lifecycle-and-display-order#task#8 (UpdateProduct):
  expected: status 404, $.message 'ProductPage not found'
  actual:   status 200, no message

Cause 8 - apiportal-product-section-api-page-arn-length#task#5 (UpdateProduct):
  expected: status 400, $.message 'ProductApiPage ARN is malformed'
  actual:   status 200, no message

Model evidence: com.amazonaws.apiportal GetProduct/UpdateProduct/DeleteProduct errors = AccessDeniedException 403, BadRequestException 400, LimitExceededException 429, ResourceNotFoundException 404; UntagResource http = {DELETE /tags/{resourceArn}, code 204}, tagKeys @length min 0 max 50 httpQuery; ProductApiPageArn @pattern ^arn:aws[a-z\\-]*:apiportal:...:products/[a-z0-9]{10,30}/apipages/[a-z0-9]{10,30}$.

## Steps to Reproduce
Against the emulator's apiportal endpoint:

Cause 1: GET /managedapis/Short -> read $.message and note the trailing pattern is printed with ^...$ anchors. Same for PATCH /products/{productId}/apipages/PageIdUpper01.
Cause 2: CreateProduct, DeleteProduct, then GetProduct(productId=<that id>) and DeleteProduct(productId=<that id>) -> 404 message.
Cause 3: CreateProduct(apiSelectionConfiguration={apiSelectionMode:'CUSTOM', ruleFilters:[{...}]}) -> 400 message.
Cause 4: POST /tags/{productArn} with tags={} -> 400 message.
Cause 5: DELETE /tags/{productArn}?tagKeys=k0&...&tagKeys=k50 (51 values) -> expect 204 empty, observe 400.
Cause 6: GET /products/{productId}?resourceOwnerAccountId=12345678901 -> expect 401 'Unauthorized', observe 400 ValidationException.
Cause 7: CreateProduct, CreateProductPage, DeleteProductPage, then UpdateProduct(displayOrder={productPageArns:[<the deleted page ARN>]}) -> expect 404 'ProductPage not found', observe 200.
Cause 8: CreateProduct, then UpdateProduct(displayOrder={contents:[{productApiPageArns:['arn:awsxxxx...:apiportal:x:000000000000:products/<id>/apipages/<id>']}]}) with an ARN that violates the ProductApiPageArn pattern/length -> expect 400 'ProductApiPage ARN is malformed', observe 200.

Or replay the fixtures named in Issue-Trace / trace_ids.
