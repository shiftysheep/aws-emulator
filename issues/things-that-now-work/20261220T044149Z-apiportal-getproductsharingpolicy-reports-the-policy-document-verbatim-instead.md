Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal.sharing-policy-document-size-limit-rejected
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal.sharing-policy-document-size-limit-rejected|run#29|AssertionError|assert doc == compact, (
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 9a4dd23b1b9bd9c1e331f8884fc8e29944678736

# apiportal GetProductSharingPolicy reports the policy document verbatim instead of the canonical compact JSON form AWS stores

> _Note: this issue was identified against the code base at commit `9a4dd23b1b9bd9c1e331f8884fc8e29944678736`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductSharingPolicy

## Description
One net-new cause on the product sharing-policy sub-resource (PUT/GET /products/{productId}/sharingpolicy).

Cause 1 of 1: a sharing-policy document that is accepted is stored and read back byte-for-byte as submitted, including insignificant JSON whitespace, instead of in the canonical compact JSON form AWS reports.
AWS: recorded behavior only. Smithy (services/service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/com-amazonaws-apiportal-apiportalcontrolservice.json) models PutProductSharingPolicy.policyDocument -> PolicyDocument as a required string with @length min 1 max 307200, and GetProductSharingPolicy output policyDocument likewise required @length 1..307200; the model says nothing about the document's contents. The recorded behavior is that the service parses the submitted IAM policy and reports it back in canonical compact JSON — no insignificant whitespace between tokens, i.e. the equivalent of re-emitting the parsed document with ',' and ':' separators and no spaces — while preserving the document's own values (Version, Effect, Principal, Action, Resource) exactly as the request supplied them, including rendering a single-valued Action as a scalar string. The length constraint applies to the document as SUBMITTED (a document of exactly 307200 characters, padding included, is accepted; 307201 is refused with BadRequestException and the length-constraint message), while the document REPORTED on the read is the shorter canonical form.
Emulator: PutProductSharingPolicy accepts the 307200-character document (correctly), but GetProductSharingPolicy then reports a 307200-character policyDocument — the submitted text with its run of padding spaces still inside the JSON object — instead of the 216-character compact form of that same policy. Every other assertion in the check passed: the over-limit refusal, the empty-document refusal, and the ResourceNotFoundException/'Sharing policy does not exist' read before any policy exists.
Why: a client that reads the policy back and compares it to a canonical rendering (drift detection, idempotent re-apply, config management, policy diffing) sees a document that is not equal to what real AWS reports, and a client that re-PUTs what it read back re-submits a document padded to the service limit, which on real AWS is at or over the 307200-character cap once any edit adds a character. Clients also cannot rely on the reported document being parse-stable/normalized.
Fix: the PutProductSharingPolicy handler's normalization of the submitted document (or the GetProductSharingPolicy read path that renders the stored record) in the apiportal service crate — the accepted document must be parsed and stored/reported in canonical compact JSON while preserving the request's own values and the scalar form of a single-valued Action. Related open issue 20261220T033618Z-apiportal-getproductsharingpolicy-read-back-diverges-re-serialized-policy.md covers the Action-widening, missing empty tags map, and stale-200-after-removal divergences of the same read; it does NOT cover whitespace canonicalization of the stored document and does not assert the reported document's length, so this cause is not covered by it.
Traces: behavioral check apiportal.sharing-policy-document-size-limit-rejected.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator.

[mismatch] apiportal.sharing-policy-document-size-limit-rejected:
  AssertionError: the stored policy is 307200 characters, not the 216-character compact form of the 307200 put: '{"Version": "2012-10-17", "Statement": [{"Effect": "Allow", "Principal": {"AWS": "arn:aws:iam::<account>:root"}, "Action": "apiportal:GetProduct", "Resource": "arn:aws:apiportal:us-west-2:<account>:products/p000000001"}]<306973 spaces>}'

Expected: GetProductSharingPolicy reports the canonical compact JSON of the submitted policy (no insignificant whitespace; same Version/Effect/Principal/Action/Resource values; single-valued Action as a scalar string).
Actual: GetProductSharingPolicy reports the submitted text verbatim, padding spaces included (307200 characters here).

The account id, region, product id and the exact amount of padding are per-run values filling the template; the requirement is that the reported document is the canonical compact rendering of the stored policy, not the submitted byte string.

The same check's earlier assertions PASSED and are therefore not part of this issue: BadRequestException + "1 validation error detected: Value '<document>' at 'policyDocument' failed to satisfy constraint: Member must have length less than or equal to 307200" for 307201 characters; BadRequestException + "1 validation error detected: Value '' at 'policyDocument' failed to satisfy constraint: Member must have length greater than or equal to 1" for an empty document; ResourceNotFoundException + "Sharing policy does not exist" for the read before any policy exists.

Model evidence (smithy_query): PutProductSharingPolicy PUT /products/{productId}/sharingpolicy, success 200, input { productId (httpLabel, required, @length 10..30, ^[a-z0-9]+$), policyDocument (required, @length 1..307200), tags }; GetProductSharingPolicy GET /products/{productId}/sharingpolicy, success 200, output { productId (required), policyDocument (required, @length 1..307200), tags }; errors AccessDeniedException 403, BadRequestException 400, LimitExceededException 429, ResourceNotFoundException 404.

## Steps to Reproduce
1. Boot the apiportal emulator from this checkout.
2. CreateProduct to obtain a productId.
3. Build a valid single-statement IAM policy granting apiportal:GetProduct on the product ARN, then pad it with insignificant JSON whitespace inside the object to exactly 307200 characters.
4. PutProductSharingPolicy(productId=<id>, policyDocument=<padded document>) — accepted (200), as expected.
5. GetProductSharingPolicy(productId=<id>): the returned policyDocument is 307200 characters (the padded submission) instead of the canonical compact JSON of the same policy.
6. Confirm the fix by re-replaying behavioral check apiportal.sharing-policy-document-size-limit-rejected.
