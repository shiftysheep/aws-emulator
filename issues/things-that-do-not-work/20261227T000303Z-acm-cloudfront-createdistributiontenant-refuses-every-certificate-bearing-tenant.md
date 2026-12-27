Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudfront.tenant-certificate-outside-us-east-1-rejected acm__cloudfront.tenant-certificate-pending-validation-rejected
Issue-Key: acm__cloudfront.tenant-certificate-outside-us-east-1-rejected|run#10|AssertionError|assert got == EXPECTED, f"CreateDistributionTenant with that certificate answered {got!r}"
Issue-Key: acm__cloudfront.tenant-certificate-pending-validation-rejected|run#12|AssertionError|assert got == EXPECTED, f"CreateDistributionTenant with that certificate answered {got!r}"
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 34c4026a07cdda1bd00efd288e7a50ea468e48ca

# acm__cloudfront: CreateDistributionTenant refuses every certificate-bearing tenant with the catch-all "The request contains an invalid domain name." instead of the SSL-certificate and unvalidated-domain refusals

> _Note: this issue was identified against the code base at commit `34c4026a07cdda1bd00efd288e7a50ea468e48ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistributionTenant

## Description
1 cause.

Cause 1 of 1: CreateDistributionTenant does not evaluate the certificate named in Customizations.Certificate.Arn at all. Every tenant create carrying a syntactically well-formed, multi-label domain is refused with one catch-all message about the domain, so neither the certificate check nor the later domain-ownership check is ever reached.

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31) models CreateDistributionTenant POST /2020-05-31/distribution-tenant with input members DistributionId (required), Name (required, pattern ^[a-zA-Z0-9][a-zA-Z0-9-.]{1,126}[a-zA-Z0-9]$), Domains (required) and Customizations, and errors AccessDenied 403, CNAMEAlreadyExists 409, EntityAlreadyExists 409, EntityLimitExceeded 400, EntityNotFound 404, InvalidArgument 400, InvalidAssociation 409, InvalidTagging 400. The model does not word the individual InvalidArgument messages, so the required wording is recorded behavior only, per the recorded responses these checks assert against:
  * A tenant naming an ACM certificate held OUTSIDE us-east-1, or a us-east-1 certificate still PENDING_VALIDATION, is refused 400 / InvalidArgument / "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain." — this sentence is entirely fixed text with no variable parts; "us-east-1" is the fixed home Region of CloudFront's control plane, not a value echoed from the request.
  * The SAME request with an ISSUED us-east-1 certificate covering the domain passes the certificate check and is then refused at the domain-ownership check, 400 / InvalidArgument / "The specified domain isn't valid. Specify a domain that was previously validated and try again." — also entirely fixed text.
  * Neither refusal leaves a tenant behind, and the same name/domain supplied with ManagedCertificateRequest={ValidationTokenHost: self-hosted} instead is created and reads back with that domain.
The two refusals are ordered: the certificate is judged first, the domain's validation state second, and the two are distinguishable by message.

Emulator: both calls answer 400 / InvalidArgument / "The request contains an invalid domain name." — the wording CloudFront reserves for a MALFORMED domain — for the domain shop.<token>.example.com, which is well formed. The certificate ARN's Region and the certificate's Status are never consulted: a us-west-2 ARN and a PENDING_VALIDATION us-east-1 ARN are refused identically, and an ISSUED us-east-1 ARN would be refused with the same sentence, so the certificate stage and the domain-ownership stage collapse into one unconditional domain-syntax rejection.

Why: a client cannot tell why its tenant was refused. Code that branches on the message — retry after the certificate finishes validating, re-import the certificate into us-east-1, or start domain validation — reads "invalid domain name" and concludes the domain it supplied is malformed, so it rewrites or abandons a domain that is in fact acceptable and never performs the remediation AWS's message asks for. The multi-tenant onboarding flow (request/import certificate -> create tenant -> validate domain) becomes untestable because every stage reports the same failure.

Fix: the CreateDistributionTenant handler's validation. It needs the certificate stage (resolve Customizations.Certificate.Arn, require the ARN's Region to be us-east-1 and the certificate to exist and be ISSUED, otherwise emit the SSL-certificate sentence), then the domain-ownership stage (emit the previously-validated-domain sentence), with the malformed-domain sentence restricted to domains that are actually malformed; on either refusal no tenant may be persisted.

Traces: acm__cloudfront.tenant-certificate-outside-us-east-1-rejected (fails at the first _refusal with the us-west-2 certificate); acm__cloudfront.tenant-certificate-pending-validation-rejected (fails at the first _refusal with the PENDING_VALIDATION us-east-1 certificate). The same catch-all message is observed from a different entry point in cloudfront.op-contract-get-distribution-tenant-by-domain, filed separately under the cloudfront heading.

## Evidence
Expected (both checks): CreateDistributionTenant answers (400, 'InvalidArgument', "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain."), then with an ISSUED us-east-1 certificate (400, 'InvalidArgument', "The specified domain isn't valid. Specify a domain that was previously validated and try again.").

Actual (both checks): (400, 'InvalidArgument', 'The request contains an invalid domain name.')

  check_acm__cloudfront_tenant_certificate_outside_us_east_1_rejected.py, line 59, in run
    assert got == EXPECTED, f"CreateDistributionTenant with that certificate answered {got!r}"
  AssertionError: CreateDistributionTenant with that certificate answered (400, 'InvalidArgument', 'The request contains an invalid domain name.')

  check_acm__cloudfront_tenant_certificate_pending_validation_rejected.py, line 65, in run
    assert got == EXPECTED, f"CreateDistributionTenant with that certificate answered {got!r}"
  AssertionError: CreateDistributionTenant with that certificate answered (400, 'InvalidArgument', 'The request contains an invalid domain name.')

The HTTP status (400) and the error code (InvalidArgument) match AWS; only the message diverges, and it diverges identically for a certificate in the wrong Region, a certificate pending validation, and a valid certificate with an unvalidated domain — three distinct AWS refusals.

## Steps to Reproduce
1. In us-east-1, create a tenant-only distribution: CreateDistribution with ConnectionMode=tenant-only, one CustomOriginConfig origin, DefaultCacheBehavior using managed cache policy 658327ea-f89d-4fab-a63d-7e88639e58f6, ViewerCertificate={CloudFrontDefaultCertificate:true}.
2. Case A (wrong Region): ACM ImportCertificate of a self-signed certificate for shop.<token>.example.com in us-west-2; confirm DescribeCertificate reads ISSUED/IMPORTED.
   Case B (pending): ACM RequestCertificate(DomainName=shop.<token>.example.com, ValidationMethod=DNS) in us-east-1; confirm DescribeCertificate reads PENDING_VALIDATION/AMAZON_ISSUED.
3. Call CreateDistributionTenant(DistributionId=<dist>, Name=<token>-shop, Domains=[{Domain: shop.<token>.example.com}], Customizations={Certificate:{Arn:<that ARN>}}).
   Expected 400 InvalidArgument "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain."; observed 400 InvalidArgument "The request contains an invalid domain name."
4. Repeat step 3 with a certificate IMPORTED in us-east-1 for the same domain (ISSUED). Expected 400 InvalidArgument "The specified domain isn't valid. Specify a domain that was previously validated and try again."; observed the same catch-all message.
5. ListDistributionTenants(AssociationFilter={DistributionId:<dist>}) must not list the refused name.
6. Repeat with ManagedCertificateRequest={ValidationTokenHost:'self-hosted'} and no Customizations: the tenant must be created and GetDistributionTenant must read back exactly that domain.
