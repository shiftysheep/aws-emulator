Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-distribution-alias-association-error
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-distribution-alias-association-error cloudfront-get-public-key-wrong-resource-type-id-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|AssociateAlias|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|GetPublicKey|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# CloudFront refusals answer generic sentences instead of AWS's error messages

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateAlias

## Description
Two CloudFront refusals return the correct HTTP status and error code but a generic sentence of the emulator's own choosing in place of AWS's message for that error class.

Cause 1 of 2: AssociateAlias refused because the target distribution has no trusted certificate covering the alias (PUT /2020-05-31/distribution/{TargetDistributionId}/associate-alias, 400).
AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31): AssociateAlias takes required `TargetDistributionId` (@httpLabel) and required `Alias` (@httpQuery), and its modelled client errors are AccessDenied (403), IllegalUpdate (400), InvalidArgument (400), NoSuchDistribution (404) and TooManyDistributionCNAMEs (400); the operation doc points at "prerequisites that you must complete" for the target distribution (CNAMEs.html#alternate-domain-names-move). Recorded behavior: AWS answers 400 with the error code the emulator already returns and the message "To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements" — that sentence is entirely fixed text for this refusal class: it interpolates nothing from the request (no alias, no distribution id).
Emulator: ErrorResponse.Error.Message is "The parameter Alias contains one or more parameters that are not valid." — AWS's generic malformed-parameter sentence (fixed text "The parameter ", the member name `Alias` from the request, fixed text " contains one or more parameters that are not valid."), which is the wrong error class: the alias here is well formed, it is the missing trusted certificate that blocks the association.

Cause 2 of 2: GetPublicKey called with an Id that is not in the public-key id form (here the id of an existing key group) (GET /2020-05-31/public-key/{Id}, 404).
AWS: Smithy: GetPublicKey's only modelled client errors are AccessDenied (403) and NoSuchPublicKey (404), and `Id` is an unconstrained @httpLabel string. Recorded behavior: AWS answers 404 with the code the emulator already returns and the fixed message "Id format is invalid" — four fixed words, nothing interpolated; AWS reserves "The specified CloudFront public key does not exist." for an Id that has the public-key form but names no key.
Emulator: ErrorResponse.Error.Message is "The specified CloudFront public key does not exist." for the wrong-form Id, i.e. it collapses both refusals onto the resource-absent sentence and never produces the format sentence. Note the open behavioral issue 20261226T012321Z-cloudfront-getpublickey-s-nosuchpublickey-message-is-id-format.md asserts the inverse of this mapping and does not carry this replay key; the recorded wire response is the authority here — for an Id of another resource type's form AWS says "Id format is invalid".

Why: an operator or client that reads or branches on the service message is told the wrong thing about why the call failed. For AssociateAlias it is told its `Alias` parameter is malformed, so the actual remediation — attaching an ACM certificate that validates authorization for the domain — is nowhere in the response, and retry/validation logic keyed on AWS's documented sentence never fires. For GetPublicKey, message-based branching that distinguishes "you passed something that is not a public-key id" from "that public key is gone" picks the wrong branch (e.g. create-on-missing logic recreates a key for what was really a caller-side id mix-up).

Fix: the two refusal paths in the CloudFront service crate — the AssociateAlias handler's certificate/alias-authorization precondition must carry AWS's fixed CNAME-requirements sentence rather than falling through the generic invalid-parameter message builder; GetPublicKey's not-found path must keep its id-format branch separate from its lookup-miss branch, emitting "Id format is invalid" for a non-conforming Id and "The specified CloudFront public key does not exist." only for a conforming-but-absent one. Statuses (400/404) and error codes are already right and must not change.

Traces: cloudfront-distribution-alias-association-error#task#2 (AssociateAlias), cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3 (GetPublicKey).

## Evidence
Replay of simparity-wire-aws-v1:

1) AssociateAlias, cloudfront-distribution-alias-association-error#task#2, status 400 vs 400 (code matched), verdict mismatch:
   $.ErrorResponse.Error.Message: expected 'To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements'
                                  got      'The parameter Alias contains one or more parameters that are not valid.'

2) GetPublicKey, cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3, status 404 vs 404 (code matched), verdict mismatch:
   $.ErrorResponse.Error.Message: expected 'Id format is invalid'
                                  got      'The specified CloudFront public key does not exist.'

Only the message member diverges in both clusters; status and error code agree, so the defect is isolated to the sentence each refusal path builds.

## Steps to Reproduce
1. Boot the emulator; point a cloudfront client at it.
2. CreateDistribution with no ViewerCertificate covering an alias, then cf.associate_alias(TargetDistributionId=<that distribution>, Alias=<a domain not covered by a trusted certificate>). Inspect the 400 ErrorResponse: Error.Message is 'The parameter Alias contains one or more parameters that are not valid.' instead of AWS's fixed CNAME-requirements sentence.
3. cf.create_public_key(...) -> key id; cf.create_key_group(KeyGroupConfig={Name:<name>, Items:[key id]}) -> group id (a different id form).
4. cf.get_public_key(Id=<group id>) -> 404 NoSuchPublicKey whose Error.Message is 'The specified CloudFront public key does not exist.' instead of AWS's 'Id format is invalid'.
5. Or replay fixtures cloudfront-distribution-alias-association-error (task#2) and cloudfront-get-public-key-wrong-resource-type-id-rejected (task#3).
