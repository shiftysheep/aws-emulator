Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudfront.tenant-certificate-outside-us-east-1-rejected acm__cloudfront.tenant-certificate-pending-validation-rejected
Issue-Key: acm__cloudfront.tenant-certificate-outside-us-east-1-rejected|run#10|AssertionError|assert got == EXPECTED, f"CreateDistributionTenant with that certificate answered {got!r}"
Issue-Key: acm__cloudfront.tenant-certificate-pending-validation-rejected|run#12|AssertionError|assert got == EXPECTED, f"CreateDistributionTenant with that certificate answered {got!r}"
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm__cloudfront: CreateDistributionTenant refuses an unusable ACM certificate with the invalid-domain message instead of the certificate message

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistributionTenant

## Description
Cause 1 of 1: the certificate check on CreateDistributionTenant is never reached — the domain check answers first, with its own message.
AWS: recorded behavior only. CreateDistributionTenant naming a CustomizedCertificate that CloudFront cannot use — one imported outside us-east-1, or one still PENDING_VALIDATION — is refused HTTP 400 InvalidArgument "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain." (entirely fixed text), and no tenant is created. The ordering is observable: the SAME request with a us-east-1, ISSUED certificate for the same domain gets past the certificate check and is then refused HTTP 400 InvalidArgument "The specified domain isn't valid. Specify a domain that was previously validated and try again."
Emulator: both the wrong-Region and the PENDING_VALIDATION certificate are refused HTTP 400 InvalidArgument "The request contains an invalid domain name." — an emulator-authored sentence that is neither of AWS's two messages, and it is served for a certificate fault, so the certificate gate is either absent or masked by a domain check that refuses everything.
Why: a client cannot tell a certificate problem from a domain-ownership problem — the two have different fixes (re-import in us-east-1 / wait for issuance vs. validate the domain) — and matching AWS's sentence fails.
Fix: the ViewerCertificate/CustomizedCertificate validation in the cloudfront CreateDistributionTenant handler, and the order of the certificate and domain checks.
Traces: acm__cloudfront.tenant-certificate-outside-us-east-1-rejected, acm__cloudfront.tenant-certificate-pending-validation-rejected.

## Evidence
Expected (400, 'InvalidArgument', "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain."); got (400, 'InvalidArgument', 'The request contains an invalid domain name.') — for both an ACM certificate imported in us-west-2 and a us-east-1 certificate still in PENDING_VALIDATION. The control leg (us-east-1 ISSUED certificate, same domain) must answer (400, 'InvalidArgument', "The specified domain isn't valid. Specify a domain that was previously validated and try again.").

## Steps to Reproduce
1. Import a certificate for <domain> into ACM in us-west-2 (and another in us-east-1); separately RequestCertificate <domain> in us-east-1 and leave it PENDING_VALIDATION.
2. CreateDistribution with a tenant-only configuration in us-east-1.
3. CreateDistributionTenant(DistributionId=<id>, Name=<name>, Domains=[{Domain: <domain>}], Customizations/ManagedCertificateRequest naming the us-west-2 certificate — then the PENDING_VALIDATION one — and read (status, code, message).
4. Repeat with the us-east-1 ISSUED certificate to observe the later domain-ownership refusal.
