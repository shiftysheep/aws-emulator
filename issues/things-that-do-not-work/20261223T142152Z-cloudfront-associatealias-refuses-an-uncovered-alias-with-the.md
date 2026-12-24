Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.associate-alias-to-multi-tenant-distribution-rejected cloudfront.op-contract-associate-alias
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.associate-alias-to-multi-tenant-distribution-rejected|run#11|AssertionError|assert got == (
Issue-Key: cloudfront.op-contract-associate-alias|run#11|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: b631268b01c47edcbb582d53e8d177cb283ff06c

# cloudfront AssociateAlias refuses an uncovered alias with the CNAME-certificate message instead of "The parameter Alias contains one or more parameters that are not valid."

> _Note: this issue was identified against the code base at commit `b631268b01c47edcbb582d53e8d177cb283ff06c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateAlias

## Description
Cause 1 of 1: AssociateAlias, called on a standard (non multi-tenant) distribution with an alias that is not currently associated with any distribution in the caller's account and that no certificate on the caller's distributions covers, is refused with the correct error class but the wrong message — the emulator emits CloudFront's generic "attach a trusted certificate" CNAME-requirements prose instead of the invalid-parameter message AWS returns for this refusal class.

Failing check ids for this cause: cloudfront.associate-alias-to-multi-tenant-distribution-rejected, cloudfront.op-contract-associate-alias.

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31) models AssociateAlias as PUT /2020-05-31/distribution/{TargetDistributionId}/associate-alias with required httpLabel TargetDistributionId and required httpQuery Alias, success code 200, and errors AccessDenied (403), IllegalUpdate (400), InvalidArgument (400), NoSuchDistribution (404), TooManyDistributionCNAMEs (400). The model does not carry error message text, so the message is recorded behavior only: for an Alias the caller cannot move (not held by a distribution in the account / not covered by a certificate on one), AWS answers HTTP 400 with error code InvalidArgument and the message "The parameter Alias contains one or more parameters that are not valid." That message is entirely fixed text for this refusal class — it names the member (Alias) and interpolates nothing from the request, so no part of it is a per-run value. For comparison, the sibling refusals this same pair of checks exercises are served correctly today: a nonexistent TargetDistributionId gives 404 NoSuchDistribution "The specified distribution does not exist." (fixed text, no interpolation) and a tenant-only target gives 400 InvalidArgument "You can't specify the Alias field for a multi-tenant distribution." — both of those assertions pass, which isolates the defect to this one message.

Emulator: the same call answers 400 InvalidArgument (correct code and status) with the message "To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements". That is CloudFront's message for the distinct CreateDistribution/UpdateDistribution refusal of an alias with no viewer certificate; it is not the AssociateAlias invalid-parameter message. The emulator appears to route the AssociateAlias alias check into the shared CNAME/certificate validation path and reuse that path's message. The emulator's non-message behavior is otherwise right: the refusal is a refusal, and the target distribution's Aliases list is left untouched (the no-side-effect assertion in both checks is reached only after the message assertion, but the preceding sibling refusals confirm the operation does not mutate on failure).

Why: a client that branches on the refusal reason reads the wrong cause. Both messages arrive under one code (InvalidArgument), so the message is the only discriminator between "this alias is not yours to move" and "this distribution's viewer certificate does not cover the alias". A caller or SDK-wrapper that matches the text — to decide whether to request/attach an ACM certificate versus to stop because the alias is not in the account, or to surface an operator-facing reason — is sent down the certificate-provisioning branch for an alias no certificate will ever fix. Assertion-on-message tests and log-scraping automation written against AWS also fail.

Fix: the AssociateAlias handler's alias validation in the cloudfront service crate. The alias-eligibility check for AssociateAlias must raise InvalidArgument carrying the invalid-parameter message for that member rather than delegating to (or sharing the message of) the distribution-config CNAME/viewer-certificate validator; keep the already-correct NoSuchDistribution and multi-tenant refusals and the existing no-mutation-on-failure behavior.

Traces: cloudfront.associate-alias-to-multi-tenant-distribution-rejected (asserts the standard-target refusal after the tenant-only refusal passes) and cloudfront.op-contract-associate-alias (asserts the same message as boundary 2, after boundary 1 NoSuchDistribution passes).

## Evidence
Check cloudfront.op-contract-associate-alias, boundary 2 (associate_alias on an existing standard distribution with an alias no certificate covers):
  AssertionError: expected message 'The parameter Alias contains one or more parameters that are not valid.', got 'To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements'
  (boundary 1 of the same check passed: NoSuchDistribution / 'The specified distribution does not exist.')

Check cloudfront.associate-alias-to-multi-tenant-distribution-rejected, standard-target leg:
  AssertionError: standard target answered ('InvalidArgument', 'To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements')
  Expected: ('InvalidArgument', 'The parameter Alias contains one or more parameters that are not valid.')
  (the multi-tenant leg of the same check passed: InvalidArgument / "You can't specify the Alias field for a multi-tenant distribution.")

Expected vs actual, summarized:
  status     400          vs 400          (matches)
  error code InvalidArgument vs InvalidArgument (matches)
  message    'The parameter Alias contains one or more parameters that are not valid.'
             vs the CNAME trusted-certificate requirements prose  (DIVERGES)

Smithy (com-amazonaws-cloudfront-cloudfront2020-05-31): AssociateAlias — PUT /2020-05-31/distribution/{TargetDistributionId}/associate-alias, code 200; input TargetDistributionId (httpLabel, required), Alias (httpQuery 'Alias', required); errors AccessDenied 403, IllegalUpdate 400, InvalidArgument 400, NoSuchDistribution 404, TooManyDistributionCNAMEs 400.

## Steps to Reproduce
1. CreateDistribution with a minimal standard config: Enabled false, one CustomOriginConfig origin (HTTPPort 80, HTTPSPort 443, OriginProtocolPolicy https-only), DefaultCacheBehavior targeting that origin with ViewerProtocolPolicy redirect-to-https and the managed CachingOptimized cache policy id 658327ea-f89d-4fab-a63d-7e88639e58f6. Note the returned distribution Id.
2. Pick an alias that is not associated with any distribution in the account and that no certificate on the account's distributions covers, e.g. a lowercase '<unique-token>.example.com'.
3. Call AssociateAlias(TargetDistributionId=<that distribution Id>, Alias=<that alias>).
4. Observe the refusal: status 400, code InvalidArgument, message = the 'To add an alternate domain name (CNAME) ... attach a trusted certificate ...' CNAME-requirements text. AWS answers 400 / InvalidArgument / 'The parameter Alias contains one or more parameters that are not valid.'
5. Control (passes today, shows the defect is message-only): call AssociateAlias with TargetDistributionId='EDFDVBD6EXAMPLE' -> 404 NoSuchDistribution 'The specified distribution does not exist.'; and against a tenant-only distribution (ConnectionMode 'tenant-only' with a TenantConfig ParameterDefinitions entry) -> 400 InvalidArgument "You can't specify the Alias field for a multi-tenant distribution."
6. GetDistributionConfig on the target and confirm the alias was not attached (no mutation on failure).
