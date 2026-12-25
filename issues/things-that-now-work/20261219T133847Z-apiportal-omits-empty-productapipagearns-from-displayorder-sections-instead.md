Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-product-request-list-and-length-limits
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-product-request-list-and-length-limits apiportal-product-section-api-page-arn-length
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|UpdateProduct|2xx->2xx|$.displayOrder.contents[*].productApiPageArns
Issue-Key: apiportal|GetProduct|2xx->2xx|$.displayOrder.contents[*].productApiPageArns
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 850f5483f5495942be8694c92a2bf6e18913ba4f

# apiportal omits empty productApiPageArns from displayOrder sections instead of serializing an empty list

> _Note: this issue was identified against the code base at commit `850f5483f5495942be8694c92a2bf6e18913ba4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProduct

## Description
The apiportal product serializer drops a displayOrder section's `productApiPageArns` member from the response body whenever the list is empty, instead of emitting `[]`. 2 causes (the two operations that serialize a Product), 2 divergence clusters covering 5 steps across 2 fixtures. Both operations DO answer and both clusters are reported with an EMPTY owned_by and no stub_path, so no open issue carries their replay key.

Cause 1 of 2: UpdateProduct's 200 response omits `displayOrder.contents[*].productApiPageArns` when the section holds no API pages.
  AWS: Smithy: UpdateProduct (PATCH /products/{productId}, success code 200) returns `displayOrder` -> com.amazonaws.apiportal#DisplayOrder{overviewPageArn, productPageArns, contents}; `contents` -> Contents, a list of `Section` with @length min 0 max 100; a section's API pages are ProductApiPageArnList, a list with @length min 0 max 1000 - so an EMPTY list is a valid, in-range value of the member, not an absent member. Recorded behavior: a section created with no API pages comes back as `"productApiPageArns": []` - the member is present and empty.
  Emulator: the member is absent from the serialized section entirely (JSON key missing; the replay reports `expected [], got None`). The HTTP status (200) and every other member of the response are correct.
  Why: in AWS's JSON protocols an absent member and an empty list are different values. A typed SDK deserializes the absent member to null/None rather than an empty collection, so a client that iterates `section.productApiPageArns` without a null guard raises instead of looping zero times, and code that round-trips a GetProduct result back into UpdateProduct loses the member. A client cannot distinguish "section has no API pages" from "server did not report this member".
  Fix: the apiportal Product/DisplayOrder serializer (the Section member of the UpdateProduct response) - serialize an empty ProductApiPageArnList as `[]` rather than skipping the key; the omit-if-empty rule must not be applied to this list member.
  Traces: apiportal-product-request-list-and-length-limits#task#14 (cluster also covers apiportal-product-section-api-page-arn-length#task#2).

Cause 2 of 2: GetProduct's 200 response omits the same member, on the read path.
  AWS: Smithy: GetProduct (GET /products/{productId}, success code 200) returns `displayOrder` as a @required member of type DisplayOrder, with the same Contents/Section/ProductApiPageArnList shapes. Recorded behavior: reading back a product whose section has no API pages yields `"productApiPageArns": []`.
  Emulator: the key is absent from each section of the read response, the same way it is absent from the write response - so the divergence is observable both immediately after the write and on any later read.
  Why: same as Cause 1, on the path clients actually poll; because the read agrees with the write, a client has no way to recover the member, and a read-modify-write of displayOrder silently drops section contents.
  Fix: same serializer/state path as Cause 1 - whether the empty list is lost in the stored Product state or only when encoding the response, the fix must make GetProduct and UpdateProduct both emit `[]`.
  Traces: apiportal-product-request-list-and-length-limits#task#15 (cluster also covers apiportal-product-section-api-page-arn-length#task#3 and #task#7).

No error code or message is involved in either cause: both are 200 responses whose body shape diverges.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator up; 185 steps, 69 passed, score 37.3%). Both clusters: verdict mismatch, expected_status 200, actual_status 200, owned_by empty, stub_path empty.

Cause 1 - apiportal-product-request-list-and-length-limits#task#14, UpdateProduct, 200 -> 200:
  detail: $.displayOrder.contents[0].productApiPageArns: missing (expected [], got None)
  affected_count 2: also apiportal-product-section-api-page-arn-length#task#2.

Cause 2 - apiportal-product-request-list-and-length-limits#task#15, GetProduct, 200 -> 200:
  detail: $.displayOrder.contents[0].productApiPageArns: missing (expected [], got None)
  affected_count 3: also apiportal-product-section-api-page-arn-length#task#3 and apiportal-product-section-api-page-arn-length#task#7.

The index `contents[0]` is just the first section of the recorded request; the requirement is per-section and independent of position or of how many sections the request carried.

Model evidence (services/service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/com-amazonaws-apiportal-apiportalcontrolservice.json):
  UpdateProduct http {PATCH /products/{productId}, code 200}, output member displayOrder -> DisplayOrder.
  GetProduct    http {GET /products/{productId}, code 200}, output member displayOrder -> DisplayOrder, @required.
  com.amazonaws.apiportal#DisplayOrder: structure {overviewPageArn: ProductPageArn, productPageArns: ProductPageArnList @length 0..40, contents: Contents @length 0..100}.
  com.amazonaws.apiportal#Contents: list of Section, @length min 0 max 100.
  com.amazonaws.apiportal#ProductApiPageArnList: list of ProductApiPageArn, @length min 0 max 1000 - min 0 makes the empty list a legal value of the member.

## Steps to Reproduce
Against the emulator's apiportal endpoint:

1. CreateProduct to obtain a productId.
2. Cause 1: PATCH /products/{productId} with displayOrder = {"contents": [{"productApiPageArns": []}]} (a section carrying no API-page ARNs). Inspect the 200 response body: expect `displayOrder.contents[0].productApiPageArns` to be present and equal to `[]`; observe the key absent from the section object.
3. Cause 2: GET /products/{productId}. Inspect the 200 response body at the same path: expect `[]`; observe the key absent.

Or replay fixture apiportal-product-request-list-and-length-limits, steps task#14 and task#15 (and apiportal-product-section-api-page-arn-length, steps task#2, task#3, task#7).
