Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.distribution-tenant-allow-takeover-moves-active-domain cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.distribution-tenant-allow-takeover-moves-active-domain|_until#30|Timeout|time.sleep(pause_s)
Issue-Key: cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused|_until#32|Timeout|time.sleep(pause_s)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 055ef7dc9f10cd807f061ff9f38794883cd3e9af

# cloudfront: the distribution-tenant domain-takeover lifecycle never becomes observable — both OnDomainTakeover checks are killed at the 60s replay budget with no verdict, so neither the allow move nor the reject refusal is ever reached

> _Note: this issue was identified against the code base at commit `055ef7dc9f10cd807f061ff9f38794883cd3e9af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistributionTenant

## Description
1 cause.

=== Cause 1 of 1: a tenant-only distribution's domain-takeover lifecycle never reaches an observable state, so every OnDomainTakeover assertion is unreachable (checks: cloudfront.distribution-tenant-allow-takeover-moves-active-domain, cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused) ===

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31) models CreateDistributionTenant POST /2020-05-31/distribution-tenant -> 201 with input member OnDomainTakeover (enum com.amazonaws.cloudfront#OnDomainTakeover, values 'allow' | 'reject') and errors including CNAMEAlreadyExists (409), EntityAlreadyExists (409), InvalidAssociation (409), EntityNotFound (404) and InvalidArgument (400). DistributionTenant.Domains is a list of DomainResult, whose Status is enum com.amazonaws.cloudfront#DomainStatus with values 'active' | 'inactive' and whose StatusReasonCode (enum StatusReasonCode) documents exactly how a tenant domain becomes active: 'https-tenant-certificate' — 'The domain is active, and a valid certificate on the distribution tenant covers it', and 'domain-control-not-established' — 'The domain is inactive because CloudFront couldn't validate that you control it'. GetDistributionTenantByDomain GET /2020-05-31/distribution-tenant?domain=<d> resolves a domain to the tenant that currently holds it, and answers EntityNotFound (404) otherwise. The two behaviors under test, which the model's enums and docs together pin down: (a) with OnDomainTakeover='allow' and the name's CNAME pointing at the holding connection group's RoutingEndpoint, creating a SECOND tenant for a domain that is already 'active' on a first tenant succeeds — a NEW tenant id is returned holding that domain, GetDistributionTenantByDomain then resolves the domain to the new tenant, and the previous holder stops listing the domain altogether; (b) with OnDomainTakeover='reject' the same request is refused 409 / CNAMEAlreadyExists / 'One or more of the CNAMEs you provided are already associated with a different resource.' (that sentence is entirely fixed text — it interpolates no name, id or limit), no second tenant appears in ListDistributionTenants, the domain stays 'active' on its holder, and the identical request for an unclaimed name under the same certificate succeeds.

Emulator: neither check reaches ANY of those assertions. Both are killed by the harness at its cap with the bare verdict 'Error: Check timed out after 60.0s' — no AWS error code, no assertion, no partial result is reported. Both checks drive the same prefix (CreateFunction + PublishFunction for a fixed-403 viewer-request function, an ACM us-east-1 DNS-validated certificate for the tenant name(s), CreateConnectionGroup, CreateDistributionWithTags with ConnectionMode='tenant-only' and TenantConfig, a Route 53 CNAME from the tenant name to the connection group's RoutingEndpoint, then CreateDistributionTenant for the first holder) and then block in a poll: the tenant's DomainResult.Status never reads 'active' (the holder-setup wait both checks share), with the earlier convergence waits in the same prefix — ACM publishing one DNS validation record per name, the certificate leaving PENDING_VALIDATION, and Route 53 reporting the UPSERT INSYNC — also candidates for the stall, since the report shows no intermediate step succeeding. Hypothesis: a tenant domain is left in its initial/inactive state because the emulator never evaluates domain control against the published CNAME and the tenant's covering certificate, so no poll in the lifecycle can terminate. These are the ONLY 2 of 863 checks in this run that hit the harness cap, so the stall is specific to this path and not a generally slow emulator.

Why: multi-tenant CloudFront is unusable through the emulator. A client cannot observe a tenant domain ever becoming active, so it cannot tell a successful onboarding from a stuck one; and because the takeover branch is never reached, OnDomainTakeover is effectively untested in both directions — code that relies on 'reject' to protect a live domain is never shown the 409 CNAMEAlreadyExists refusal, and code that relies on 'allow' to migrate a domain between tenants is never shown the move. A caller that polls DomainResult.Status (the documented way to learn whether CloudFront validated domain control) hangs forever instead of converging or being told 'domain-control-not-established'.

Fix: the distribution-tenant state and the CreateDistributionTenant handler — a tenant domain must be evaluated and settled to DomainStatus 'active' (with the matching StatusReasonCode, e.g. 'https-tenant-certificate' when the tenant's own certificate covers it) once its connection-group CNAME and covering certificate are in place, rather than being left in a state no read ever leaves; and on top of that settled state the handler's takeover branch must implement both OnDomainTakeover values: 'allow' creates a new tenant holding the domain, re-points GetDistributionTenantByDomain at it and drops the domain from the previous holder, while 'reject' refuses 409 CNAMEAlreadyExists with the fixed sentence above and leaves the holder, its domain status and the tenant list untouched. The convergence waits this prefix depends on (ACM DNS-validation records and PENDING_VALIDATION -> ISSUED, Route 53 change -> INSYNC) must also terminate within a replay budget for the branch to be reachable at all.

Traces: cloudfront.distribution-tenant-allow-takeover-moves-active-domain, cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused.

## Evidence
Both failing checks report only the harness cap, with no emulator error and no assertion reached:

  [mismatch] cloudfront.distribution-tenant-allow-takeover-moves-active-domain
    Error: Check timed out after 60.0s
  [mismatch] cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused
    Error: Check timed out after 60.0s

Expected (allow path), none of which was observed:
  - CreateDistributionTenant(..., OnDomainTakeover='allow') for a domain already 'active' on another tenant -> 201 with a NEW DistributionTenant.Id (dt_<alnum>) whose Domains == [the moved domain]
  - GetDistributionTenantByDomain(Domain=<moved>) -> DistributionTenant.Id == the new tenant, Name == the new tenant's name
  - GetDistributionTenant(Identifier=<previous holder>) -> Domains no longer list the moved domain at all
  - before the move, the first tenant's DomainResult.Status reads 'active' (DomainStatus enum: active|inactive)

Expected (reject path), none of which was observed:
  - CreateDistributionTenant(..., OnDomainTakeover='reject') for the held domain -> HTTP 409, code CNAMEAlreadyExists, message 'One or more of the CNAMEs you provided are already associated with a different resource.'
      (whole sentence is fixed text; no request value, id or limit is interpolated)
  - ListDistributionTenants(AssociationFilter={DistributionId}) does not list the refused claimant, and lists the holder exactly once
  - GetDistributionTenantByDomain(Domain=<held>) still resolves to the holder, whose DomainResult.Status is still 'active'
  - the same request for an unclaimed name under the same certificate -> 201, and GetDistributionTenant reads its Domains == [the unclaimed name]

Actual: the run is terminated at the budget while still polling the lifecycle; the shared wait is 'the first tenant's domain becoming active' (_until on GetDistributionTenant(...).Domains[*].Status == 'active'), with the prefix waits 'ACM publishing one DNS validation record per name', 'the certificate leaving PENDING_VALIDATION' and the Route 53 change reaching INSYNC in the same unterminated prefix. These two checks are the only 2 of 863 in this run that hit the cap. Host, port, account id, the generated tenant/connection-group/distribution ids and the per-run domain labels under the DNS-baseline zone are environment values and are not part of the requirement.

## Steps to Reproduce
Both checks need the account's DNS-baseline public hosted zone (the zone tagged sim2real-infra-dns-baseline=true); <apex> below is its name.

Shared setup:
1. s3.CreateBucket(<origin bucket>) in the run region.
2. cloudfront.CreateFunction(Name=<fn>, Runtime='cloudfront-js-2.0', code returning {statusCode:403}), then PublishFunction -> FunctionARN.
3. acm (us-east-1).RequestCertificate(DomainName=<name1>.<apex>, SubjectAlternativeNames=[...], ValidationMethod='DNS'); poll DescribeCertificate until one DomainValidationOptions[].ResourceRecord exists per name; UPSERT each CNAME into the baseline zone and wait for the change to read INSYNC; poll until Status == 'ISSUED'.
4. cloudfront.CreateConnectionGroup(Name=<cg>, Ipv6Enabled=False, Enabled=True) -> Id cg_<alnum>, RoutingEndpoint <host>.
5. cloudfront.CreateDistributionWithTags with ConnectionMode='tenant-only', TenantConfig={ParameterDefinitions:[]}, one S3 origin, DefaultCacheBehavior using CachePolicyId 4135ea2d-6df8-44a3-9df3-4b5a84be39ad and the published function on 'viewer-request' -> distribution id E<ALNUM>.
6. route53.ChangeResourceRecordSets UPSERT CNAME <name1>.<apex> -> the connection group's RoutingEndpoint; wait for INSYNC.
7. cloudfront.CreateDistributionTenant(DistributionId=<dist>, Name=<holder>, Domains=[{Domain:<name1>.<apex>}], ConnectionGroupId=<cg>, Customizations={Certificate:{Arn:<cert>}}, Enabled=True) -> dt_<alnum>.
8. Poll GetDistributionTenant(Identifier=<holder>) until that domain's DomainResult.Status == 'active'. Today this never happens and the check is killed at the 60 s budget; every step below is therefore unreached.

Allow path (cloudfront.distribution-tenant-allow-takeover-moves-active-domain):
9. GetDistributionTenantByDomain(Domain=<name1>.<apex>) must resolve to the holder.
10. CreateDistributionTenant(same distribution and connection group, Name=<target>, Domains=[{Domain:<name1>.<apex>}], Customizations={Certificate:{Arn:<cert>}}, OnDomainTakeover='allow', Enabled=True) must answer 201 with a new tenant id holding that domain.
11. GetDistributionTenantByDomain(Domain=<name1>.<apex>) must then return the new tenant (Id and Name), and GetDistributionTenant(<holder>) must no longer list the domain, while GetDistributionTenant(<target>) does.

Reject path (cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused):
9. CreateDistributionTenant(..., Name=<claimant>, Domains=[{Domain:<name1>.<apex>}], OnDomainTakeover='reject', Enabled=False) must be refused HTTP 409 / CNAMEAlreadyExists / 'One or more of the CNAMEs you provided are already associated with a different resource.'
10. ListDistributionTenants(AssociationFilter={DistributionId:<dist>}) must not contain <claimant>, and must contain <holder> exactly once; GetDistributionTenantByDomain(<name1>.<apex>) must still be the holder with Status 'active'.
11. The same call for a second, unclaimed name covered by the certificate must succeed, and GetDistributionTenant on it must read Domains == [that unclaimed name] and Name == <claimant>.
