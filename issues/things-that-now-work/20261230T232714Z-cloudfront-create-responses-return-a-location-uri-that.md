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
Issue-Commit: 000fdd7e5ec51f486183205ec50a306cea470bf8

# CloudFront create responses return a Location URI that does not identify the resource they created

> _Note: this issue was identified against the code base at commit `000fdd7e5ec51f486183205ec50a306cea470bf8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Three causes, one shared fault: three CloudFront create handlers build the `Location` response header around a resource id that is NOT the id of the resource the same response just created, so the URI a client is told to follow does not address the new resource. The replay verdict on every one of these clusters is `resource_not_identified` on `$headers.location`, and in each the whole path PREFIX (the parent distribution id, the distribution-tenant id, the connection-function ARN including its account number) matches the recording byte-for-byte - only the trailing resource-id segment diverges, which is what isolates the fault to the id the handler splices into the URI rather than to the URI's shape.

This is NOT the authority fault filed as 20261109T120741Z-cloudfront-create-responses-announce-a-location-uri-on.md (there the emulator rooted Location at the literal production host `cloudfront.amazonaws.com` and the verdict was `host_not_own`): the nine create operations that issue names now emit a Location rooted at the endpoint the caller reached and no longer diverge in this replay, and that issue carries none of the three replay keys below. 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md owns the CreateResponseHeadersPolicy Location SHAPE cluster and the DomainName clusters, not these.

Cause 1 of 3: CreateInvalidation's Location names an invalidation the response did not create.
AWS: 201 with `Location: <service endpoint>/2020-05-31/distribution/<distribution id>/invalidation/<invalidation id>`, where the trailing segment is THIS invalidation's own identifier - the same value the response body reports as Invalidation.Id, so that following the Location is a GET of the invalidation just created (Smithy: CreateInvalidation output member Location is bound to the `Location` httpHeader, http {method POST, uri /2020-05-31/distribution/{DistributionId}/invalidation, code 201}; Invalidation.Id is required, "The identifier for the invalidation request. For example: IDFDVBD632BHDS5").
Emulator: 201 whose Location carries a trailing invalidation-id segment the replay's resource-identity check cannot bind to the invalidation this response created (verdict `resource_not_identified`); the distribution-id segment of the path matches the recording exactly, so the URI differs only in the resource id. The body's Invalidation.Id passes its own assertions in the same step, i.e. the response reports a valid id and the header points somewhere else. Hypothesis: the handler draws a fresh value from the invalidation-id generator while formatting Location instead of reusing the stored invalidation's Id.
Why: a client that follows the create response's Location to poll the invalidation's status (the documented create-then-poll-until-Completed flow) addresses an invalidation id that does not exist, so it gets a not-found instead of the batch it just submitted; any client that cross-checks Location against the body's Invalidation.Id sees the response contradict itself.
Fix: CreateInvalidation's response construction in the cloudfront handler - derive Location's last path segment from the invalidation record that was stored, not from a new id.
Traces: cfdeep-invalidation-pagination-walk#task#2 (12 affected steps, incl. cloudfront-invalidation-lifecycle#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2).

Cause 2 of 3: CreateConnectionFunction - same fault on the connection-function route.
AWS: 201 with `Location: <service endpoint>/2020-05-31/connection-function/<connection function ARN>`, whose ARN is the one the response body reports as ConnectionFunctionSummary.ConnectionFunctionArn for the function just created (Smithy: CreateConnectionFunction output members Location (`Location` httpHeader) and ConnectionFunctionSummary (httpPayload), http {method POST, uri /2020-05-31/connection-function, code 201}; ConnectionFunctionSummary.ConnectionFunctionArn and .Id are both required).
Emulator: 201 whose Location ARN differs from the recording only in the function-id component (`cf_<id>`); everything to the left - partition, service, the account number - matches, and the step diverges with `resource_not_identified`.
Why/Fix: as cause 1, in CreateConnectionFunction's response construction; a caller that publishes or describes the function by the ARN it was handed names a function the emulator does not hold.
Traces: cloudfront-connection-function-publish-lifecycle#task#1.

Cause 3 of 3: CreateInvalidationForDistributionTenant - same fault on the tenant route.
AWS: 201 with `Location: <service endpoint>/2020-05-31/distribution-tenant/<tenant id>/invalidation/<invalidation id>`, the trailing segment being this invalidation's own Id (Smithy: CreateInvalidationForDistributionTenant, http {method POST, uri /2020-05-31/distribution-tenant/{Id}/invalidation, code 201}, output Location httpHeader + Invalidation httpPayload).
Emulator: 201 whose tenant-id segment matches the recording exactly while the trailing invalidation-id segment does not identify the created invalidation (`resource_not_identified`).
Why/Fix: as cause 1, in CreateInvalidationForDistributionTenant's response construction. Having the same defect on both invalidation routes is what shows it belongs to the shared Location/id derivation rather than to one handler.
Traces: cloudfront-distribution-tenant-create-and-invalidate#task#5.

The concrete ids, ARNs, account numbers, hosts and ports quoted in the evidence are per-run values and are not themselves requirements; the requirement is that Location's resource segment be the identifier of the resource that response created (and equal to the id/ARN the body reports for it).

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200 and the data listener accepts; 1942 steps, 1889 passed, score 97.3%). Three mismatch clusters, each expected_status 201 == actual_status 201, failing key `$headers.location` with verdict `resource_not_identified`; none carries a stub_path and none carries an owned_by owner:
1. CreateInvalidation - cfdeep-invalidation-pagination-walk#task#2: expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/E16OJJQ03P1UC1/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got 'https://127.0.0.1:42753/2020-05-31/distribution/E16OJJQ03P1UC1/invalidation/IOOEUFDXDGSLFRZWA2GGQ6UXJF' (12 affected steps: cfdeep-invalidation-pagination-walk#task#3, cloudfront-distribution-create-invalidate-monitor-webacl#task#3, cloudfront-icc-caller-reference-retry-and-conflict#task#2, cloudfront-icc-distribution-identifier-mistakes#task#5, cloudfront-icc-path-format-mistakes#task#5, cloudfront-icc-per-object-batch-too-large#task#3, cloudfront-icc-readback-identifier-and-paging-mistakes#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2, cloudfront-icc-sdk-batch-construction-mistakes#task#6, cloudfront-invalidation-create-get-list#task#2, cloudfront-invalidation-lifecycle#task#2). Note the distribution-id segment E16OJJQ03P1UC1 is identical on both sides; only the invalidation id differs.
2. CreateConnectionFunction - cloudfront-connection-function-publish-lifecycle#task#1: expected 'https://cloudfront.amazonaws.com/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR', got 'https://127.0.0.1:33699/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_T0DA4qRRflhM3DpMPhR0hIvNmpY' - the ARN's account number (000000000000) matches, the cf_ id does not.
3. CreateInvalidationForDistributionTenant - cloudfront-distribution-tenant-create-and-invalidate#task#5: expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/dt_trtc9o0h8lNMI7Qg8WGT7gn14kw/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got 'https://127.0.0.1:43807/2020-05-31/distribution-tenant/dt_trtc9o0h8lNMI7Qg8WGT7gn14kw/invalidation/I0YCIAWDTO07BYPPDRKIXO4KU9' - the tenant id dt_trtc9o0h8lNMI7Qg8WGT7gn14kw matches, the invalidation id does not.
In all three clusters only `$headers.location` fails: the response body (including the created resource's own Id/ARN) passes in the same step, so the header and the body disagree about which resource was created.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cfdeep-invalidation-pagination-walk, step task#2 - POST /2020-05-31/distribution/{DistributionId}/invalidation, then compare the trailing segment of the `Location` response header with Invalidation.Id in the same response body, and GET the Location: it does not address the invalidation that was created.
3. cloudfront-connection-function-publish-lifecycle#task#1 - POST /2020-05-31/connection-function and compare the ARN in `Location` with ConnectionFunctionSummary.ConnectionFunctionArn in the body.
4. cloudfront-distribution-tenant-create-and-invalidate#task#5 - POST /2020-05-31/distribution-tenant/{Id}/invalidation and compare `Location`'s trailing segment with Invalidation.Id.
5. In each case the path prefix matches the recording exactly and only the resource-id segment diverges, so compare the id against the response's own body rather than against the recorded literal.

## Resolution

All three causes DECLINED as per-run, server-generated identifier values, and the derivation
they name pinned and made structural instead.

The requirement this issue states — that `Location`'s resource segment be the identifier of
the resource that response created, equal to the id/ARN the body reports for it — is already
what the three handlers answer, on every branch, and the step's residual difference is the
minted identifier itself:

- `CreateInvalidation` and `CreateInvalidationForDistributionTenant` report the stored
  invalidation and announce the SAME record's id; `CreateConnectionFunction` announces the ARN
  its `ConnectionFunctionSummary` publishes. Proved end to end over HTTP by
  `tests/all/create_location_header.rs`, `tests/all/announced_location_identifier.rs` and
  `tests/all/replayed_invalidation_create_announces_one_invalidation.rs` (which now also pins
  that the announced segment is the identifier the service published and not the
  `CallerReference` the request carried), and by the new
  `tests/all/announced_location_of_a_repeated_invalidation.rs`: a repeat of a batch the clock
  has already FINISHED is announced at that invalidation, and one caller reference used under
  two parents announces each parent's own invalidation under its own path.
- The derivation is now a function of the projection the answer reports
  (`state::announced_invalidation_uri`, `state::announced_tenant_invalidation_uri`, and the
  connection function's URI read from the summary's ARN), so the header's identifier is the
  body's by construction rather than by two code paths agreeing.
- An invalidation id and a connection function id are values the service generates per
  request: they carry the modelled form, they are stable across reads and distinct per
  resource, and reproducing one recording's token is not a requirement.
