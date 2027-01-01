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
Issue-Resolution: DECLINED (all three causes) — each read already reports the resource as this
 service holds it, measured against THIS checkout by experiment: the create's echo is the stored
 configuration member for member (the only element that still differs is the ORDER of the two
 `Origin` items, which follows from no modelled member), the listed tenant version IS the
 tenant's current token (only the per-run string differs), and the batch counter already reports
 the batches in progress and drains to 0. All three replay keys stay `still_failing` by decision;
 see "Resolution" below.

# CloudFront read-back state diverges from the resources the emulator itself created

## Resolution — all three causes DECLINED, no handler changed

Each cause was re-measured against this checkout, by experiment rather than by inference, and each
one is already the behaviour the model, the documentation and this service's stored record give.

### Cause 1 — DECLINED: the echo IS the stored configuration; only the ORDER of the two origins differs

With the two `Origin` items of the stored and echoed configuration SWAPPED, fixture
`cloudfront-create-distribution-origin-config-bounds-rejected` replays CLEAN (the replay reports
this issue's `cloudfront|CreateDistribution|2xx->2xx|$.Distribution.DistributionConfig` key
`fixed` and the bound step `not_among_divergences`); with them in the order the request stated,
that create's echo is the only divergence the fixture reports. So every member this report
enumerates — `Aliases{Quantity 0}`, `DefaultRootObject ''`, each origin's `OriginPath ''`,
`CustomHeaders{Quantity n}`, `ConnectionAttempts`, `ConnectionTimeout`, `OriginShield{Enabled
false}`, `OriginAccessControlId ''`, `CustomOriginConfig` with its ports, protocol policy,
timeouts and `OriginSslProtocols`, the origin group's `FailoverCriteria`, `Members` and supplied
`SelectionCriteria 'default'`, and `TrustedSigners`/`TrustedKeyGroups` as `{Enabled false,
Quantity 0}` — already agrees with the recording. They are materialised ONCE, when the
configuration is stored (`state::configuration::resolve_distribution_config`), so the create's
echo, `GetDistribution` and `GetDistributionConfig` are one projection of one record.

The recorded REQUEST states its origins `primary` first and `secondary` second; the recorded
RESPONSE reports `secondary` first. That permutation is neither the submitted order nor the
ascending order of the ids, and it follows from no member the model defines: `Origins$Items` is a
plain list with no reordering trait, and nothing in `CreateDistribution`'s, `Origins`' or
`Origin`'s documentation says the service permutes it. Only a choice with no rule behind it —
reversing the caller's list, or sorting it descending — reproduces it, on one two-element
recording; the position of an origin carries no meaning either, a behaviour naming its target by
`TargetOriginId`. Adopting it would also contradict the order rule
`tests/all/echoed_list_order.rs` holds over three and four origins. The same cause was resolved
DECLINED once before, on the same evidence
(`issues/things-that-now-work/20261208T143102Z-cloudfront-distribution-reads-diverge-create-echoes-a-changed.md`).

### Cause 2 — DECLINED: a per-run version token that already IS the tenant's current version

`DistributionTenantSummary$ETag` is read straight off the tenant's stored record
(`StoredDistributionTenant::to_summary`), which is the same token that tenant's create, read,
update and web ACL association publish in their `ETag` header, and the only token its `If-Match`
is satisfied by — so list-then-update and list-then-delete complete. That identity is pinned
end to end over HTTP by `tests/all/tenant_listing_version_token.rs` (the create/update/association
legs), `tests/all/tenant_listed_version_token_is_the_delete_precondition.rs` (the delete leg) and
`tests/all/tenant_version_token_is_minted_by_a_write.rs` (no read and no propagation moves it);
all three pass on this checkout. What remains is the literal string: the token is a value the
service GENERATES per run, it has the modelled `E`+13 form, it is stable across reads, unique, and
changes exactly when the tenant changes. It also first appears in a response BODY at this very
step — every earlier publication of it is an `ETag` HEADER — so nothing in the fixture can
correlate the recorded token with the one this run minted. Matching the recorded string would mean
reproducing one run's generated value, which is not a rule.

### Cause 3 — DECLINED: the counter already reports the batches in progress

`Distribution$InProgressInvalidationBatches` is counted from the invalidation records the
distribution holds that have not finished (`StoredDistribution::in_progress_invalidation_batches`),
so it falls as they finish and reads 0 when none is in flight — what the member documents, and
what this report's own "wait until no invalidation is in progress" loop needs. It is pinned by
`tests/all/distribution_in_progress_invalidation_batches.rs`, which passes. The recorded answer
cannot be reconciled with that quantity: in the same fixture the recorded `CreateInvalidation` one
step earlier reports its batch NOT finished, while the read taken immediately after reports 0
batches in progress — at one instant the recorded service says both that the batch is running and
that none is, so the residual difference is that service's own propagation timing for the
statistic rather than the quantity the member reports. The alternatives are worse: a constant 0
contradicts both the documentation and the `TooManyInvalidationsInProgress` refusal this emulator
drives from the same in-flight batches, and a lag long enough to answer 0 at that instant never
contains a batch at all. The same cause was resolved DECLINED once before, on the same evidence.

### Not this issue's cause

The same `cloudfront-icc-reference-invalidation-settles-completed` fixture also diverges at
`task#2` on `$headers.location` (`cloudfront|CreateInvalidation|2xx->2xx|$headers.location`),
which belongs to the open report
`issues/things-that-do-not-work/20261230T232714Z-cloudfront-create-responses-return-a-location-uri-that.md`
and is untouched here.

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
