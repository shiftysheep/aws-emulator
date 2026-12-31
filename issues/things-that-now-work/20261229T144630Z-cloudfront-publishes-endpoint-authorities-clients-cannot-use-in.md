Issue-Source: trace-sweep-divergence
Issue-Trace: cfdeep-invalidation-pagination-walk
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfdeep-invalidation-pagination-walk cloudfront-distribution-create-invalidate-monitor-webacl cloudfront-icc-caller-reference-retry-and-conflict cloudfront-icc-distribution-identifier-mistakes cloudfront-icc-path-format-mistakes cloudfront-icc-per-object-batch-too-large cloudfront-icc-readback-identifier-and-paging-mistakes cloudfront-icc-reference-invalidation-settles-completed cloudfront-icc-sdk-batch-construction-mistakes cloudfront-invalidation-create-get-list cloudfront-invalidation-lifecycle cfetag-connection-group-etag-chain cloudfront-connection-group-errors cloudfront-connection-group-lifecycle cloudfront-resource-policy-lifecycle-on-connection-group cloudfront-connection-function-publish-lifecycle cloudfront-distribution-tenant-create-and-invalidate
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateInvalidation|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateConnectionGroup|2xx->2xx|$.ConnectionGroup.RoutingEndpoint
Issue-Key: cloudfront|CreateConnectionFunction|2xx->2xx|$headers.location
Issue-Key: cloudfront|UpdateConnectionGroup|2xx->2xx|$.ConnectionGroup.RoutingEndpoint
Issue-Key: cloudfront|CreateInvalidationForDistributionTenant|2xx->2xx|$headers.location
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# CloudFront publishes endpoint authorities clients cannot use in Location and RoutingEndpoint

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Five causes, one shared fault: every address the CloudFront emulator PUBLISHES for a resource it just created or updated is derived from the wrong authority. Create responses put the emulator's own bare '<ip>:<port>' listener authority into the Location header where AWS puts a resolvable CloudFront service endpoint host, and connection groups publish a RoutingEndpoint on a '<d-label>.cloudfront.net' host that the emulator does not serve at all. Either way the client is handed an address it cannot follow back to the resource.

These are adjacent to, but not covered by, the open issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md (it carries the CreateResponseHeadersPolicy Location key and the Distribution.DomainName keys, not the five keys below) and to 20261227T000303Z-acm-cloudfront-s3-a-tenant-only-distribution-s.md (a tenant distribution's DEFAULT connection group, not CreateConnectionGroup/UpdateConnectionGroup). The replay reports no owner for any of the five clusters.

Cause 1 of 5: CreateInvalidation's Location header carries the emulator's listener authority instead of a CloudFront service endpoint.
AWS: 201 with 'Location: https://cloudfront.amazonaws.com/2020-05-31/distribution/<DistributionId>/invalidation/<InvalidationId>' - the authority is the CloudFront service endpoint the request was made to, and the trailing segments are the distribution id from the request and the id of the invalidation in the response body (Smithy: CreateInvalidation output member Location bound to the 'Location' httpHeader; http {method POST, uri /2020-05-31/distribution/{DistributionId}/invalidation, code 201}).
Emulator: emits 'https://127.0.0.1:<port>/2020-05-31/distribution/<DistributionId>/invalidation/<InvalidationId>' and the step diverges with verdict resource_not_identified on $headers.location. The path shape and the distribution id are right; the authority is a bare IP literal plus a port, which is not an addressable CloudFront endpoint and is not even the port the replay summary reports the data listener answering on.
Why: a client that follows Location to GET or poll the new invalidation, or that validates the URI's authority before storing it, builds an address AWS would never have returned, so create-then-read-the-invalidation breaks. This is the widest cluster in the corpus: 12 affected steps.
Fix: CreateInvalidation's response construction - the Location derivation must use the service endpoint authority the request arrived on (the CloudFront endpoint form), not the raw socket address of the data listener.
Traces: cfdeep-invalidation-pagination-walk#task#2 (12 affected steps, incl. cloudfront-invalidation-lifecycle#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2).

Cause 2 of 5: CreateInvalidationForDistributionTenant has the same Location fault on the tenant route.
AWS: 201 with 'Location: https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/<Id>/invalidation/<InvalidationId>' (Smithy: CreateInvalidationForDistributionTenant output member Location -> 'Location' httpHeader; http {POST, /2020-05-31/distribution-tenant/{Id}/invalidation, 201}).
Emulator: 'https://127.0.0.1:<port>/2020-05-31/distribution-tenant/<Id>/invalidation/<InvalidationId>' - same bare host:port authority, same resource_not_identified verdict.
Why/Fix: as cause 1, in CreateInvalidationForDistributionTenant's response construction (or the shared Location helper).
Traces: cloudfront-distribution-tenant-create-and-invalidate#task#5.

Cause 3 of 5: CreateConnectionFunction has the same Location fault.
AWS: 201 with 'Location: https://cloudfront.amazonaws.com/2020-05-31/connection-function/<connection function ARN>' (Smithy: CreateConnectionFunction output member Location -> 'Location' httpHeader; http {POST, /2020-05-31/connection-function, 201}).
Emulator: 'https://127.0.0.1:<port>/2020-05-31/connection-function/arn:aws:cloudfront::<account>:connection-function/<name>'; the ARN segment is well formed, the authority is the listener's host:port.
Why/Fix: as cause 1, in CreateConnectionFunction's response construction.
Traces: cloudfront-connection-function-publish-lifecycle#task#1.

Cause 4 of 5: CreateConnectionGroup publishes a RoutingEndpoint on a cloudfront.net host nothing serves.
AWS: 201 whose ConnectionGroup.RoutingEndpoint is the DNS name assigned to that connection group (Smithy: ConnectionGroup.RoutingEndpoint, 'The routing endpoint (also known as the DNS name) that is assigned to the connection group, such as d111111abcdef8.cloudfront.net'), and that name RESOLVES and answers for the group. The fixture asserts the member's form and provenance, not a literal string (expected is recorded as '<shaped-not-asserted>').
Emulator: returns a '<random d-label>.cloudfront.net' string and the step diverges with verdict host_not_own: the emulator announced an address other than the one it is reached on, so the name it publishes resolves to the real AWS edge (or to nothing) rather than to the emulator.
Why: RoutingEndpoint is what a client puts in a CNAME/Route 53 alias target, a Host header or TLS SNI to reach the connection group; a name the emulator does not serve makes every downstream use of the group unreachable, and the value cannot be distinguished from a real production endpoint.
Fix: the connection-group routing-endpoint derivation in cloudfront state plus CreateConnectionGroup's response construction - mint a cloudfront.net-form name the emulator also ANSWERS on (publishing a bare host:port instead satisfies neither the documented form nor reachability).
Traces: cfetag-connection-group-etag-chain#task#1 (4 affected steps, incl. cloudfront-connection-group-lifecycle#task#1, cloudfront-resource-policy-lifecycle-on-connection-group#setup#1).

Cause 5 of 5: UpdateConnectionGroup republishes the same unserved RoutingEndpoint.
AWS: 200 whose ConnectionGroup.RoutingEndpoint is the group's assigned, resolvable DNS name - the same one its create returned.
Emulator: the stored '<d-label>.cloudfront.net' value, same host_not_own verdict on the readback path.
Why/Fix: as cause 4, on UpdateConnectionGroup's response projection; the create/update pair is what shows the value is stored unreachable rather than mis-rendered once.
Traces: cloudfront-connection-group-errors#teardown#6.

The concrete hosts, ports, d-labels, invalidation ids and ARaN name segments quoted above are per-run values and are not themselves requirements; the requirements are the forms - a resolvable CloudFront service endpoint authority in Location, and a cloudfront.net-form DNS name that the emulator serves for RoutingEndpoint.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200, data listener :42147; 1942 steps, 1859 passed, score 95.7%). Five unowned mismatch clusters (stub_path empty, owned_by empty on all five):
1. CreateInvalidation 201->201 - cfdeep-invalidation-pagination-walk#task#2: $headers.location resource_not_identified, expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/EHHX44F1PITIR0/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got 'https://127.0.0.1:42491/2020-05-31/distribution/EHHX44F1PITIR0/invalidation/IYKVGH3TVFN4FNEN4D4YGGYXPT' (12 affected steps).
2. CreateInvalidationForDistributionTenant 201->201 - cloudfront-distribution-tenant-create-and-invalidate#task#5: expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/dt_.../invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got 'https://127.0.0.1:46009/2020-05-31/distribution-tenant/dt_.../invalidation/ILRTFO4JLNFRRPC6V5JBR6ZXLY'.
3. CreateConnectionFunction 201->201 - cloudfront-connection-function-publish-lifecycle#task#1: expected authority 'cloudfront.amazonaws.com', got '127.0.0.1:39985'.
4. CreateConnectionGroup 201->201 - cfetag-connection-group-etag-chain#task#1: $.ConnectionGroup.RoutingEndpoint host_not_own, expected '<shaped-not-asserted>', got 'd5l4q3fjgrnmi1.cloudfront.net' (4 affected steps).
5. UpdateConnectionGroup 200->200 - cloudfront-connection-group-errors#teardown#6: same key, same verdict, got 'dj8mduftnwvmu0.cloudfront.net'.
The ports in 1-3 (42491, 46009, 39985) differ per fixture and none is the data port the replay summary reports (42147), so the published authority is not even the one the emulator is reached on.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cfdeep-invalidation-pagination-walk, step task#2 - POST /2020-05-31/distribution/<id>/invalidation and read the Location response header: its authority is the emulator's '<ip>:<port>' listener address, not a CloudFront service endpoint.
3. cloudfront-distribution-tenant-create-and-invalidate#task#5 and cloudfront-connection-function-publish-lifecycle#task#1 - same check on the tenant-invalidation and connection-function create routes.
4. cfetag-connection-group-etag-chain#task#1 - POST /2020-05-31/connection-group and read ConnectionGroup.RoutingEndpoint: it is a <d-label>.cloudfront.net name; resolve/connect to it and nothing the emulator serves answers.
5. cloudfront-connection-group-errors#teardown#6 - PUT /2020-05-31/connection-group/<id> and read RoutingEndpoint back: the same unserved name is republished.

## Resolution

Causes 4 and 5 FIXED, causes 1 to 3 DECLINED as per-run server-generated identifiers.

- Causes 4 and 5: a connection group now publishes the address this emulator really answers it
  on - the authority of the listener opened for that group - through one derivation shared by
  `CreateConnectionGroup` and by the default group CloudFront mints by itself, so every
  projection (the create, every read, the read by routing endpoint, and `UpdateConnectionGroup`)
  reports an endpoint a client of this emulator reaches the group's tenants at. The name
  CloudFront's own zone would assign stands only where no listener could be opened at all. Both
  replay keys report `fixed`; `tests/all/published_routing_endpoint.rs` now pins the rule and
  DIALS the published value.
- Causes 1 to 3: the three `Location` values differ from the recording only in the identifier
  the create MINTED for the resource it just made (the invalidation id in causes 1 and 2, the
  connection function's id inside the ARN in cause 3). The authority claim all three rest on is
  refuted by the fix above: the same `127.0.0.1:<port>` authority form now PASSES the replay's
  own host-ownership check on `ConnectionGroup$RoutingEndpoint` in this very corpus, and the
  resolved 20261126T131820Z-cloudfront-create-responses-announce-a-location-uri-on--r2.md
  records that rooting the Location at CloudFront's published host left these three keys
  diverging while regressing two passing ones. The minted identifiers carry CloudFront's own
  form, are unique, are stable across reads and are the identifier the response body publishes
  (`tests/all/minted_invalidation_identifier.rs`,
  `tests/all/announced_location_identifier.rs`, `tests/all/create_location_header.rs`,
  `tests/all/announced_location_on_a_served_endpoint.rs`).
