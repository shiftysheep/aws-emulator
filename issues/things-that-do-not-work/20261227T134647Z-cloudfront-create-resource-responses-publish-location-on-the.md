Issue-Source: trace-sweep-divergence
Issue-Trace: cfdeep-invalidation-pagination-walk
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfdeep-invalidation-pagination-walk cloudfront-distribution-create-invalidate-monitor-webacl cloudfront-icc-caller-reference-retry-and-conflict cloudfront-icc-distribution-identifier-mistakes cloudfront-icc-path-format-mistakes cloudfront-icc-per-object-batch-too-large cloudfront-icc-readback-identifier-and-paging-mistakes cloudfront-icc-reference-invalidation-settles-completed cloudfront-icc-sdk-batch-construction-mistakes cloudfront-invalidation-create-get-list cloudfront-invalidation-lifecycle cloudfront-connection-function-publish-lifecycle cloudfront-distribution-tenant-create-and-invalidate
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateInvalidation|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateConnectionFunction|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateInvalidationForDistributionTenant|2xx->2xx|$headers.location
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# CloudFront create-resource responses publish Location on the emulator's own listener authority

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Three CloudFront create operations return a 201 whose `Location` response header is an absolute URL rooted at the emulator's own data listener instead of the CloudFront service endpoint, and whose trailing identifier segment the replay comparator could not resolve to the resource the same response describes (verdict `resource_not_identified`). The generated resource id itself differs per run and is NOT the requirement here; the authority is, and so is the identity between the Location's last path segment and the Id in the response body.

Cause 1 of 3: CreateInvalidation (POST /2020-05-31/distribution/{DistributionId}/invalidation, 201).
AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31): CreateInvalidationResult binds `Location` as an httpHeader member alongside the `Invalidation` httpPayload, whose `Id` is required ("The identifier for the invalidation request. For example: IDFDVBD632BHDS5"). Recorded behavior: AWS answers `Location: https://cloudfront.amazonaws.com/2020-05-31/distribution/<distribution-id>/invalidation/<invalidation-id>` — the fixed parts are the scheme+authority `https://cloudfront.amazonaws.com`, the API-version prefix `/2020-05-31`, and the resource path segments `distribution` / `invalidation`; the variable parts are the distribution id taken from the request URI and the invalidation id, which is the `Invalidation.Id` of this very response.
Emulator: the authority is the emulator's own loopback data listener, e.g. `https://127.0.0.1:<listener-port>/2020-05-31/distribution/<distribution-id>/invalidation/<id>`. The distribution id segment is correct; the authority is the inbound request's Host.

Cause 2 of 3: CreateConnectionFunction (POST /2020-05-31/connection-function, 201).
AWS: Smithy: CreateConnectionFunctionResult binds `Location` and `ETag` as httpHeader members. Recorded behavior: `Location: https://cloudfront.amazonaws.com/2020-05-31/connection-function/<connection-function-arn>` — fixed authority and `/2020-05-31/connection-function/` prefix, with the created function's ARN as the variable part.
Emulator: `https://127.0.0.1:<listener-port>/2020-05-31/connection-function/<arn>` — same path, emulator authority.

Cause 3 of 3: CreateInvalidationForDistributionTenant (201).
AWS: recorded behavior only — `Location: https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/<tenant-id>/invalidation/<invalidation-id>`, again with the service authority fixed and the tenant/invalidation ids as the variable parts.
Emulator: `https://127.0.0.1:<listener-port>/2020-05-31/distribution-tenant/<tenant-id>/invalidation/<id>`.

Why: a client that follows or stores the `Location` of a created CloudFront resource (the SDKs surface it verbatim; tooling frequently parses the resource id out of its last segment, and CLI/HTTP clients may dereference it) receives a URL naming the emulator's private loopback address, which is not an address any caller outside the emulator host can use and is not the service endpoint the request was signed for. Hypothesis: because the comparator reports `resource_not_identified` rather than a plain value mismatch, the identifier segment may also not correspond to the `Id` the same body returns — if so, a client resolving the resource by following Location gets a 404 for a resource that was just created.

Fix: the Location-header construction shared by the CloudFront create handlers (and their REST-XML response serialization) — it must emit the service endpoint authority for cloudfront (`https://cloudfront.amazonaws.com`) plus the created resource's canonical path, with the final segment equal to the identifier carried in the same response body, instead of echoing the inbound Host/port. Note the open issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md covers the generated-identifier/published-domain-name family and owns the CreateResponseHeadersPolicy Location cluster, but it does not carry these three replay keys.

Traces: cfdeep-invalidation-pagination-walk#task#2 (CreateInvalidation; 12 affected steps across 12 fixtures), cloudfront-connection-function-publish-lifecycle#task#1 (CreateConnectionFunction), cloudfront-distribution-tenant-create-and-invalidate#task#5 (CreateInvalidationForDistributionTenant).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (score 97.2%, 19 divergence clusters):

1) CreateInvalidation, cfdeep-invalidation-pagination-walk#task#2, status 201 vs 201, verdict mismatch/resource_not_identified:
   $headers.location: expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/ESB6DV5KYV9783/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE'
                      got      'https://127.0.0.1:42531/2020-05-31/distribution/ESB6DV5KYV9783/invalidation/IV4Y4QDSTWXXLJEGQJHZOS11PR'
   affected_count 12: cfdeep-invalidation-pagination-walk#task#2, #task#3, cloudfront-distribution-create-invalidate-monitor-webacl#task#3, cloudfront-icc-caller-reference-retry-and-conflict#task#2, cloudfront-icc-distribution-identifier-mistakes#task#5, cloudfront-icc-path-format-mistakes#task#5, cloudfront-icc-per-object-batch-too-large#task#3, cloudfront-icc-readback-identifier-and-paging-mistakes#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2, cloudfront-icc-sdk-batch-construction-mistakes#task#6, cloudfront-invalidation-create-get-list#task#2, cloudfront-invalidation-lifecycle#task#2

2) CreateConnectionFunction, cloudfront-connection-function-publish-lifecycle#task#1, status 201 vs 201:
   $headers.location: expected 'https://cloudfront.amazonaws.com/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR'
                      got      'https://127.0.0.1:43379/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_csGEgdBV9zAeHAs6yepo2DMB1gM'

3) CreateInvalidationForDistributionTenant, cloudfront-distribution-tenant-create-and-invalidate#task#5, status 201 vs 201:
   $headers.location: expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/dt_BIjUWBJGFPqTFmDbmR512bbgWii/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8'
                      got      'https://127.0.0.1:44973/2020-05-31/distribution-tenant/dt_BIjUWBJGFPqTFmDbmR512bbgWii/invalidation/IDDRK1YUA44E0Z7QU84ZVHB5UM'

In every case the status (201), the body and the path prefix agree; the authority is the emulator's listener and the final identifier segment is not resolved to the created resource.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI cloudfront client at it.
2. CreateDistribution (or reuse one), then CreateInvalidation(DistributionId=<id>, InvalidationBatch={Paths:{Quantity:1,Items:['/*']}, CallerReference:<ref>}).
3. Inspect the raw 201 response headers: `Location` is `https://127.0.0.1:<listener-port>/2020-05-31/distribution/<id>/invalidation/<invalidation-id>`; AWS returns `https://cloudfront.amazonaws.com/2020-05-31/distribution/<id>/invalidation/<Invalidation.Id>`. Compare the final segment with `Invalidation.Id` in the body.
4. CreateConnectionFunction(Name=<name>, ConnectionFunctionConfig={...}, ConnectionFunctionCode=<blob>) -> same defect on `Location` under /2020-05-31/connection-function/<arn>.
5. CreateDistributionTenant then CreateInvalidationForDistributionTenant(Id=<tenant-id>, InvalidationBatch={...}) -> same defect under /2020-05-31/distribution-tenant/<tenant-id>/invalidation/<id>.
6. Or replay fixtures cfdeep-invalidation-pagination-walk (task#2), cloudfront-connection-function-publish-lifecycle (task#1), cloudfront-distribution-tenant-create-and-invalidate (task#5).
