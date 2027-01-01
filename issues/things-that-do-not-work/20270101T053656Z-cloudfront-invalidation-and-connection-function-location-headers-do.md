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
Issue-Commit: 0e18530f820458aa691d2c801577df72218241f5

# CloudFront invalidation and connection-function Location headers do not identify the created resource

> _Note: this issue was identified against the code base at commit `0e18530f820458aa691d2c801577df72218241f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Three causes, one shared fault: the Location URI the CloudFront emulator returns on a 201 create does not identify the resource it just created. Two components of the URI diverge at once - the authority is the emulator's bare IP-literal-with-port instead of a service endpoint a client can resolve, and the final path segment (the new resource's id) is not the id the same request produces on AWS, even though OTHER identifiers in the same URI (the distribution id, the distribution-tenant id) do match the recording byte for byte.

This is adjacent to, but not covered by, the open issues 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md (which carries the CreateResponseHeadersPolicy Location key and the Distribution.DomainName keys) and 20261109T120741Z-cloudfront-create-responses-announce-a-location-uri-on.md (which its own body states covers the Location of ten OTHER create operations). None of them carries the three replay keys below, and the replay marks these three clusters as unowned (no stub_path, no owned_by).

Cause 1 of 3: CreateInvalidation's Location does not name the created invalidation.
AWS: 201 with 'Location: <service endpoint>/2020-05-31/distribution/<distribution id>/invalidation/<invalidation id>', where the authority is the CloudFront service endpoint host and the last segment is THAT invalidation's id in CloudFront's invalidation-id form (Smithy: CreateInvalidation output member Location bound to the 'Location' httpHeader, http {method POST, uri /2020-05-31/distribution/{DistributionId}/invalidation, code 201}; Invalidation.Id is required, 'The identifier for the invalidation request. For example: IDFDVBD632BHDS5'). The fixed text of the URI is the '/2020-05-31/distribution/.../invalidation/' path template; its variable parts are the endpoint authority, the distribution id taken from the request label, and the minted invalidation id.
Emulator: returns 'https://127.0.0.1:<port>/2020-05-31/distribution/<distribution id>/invalidation/<other id>' and the step diverges with verdict resource_not_identified on $headers.location. The distribution id segment matches the recording exactly, so the emulator's id derivation IS reproducible for distributions; only the invalidation-id segment fails to reproduce, and the authority is an address:port rather than an endpoint host name. Hypothesis: invalidation ids are minted from a non-reproducible source rather than derived from the request (the InvalidationBatch CallerReference) the way distribution ids are.
Why: a client that follows Location to GetInvalidation, or that parses the last segment to poll the invalidation it just submitted, addresses a host it cannot resolve and an id that is not the invalidation's own; the create-then-poll workflow breaks.
Fix: CreateInvalidation's response construction (Location derivation) plus the invalidation-id derivation in cloudfront state.
Traces: cfdeep-invalidation-pagination-walk#task#2 (12 affected steps in the cluster, incl. cloudfront-invalidation-lifecycle#task#2 and cloudfront-icc-reference-invalidation-settles-completed#task#2).

Cause 2 of 3: CreateConnectionFunction's Location carries the same fault.
AWS: 201 with 'Location: <service endpoint>/2020-05-31/connection-function/<connection function ARN>' (Smithy: CreateConnectionFunction output member Location bound to 'Location', http {POST, /2020-05-31/connection-function, 201}; ConnectionFunctionSummary.Id is required with @length 1..64 and ConnectionFunctionArn is required).
Emulator: 'https://127.0.0.1:<port>/2020-05-31/connection-function/arn:aws:cloudfront::<account>:connection-function/<id>' - verdict resource_not_identified on $headers.location. The ARN prefix and account segment reproduce; the trailing function-id component of the ARN does not, and the authority is again the IP:port.
Why/Fix: as cause 1, on CreateConnectionFunction's response construction and the connection-function id derivation.
Traces: cloudfront-connection-function-publish-lifecycle#task#1.

Cause 3 of 3: CreateInvalidationForDistributionTenant's Location carries the same fault.
AWS: 201 with 'Location: <service endpoint>/2020-05-31/distribution-tenant/<tenant id>/invalidation/<invalidation id>' (Smithy: CreateInvalidationForDistributionTenant output member Location bound to 'Location', http {POST, /2020-05-31/distribution-tenant/{Id}/invalidation, 201}).
Emulator: the tenant id segment reproduces exactly while the invalidation-id segment does not, and the authority is the emulator's IP:port - verdict resource_not_identified on $headers.location. Taken with cause 1, this shows the fault lives in the shared invalidation-id derivation, not in one operation's handler.
Why/Fix: as cause 1, on CreateInvalidationForDistributionTenant's response construction and the shared invalidation-id derivation.
Traces: cloudfront-distribution-tenant-create-and-invalidate#task#5.

The concrete hosts, ports and ids quoted below are per-run values and are not themselves requirements; the requirements are the URI's form (a resolvable service endpoint authority plus the created resource's own id as the final segment) and the reproducibility of the id from the request.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200 and the data listener accepts; 1942 steps, 1884 passed, score 97.0%). Three unowned mismatch clusters (stub_path empty, owned_by empty on all three):
1. CreateInvalidation 201->201 - cfdeep-invalidation-pagination-walk#task#2: $headers.location resource_not_identified, expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/E2HY3QXW041WC1/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got 'https://127.0.0.1:45179/2020-05-31/distribution/E2HY3QXW041WC1/invalidation/IW3A1YR53R15WGCSRI0QSJ80RH'. Note the distribution id E2HY3QXW041WC1 is IDENTICAL on both sides; only the authority and the invalidation-id segment differ. affected_count=12: cfdeep-invalidation-pagination-walk#task#2, cfdeep-invalidation-pagination-walk#task#3, cloudfront-distribution-create-invalidate-monitor-webacl#task#3, cloudfront-icc-caller-reference-retry-and-conflict#task#2, cloudfront-icc-distribution-identifier-mistakes#task#5, cloudfront-icc-path-format-mistakes#task#5, cloudfront-icc-per-object-batch-too-large#task#3, cloudfront-icc-readback-identifier-and-paging-mistakes#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2, cloudfront-icc-sdk-batch-construction-mistakes#task#6, cloudfront-invalidation-create-get-list#task#2, cloudfront-invalidation-lifecycle#task#2.
2. CreateConnectionFunction 201->201 - cloudfront-connection-function-publish-lifecycle#task#1: $headers.location resource_not_identified, expected 'https://cloudfront.amazonaws.com/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR', got 'https://127.0.0.1:41907/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_StQywS0bB7XnifeV85WDUcQk1Jr'.
3. CreateInvalidationForDistributionTenant 201->201 - cloudfront-distribution-tenant-create-and-invalidate#task#5: $headers.location resource_not_identified, expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/dt_55aBcLa65kc01Wpio4wn4ardtlS/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got 'https://127.0.0.1:40383/2020-05-31/distribution-tenant/dt_55aBcLa65kc01Wpio4wn4ardtlS/invalidation/I1JWTU8Q7NOQW22AGQ5OP1NNR8'. The tenant id dt_55aBcLa65kc01Wpio4wn4ardtlS matches byte for byte; the invalidation id does not.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cfdeep-invalidation-pagination-walk, step task#2 - POST /2020-05-31/distribution/{DistributionId}/invalidation and read the Location response header. Its authority is the emulator's IP:port rather than a resolvable service endpoint, and its final segment is not the invalidation id the same request reproduces, while the distribution id in the same URI does reproduce.
3. cloudfront-connection-function-publish-lifecycle#task#1 - POST /2020-05-31/connection-function and read Location: same authority fault, and the trailing id inside the connection-function ARN does not reproduce.
4. cloudfront-distribution-tenant-create-and-invalidate#task#5 - POST /2020-05-31/distribution-tenant/{Id}/invalidation and read Location: the tenant id reproduces, the invalidation id does not.
5. Compare the Location's final segment with the Invalidation.Id / ConnectionFunctionSummary.Id in the same response body, and with the recorded value, to confirm the id derivation rather than only the authority.
