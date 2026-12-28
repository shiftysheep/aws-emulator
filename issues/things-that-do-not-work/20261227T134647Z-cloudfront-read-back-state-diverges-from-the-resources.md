Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-create-distribution-origin-config-bounds-rejected
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-create-distribution-origin-config-bounds-rejected cloudfront-distribution-tenant-lifecycle cloudfront-icc-reference-invalidation-settles-completed
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateDistribution|2xx->2xx|$.Distribution.DistributionConfig
Issue-Key: cloudfront|ListDistributionTenants|2xx->2xx|$.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag
Issue-Key: cloudfront|GetDistribution|2xx->2xx|$.Distribution.InProgressInvalidationBatches
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# CloudFront read-back state diverges from the resources the emulator itself created

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Three CloudFront reads report resource state that does not agree with the resource as the service accepted or advanced it: the configuration echoed back by a successful create, the version (ETag) a tenant listing publishes, and the in-progress invalidation counter on a distribution.

Cause 1 of 3: CreateDistribution's 201 echo of DistributionConfig (POST /2020-05-31/distribution, 201).
AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31): CreateDistribution returns Distribution as the httpPayload, carrying the accepted DistributionConfig. Recorded behavior: AWS echoes the submitted configuration with every server-applied default materialized — `DefaultRootObject` '', per-origin `OriginPath` '', `CustomHeaders{Quantity}`, `CustomOriginConfig.OriginSslProtocols` with its Quantity/Items, `ConnectionAttempts`, `ConnectionTimeout`, `OriginShield{Enabled:false}`, `OriginAccessControlId` '', `OriginGroups.Items.OriginGroup.SelectionCriteria` 'default', and `TrustedSigners`/`TrustedKeyGroups` as {Enabled:false, Quantity:0} — in the origin order submitted. The member values are those of the request plus the documented defaults; nothing in the echo is per-run except ids and timestamps, which the comparator does not assert here.
Emulator: the replay reports the whole `$.Distribution.DistributionConfig` member as a value mismatch against that echo, so the accepted configuration is not round-tripped identically. Hypothesis: server-applied default members (OriginShield, OriginAccessControlId, OriginGroup.SelectionCriteria, the empty-string/zero-quantity defaults) are omitted or filled with different values when the response is built from stored state. (The replay detail is truncated past the expected side, so the exact differing members must be read off a fresh replay of the step.)

Cause 2 of 3: ListDistributionTenants publishes a stale/foreign ETag (POST /2020-05-31/distribution-tenants, 200).
AWS: Smithy: DistributionTenantSummary.ETag is a required member documented as "The current version of the distribution tenant." — i.e. the value the client passes as If-Match to update or delete that tenant, and it must equal the ETag the tenant's own create/get returns until the tenant changes. Recorded behavior: the listing's ETag is the tenant's current version established earlier in the same fixture.
Emulator: the summary carries a different ETag than the tenant's current version, so the value is not the tenant's version at all (the specific strings are per-run; what is required is the identity between this member and the tenant's current ETag).
Why this one is HIGH: an If-Match built from the listing is rejected with 412 PreconditionFailed, so list-then-update and list-then-delete flows cannot complete.

Cause 3 of 3: GetDistribution reports an invalidation still in progress after it completed (GET /2020-05-31/distribution/{Id}, 200).
AWS: Smithy: Distribution.InProgressInvalidationBatches is documented as "The number of invalidation batches currently in progress", and Invalidation.Status is documented as "When the invalidation batch is finished, the status is Completed". Recorded behavior: once the distribution's only invalidation has settled to Completed, GetDistribution reports InProgressInvalidationBatches 0.
Emulator: it still reports 1 — the counter is incremented on CreateInvalidation and never decremented when the invalidation reaches Completed.

Why: clients treat these reads as the truth about the resource. A create echo that does not match the stored configuration makes create-then-compare (and IaC drift detection) report spurious differences immediately after a successful create; a non-current ETag makes the tenant unmanageable through If-Match; and a counter that never returns to 0 makes any "wait until no invalidation is in progress" loop spin forever, and misreports the distribution as throttled toward the in-progress-invalidation limit.

Fix: the CloudFront service crate's state/read paths — the CreateDistribution (and GetDistribution) response builder must serialize the stored DistributionConfig including all server-applied defaults; the ListDistributionTenants handler must project each tenant's current stored ETag into DistributionTenantSummary.ETag rather than minting or caching another value; and the invalidation state transition that marks a batch Completed must decrement the owning distribution's InProgressInvalidationBatches.

Traces: cloudfront-create-distribution-origin-config-bounds-rejected#task#6 (CreateDistribution echo), cloudfront-distribution-tenant-lifecycle#task#4 (ListDistributionTenants ETag), cloudfront-icc-reference-invalidation-settles-completed#task#3 (GetDistribution InProgressInvalidationBatches).

## Evidence
Replay of simparity-wire-aws-v1:

1) CreateDistribution, cloudfront-create-distribution-origin-config-bounds-rejected#task#6, status 201 vs 201, verdict mismatch, key $.Distribution.DistributionConfig (whole member). Expected echo (abridged, as recorded): CallerReference, Aliases{Quantity 0}, DefaultRootObject '', Origins{Quantity 2, Items.Origin[secondary, primary] each with OriginPath '', CustomHeaders{Quantity ...}, CustomOriginConfig{HTTPPort 80, HTTPSPort 443, OriginProtocolPolicy https-only, OriginSslProtocols{Quantity 3, Items TLSv1/TLSv1.1/TLSv1.2}, OriginReadTimeout, OriginKeepaliveTimeout}, ConnectionAttempts, ConnectionTimeout, OriginShield{Enabled false}, OriginAccessControlId ''}, OriginGroups{Quantity 1, Items.OriginGroup{Id, FailoverCriteria.StatusCodes{429,500}, Members{primary, secondary}, SelectionCriteria 'default'}}, DefaultCacheBehavior{TargetOriginId origin-group-1, TrustedSigners{Enabled false, Quantity 0}, TrustedKeyGroups{Enabled false, Quantity 0}, ViewerProtocolPolicy allow-all, AllowedMethods{...}}. The emulator's echoed member does not match it (actual side truncated in the replay detail).

2) ListDistributionTenants, cloudfront-distribution-tenant-lifecycle#task#4, status 200 vs 200, verdict mismatch:
   $.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag: expected 'ELTMJ9X7NMBIO1' (the tenant's current version from earlier in the fixture), got 'EWA89L860THVH0'.

3) GetDistribution, cloudfront-icc-reference-invalidation-settles-completed#task#3, status 200 vs 200, verdict mismatch:
   $.Distribution.InProgressInvalidationBatches: expected '0', got '1' — read after the fixture's invalidation had settled to Completed.

## Steps to Reproduce
1. Boot the emulator; point a cloudfront client at it.
2. cf.create_distribution(DistributionConfig=<two custom origins plus an origin group, as in the fixture>) -> compare the returned Distribution.DistributionConfig member-by-member with the config submitted plus AWS's defaults (OriginShield{Enabled:false}, OriginAccessControlId '', OriginGroup.SelectionCriteria 'default', TrustedSigners/TrustedKeyGroups {Enabled:false,Quantity:0}, DefaultRootObject '', OriginPath ''); it does not round-trip.
3. cf.create_distribution_tenant(...) -> note the ETag; cf.get_distribution_tenant(Id=...) -> same ETag; cf.list_distribution_tenants() -> DistributionTenantSummary.ETag differs from it, and passing it as IfMatch to update/delete fails 412.
4. cf.create_invalidation(DistributionId=<id>, InvalidationBatch={Paths:{Quantity:1,Items:['/*']},CallerReference:<ref>}); poll cf.get_invalidation until Status=='Completed'; then cf.get_distribution(Id=<id>) -> Distribution.InProgressInvalidationBatches is still 1 instead of 0.
5. Or replay fixtures cloudfront-create-distribution-origin-config-bounds-rejected (task#6), cloudfront-distribution-tenant-lifecycle (task#4), cloudfront-icc-reference-invalidation-settles-completed (task#3).
