Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-icc-reference-invalidation-settles-completed
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-icc-reference-invalidation-settles-completed cloudfront-distribution-tenant-lifecycle cloudfront-create-distribution-origin-config-bounds-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|GetDistribution|2xx->2xx|$.Distribution.InProgressInvalidationBatches
Issue-Key: cloudfront|ListDistributionTenants|2xx->2xx|$.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag
Issue-Key: cloudfront|CreateDistribution|2xx->2xx|$.Distribution.DistributionConfig
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 0e18530f820458aa691d2c801577df72218241f5

# CloudFront distribution and tenant readbacks report stale or wrong state after create

> _Note: this issue was identified against the code base at commit `0e18530f820458aa691d2c801577df72218241f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistribution

## Description
Three causes, one shared fault: after a create/settle, the CloudFront emulator's readback of the affected resource does not report the state AWS reports - a counter that never settles, a version that does not match the resource's current version, and a configuration echo that does not match the configuration AWS echoes for the same request.

None of these three replay keys is carried by an open issue (the replay reports stub_path empty and owned_by empty for all three). They are adjacent to 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md (Distribution.DomainName keys) and to 20261230T232714Z-cloudfront-serves-a-built-in-managed-policy-catalog.md (the managed-policy catalog keys), neither of which covers state readback.

Cause 1 of 3: GetDistribution's InProgressInvalidationBatches never returns to zero after the invalidation completes.
AWS: 200 whose Distribution.InProgressInvalidationBatches is the number of invalidation batches CURRENTLY in progress (Smithy: Distribution.InProgressInvalidationBatches, required integer, 'The number of invalidation batches currently in progress'; Invalidation.Status, required, 'The status of the invalidation request. When the invalidation batch is finished, the status is Completed'). Once the distribution's only invalidation has settled to Completed, the count is 0.
Emulator: the same fixture's earlier step shows the invalidation settling, yet GetDistribution still reports 1 - the counter is incremented when an invalidation is created and never decremented when it completes.
Why: a client that polls GetDistribution and waits for InProgressInvalidationBatches to reach 0 before deploying or before submitting the next batch waits forever; and because AWS rejects further submissions with TooManyInvalidationsInProgress based on that same count, a permanently non-zero count also mis-models the invalidation quota.
Fix: the invalidation state machine in cloudfront state - decrement the distribution's in-progress batch count when an invalidation transitions to Completed - and GetDistribution's readback projection of that member.
Traces: cloudfront-icc-reference-invalidation-settles-completed#task#3.

Cause 2 of 3: ListDistributionTenants reports an ETag that is not the tenant's current version.
AWS: 200 whose DistributionTenantList/DistributionTenantSummary.ETag is that tenant's current version, the same value its create/get returns and the value a subsequent If-Match accepts (Smithy: DistributionTenantSummary.ETag, required, 'The current version of the distribution tenant'; ListDistributionTenants http {POST, /2020-05-31/distribution-tenants, 200}).
Emulator: the listing reports a different ETag from the one the tenant actually carries at that point in the lifecycle - the step diverges with value_mismatch on $.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag, while the tenant's own id and the other summary members reproduce. Hypothesis: the list projection recomputes or mints an ETag instead of reading the stored version the create/update path assigned.
Why: the ETag from a listing is what a client feeds to If-Match on UpdateDistributionTenant/DeleteDistributionTenant; an ETag that is not the resource's current version makes every list-then-update sequence fail the precondition (or, worse, succeed against the wrong version).
Fix: the distribution-tenant list projection / serializer in cloudfront - read the tenant's stored version rather than deriving a new one.
Traces: cloudfront-distribution-tenant-lifecycle#task#4.

Cause 3 of 3: CreateDistribution echoes a DistributionConfig that does not match the one AWS returns for the request.
AWS: 201 whose Distribution.DistributionConfig is the submitted configuration with the server-applied defaults materialized (Smithy: Distribution.DistributionConfig, required, 'The distribution's configuration'; CreateDistribution http {POST, /2020-05-31/distribution, 201}). The recorded response shows that echo in full: each Origin carries OriginPath, CustomHeaders with its Quantity, CustomOriginConfig (HTTPPort/HTTPSPort/OriginProtocolPolicy/OriginSslProtocols with Quantity+Items/OriginReadTimeout/OriginKeepaliveTimeout), ConnectionAttempts, ConnectionTimeout, OriginShield and OriginAccessControlId; the OriginGroup carries FailoverCriteria StatusCodes with Quantity+Items, Members with Quantity+Items and SelectionCriteria.
Emulator: the whole member diverges with value_mismatch on $.Distribution.DistributionConfig for the accepted create that follows the rejected out-of-bounds probes in the same fixture, i.e. the echo is not the configuration AWS returns for that request. Hypothesis: defaulted/normalized sub-members (the per-origin defaults and the Quantity/Items wrappers above, and/or the order in which origins are echoed) are not materialized the way AWS materializes them.
Why: clients read the create echo back to learn the effective configuration, and SDK round-trips feed it straight into a subsequent UpdateDistribution; a config echo that differs from AWS's makes the read-modify-write cycle write a different distribution than the one that exists.
Fix: CreateDistribution's response construction and the distribution-config defaulting/normalization in cloudfront state.
Traces: cloudfront-create-distribution-origin-config-bounds-rejected#task#6.

The concrete ids, ETag strings, hosts and generated names quoted below are per-run values and are not requirements; the requirements are that the in-progress count reflect the invalidations actually in progress, that a listing report the resource's stored current version, and that the create echo be the submitted config with AWS's defaults applied.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200 and the :36861 data listener accepts; 1942 steps, 1884 passed, 51 mismatched, score 97.0%). Three unowned mismatch clusters (stub_path empty, owned_by empty):
1. GetDistribution 200->200 - cloudfront-icc-reference-invalidation-settles-completed#task#3: $.Distribution.InProgressInvalidationBatches value_mismatch, expected '0', got '1'. The same fixture's task#2 created the invalidation and the recording has it settling to Completed before this readback.
2. ListDistributionTenants 200->200 - cloudfront-distribution-tenant-lifecycle#task#4: $.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag value_mismatch, expected 'E4GS049X5FWXS0', got 'E0OFR4FGUGBC60' (the literal strings are per-run; the point is that the listed version is not the version the tenant carries - tenant ids in the same corpus, e.g. dt_55aBcLa65kc01Wpio4wn4ardtlS, do reproduce byte for byte, so reproducibility of derived values is otherwise established).
3. CreateDistribution 201->201 - cloudfront-create-distribution-origin-config-bounds-rejected#task#6: $.Distribution.DistributionConfig value_mismatch for the accepted create (CallerReference 'sim2real-probe-cloudfront-cd-ok-<suffix>'), whose recorded config has 2 Origins (primary with a CustomHeader, secondary), 1 OriginGroup with a 2-status failover criteria and 2 members, and per-origin defaults OriginPath '', OriginShield {Enabled false}, OriginAccessControlId '', ConnectionAttempts/ConnectionTimeout and OriginSslProtocols {TLSv1, TLSv1.1, TLSv1.2}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cloudfront-icc-reference-invalidation-settles-completed, step task#3 - create an invalidation, let it settle to Completed, then GET /2020-05-31/distribution/{Id} and read Distribution.InProgressInvalidationBatches: it is still 1 instead of 0, and stays 1 however long you poll.
3. cloudfront-distribution-tenant-lifecycle#task#4 - POST /2020-05-31/distribution-tenants and compare each DistributionTenantSummary.ETag with the ETag the tenant's own create/get returned: they differ.
4. cloudfront-create-distribution-origin-config-bounds-rejected#task#6 - POST /2020-05-31/distribution with the in-bounds two-origin + origin-group configuration and diff the echoed Distribution.DistributionConfig against the submitted config with AWS's defaults applied (per-origin OriginPath/CustomHeaders/OriginShield/OriginAccessControlId/ConnectionAttempts/ConnectionTimeout, Quantity+Items wrappers, OriginGroup SelectionCriteria).
