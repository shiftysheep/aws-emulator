Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.list-domain-conflicts-detects-collision
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.list-domain-conflicts-detects-collision|run#7|AssertionError|assert message == "The request contains an invalid domain name.", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: c103ef703e98527afeeb3b785d0b1a13d8e56203

# REOPENS: CreateDistributionTenant now refuses an imported us-east-1 ACM certificate at the certificate stage, so the domain refusal it should reach is never served

> _Note: this issue was identified against the code base at commit `c103ef703e98527afeeb3b785d0b1a13d8e56203`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistributionTenant

## Description
REOPENS 20261216T212303Z-acm-cloudfront-createdistributiontenant-refuses-an-unusable-acm-certificate.md: its fix left the call refused. That issue asked for the SSL-certificate sentence to be served when the certificate named in Customizations.Certificate.Arn is unusable; the emulator now serves that sentence for a certificate AWS accepts, so the next refusal stage is unreachable.

1 cause.

Cause 1 of 1: CreateDistributionTenant's certificate stage rejects an ACM certificate that was IMPORTED into the control plane's home Region and covers the requested domain, so the request never reaches the domain stage whose refusal AWS serves.

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31) models CreateDistributionTenant as POST /2020-05-31/distribution-tenant (success 201) with input members DistributionId (required), Name (required, pattern ^[a-zA-Z0-9][a-zA-Z0-9-.]{1,126}[a-zA-Z0-9]$), Domains (required), Customizations, ManagedCertificateRequest, Parameters, Enabled, OnDomainTakeover, and errors AccessDenied 403, CNAMEAlreadyExists 409, EntityAlreadyExists 409, EntityLimitExceeded 400, EntityNotFound 404, InvalidArgument 400, InvalidAssociation 409, InvalidTagging 400. The model does not word the InvalidArgument messages, so the wording is recorded behavior only. Per the recording this check replays, a tenant create against a tenant-only parent, naming a domain that is syntactically well formed but was never proven under DNS control, and carrying Customizations.Certificate.Arn pointing at an ACM certificate IMPORTED (ISSUED) in the control plane's home Region for exactly that domain, passes the certificate stage and is refused by the DOMAIN stage: HTTP 400 / InvalidArgument / "The request contains an invalid domain name." — entirely fixed text, no variable parts; the offending domain is not echoed. The SSL-certificate sentence ("The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain.") is the refusal of a DIFFERENT stage, reserved for a certificate that is absent, held outside the home Region, or not ISSUED — an imported self-signed certificate in the home Region is not that class. Hypothesis: the emulator's certificate stage treats a self-signed imported certificate as having no valid chain; the recording shows AWS does not refuse it there.

Emulator: the same request answers 400 / InvalidArgument / "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain." The status and the code are right; the message shows the request was stopped at the certificate stage, so the domain-validation refusal is unreachable for any tenant whose certificate was imported rather than requested. The positive controls in the same check pass: the tenant-only parent distribution is created by CreateDistributionWithTags, and ACM ImportCertificate returns a usable ARN.

Why: a client is told to fix a certificate that is already in the right Region, ISSUED and covering the domain, so the remediation AWS's message actually asks for — validate the domain, or supply ManagedCertificateRequest — is never surfaced. The emulator's two refusal stages have swapped which inputs reach them relative to the already-open opposite-direction defect in 20261227T000303Z-acm-cloudfront-createdistributiontenant-refuses-every-certificate-bearing-tenant.md, so no input now reaches the domain stage at all and the multi-tenant onboarding flow stays untestable in either direction.

Fix: the CreateDistributionTenant handler's validation ordering and certificate predicate in the cloudfront service. The certificate stage must accept a certificate that exists, resolves in the control plane's home Region and is ISSUED — including one created by ACM ImportCertificate — and pass such a request through to the domain stage, which emits the invalid-domain-name refusal for a domain that was never validated; neither refusal may persist a tenant.

Traces: cloudfront.list-domain-conflicts-detects-collision (line 195, after the parent distribution and the ACM import both succeed).

## Evidence
check_cloudfront_list_domain_conflicts_detects_collision.py, line 195, in run
    assert message == "The request contains an invalid domain name.", (
  AssertionError: expected the invalid-domain refusal, got "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain."

Expected (AWS/recorded): HTTP 400, InvalidArgument, Message = 'The request contains an invalid domain name.' — entirely fixed text, nothing taken from the request.
Actual (emulator):       HTTP 400, InvalidArgument, Message = "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain." — also entirely fixed text ('us-east-1' is CloudFront's fixed control-plane home Region, not an echoed value), but it is the previous stage's refusal.
The assertion on the error CODE passes (InvalidArgument), as does the 400 status; only the message — i.e. which validation stage answered — diverges.
Positive controls in the same check that pass: CreateDistributionWithTags builds the ConnectionMode=tenant-only parent with a TenantConfig ParameterDefinitions entry, and acm.ImportCertificate returns an ARN for a self-signed certificate whose SAN covers the requested domain.
Prior art: 20261216T212303Z-acm-cloudfront-createdistributiontenant-refuses-an-unusable-acm-certificate.md is marked fixed and introduced this sentence; 20261227T000303Z-acm-cloudfront-createdistributiontenant-refuses-every-certificate-bearing-tenant.md (open) records the opposite collapse.
Smithy: CreateDistributionTenant POST /2020-05-31/distribution-tenant (201); input {DistributionId required, Name required pattern ^[a-zA-Z0-9][a-zA-Z0-9-.]{1,126}[a-zA-Z0-9]$, Domains required, Customizations, ManagedCertificateRequest, ...}; errors AccessDenied(403), CNAMEAlreadyExists(409), EntityAlreadyExists(409), EntityLimitExceeded(400), EntityNotFound(404), InvalidArgument(400), InvalidAssociation(409), InvalidTagging(400).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. CreateDistributionWithTags with DistributionConfig {Enabled: true, ConnectionMode: 'tenant-only', TenantConfig.ParameterDefinitions: [{Name:'tenantName', Definition.StringSchema:{Comment:'tenant name', DefaultValue:'root', Required:false}}], one S3OriginConfig origin whose OriginPath is '/{{tenantName}}', DefaultCacheBehavior {TargetOriginId, ViewerProtocolPolicy:'allow-all', CachePolicyId:'658327ea-f89d-4fab-a63d-7e88639e58f6'}}. Note the distribution Id — this succeeds.
3. Generate a self-signed certificate whose CN and subjectAltName are '<unique-token>.example.com' and ACM ImportCertificate it (control plane home Region). Note the CertificateArn — this succeeds.
4. CreateDistributionTenant(DistributionId=<step 2>, Name=<unique tenant name>, Domains=[{Domain:'<unique-token>.example.com'}], Enabled=false, Customizations={Certificate:{Arn:<step 3>}}).
   Expected: 400 InvalidArgument / 'The request contains an invalid domain name.' (the domain stage refuses a domain never proven under DNS control).
   Observed: 400 InvalidArgument / "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain." (the certificate stage refuses first).
5. GetDistributionTenantByDomain(Domain='<unique-token>.example.com') must answer 404 EntityNotFound / 'The specified distribution tenant doesn't exist.' — no tenant may be left behind by either refusal.
