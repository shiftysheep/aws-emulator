Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-associate-alias cloudfront.associate-alias-to-multi-tenant-distribution-rejected cloudfront.deleted-published-connection-function-refused-in-both-stages
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.op-contract-associate-alias|run#11|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: cloudfront.associate-alias-to-multi-tenant-distribution-rejected|run#11|AssertionError|assert got == (
Issue-Key: cloudfront.deleted-published-connection-function-refused-in-both-stages|run#15|AssertionError|assert republish == ("EntityNotFound", _GONE), f"publish of the deleted function: {republish!r}"
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: c103ef703e98527afeeb3b785d0b1a13d8e56203

# cloudfront: 2 net-new refusal-wording causes — AssociateAlias serves the trusted-certificate paragraph for an invalid Alias, and PublishConnectionFunction judges If-Match before existence on a deleted function

> _Note: this issue was identified against the code base at commit `c103ef703e98527afeeb3b785d0b1a13d8e56203`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateAlias

## Description
2 causes.

Cause 1 of 2: AssociateAlias answers the CNAME/trusted-certificate paragraph for an Alias that is simply not a valid value, instead of AWS's invalid-parameter sentence.

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31) models AssociateAlias as PUT /2020-05-31/distribution/{TargetDistributionId}/associate-alias with input {TargetDistributionId @httpLabel required, Alias @httpQuery("Alias") required} and errors AccessDenied 403, IllegalUpdate 400, InvalidArgument 400, NoSuchDistribution 404, TooManyDistributionCNAMEs 400. The model does not word the messages, so the wording is recorded behavior only: when the Alias supplied is not a value CloudFront accepts for this operation (no certificate on any distribution in the account covers it, and the domain was never validated), AWS answers HTTP 400 / InvalidArgument / "The parameter Alias contains one or more parameters that are not valid." The whole sentence is fixed text; the only variable part is the offending input member name, here the literal member name Alias taken from the request. The trusted-certificate paragraph ("To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate ... #alternate-domain-names-requirements") belongs to a DIFFERENT refusal class and is not what this class produces. Both failing checks confirm the neighbouring classes the emulator does get right: the nonexistent target still answers NoSuchDistribution / "The specified distribution does not exist.", and a multi-tenant target still answers InvalidArgument / "You can't specify the Alias field for a multi-tenant distribution."

Emulator: the status (400) and code (InvalidArgument) are right, but the message is the trusted-certificate CNAME paragraph verbatim: 'To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements'. Every invalid-Alias refusal on this operation is therefore described as a certificate problem, in both the plain standard-distribution path and the standard-distribution control arm of the multi-tenant check.

Why: a client cannot tell the two refusal classes apart. Code that branches on the message is sent to request, import or attach a certificate when the defect is the Alias value itself, and any SDK error-mapping or assertion that matches AWS's fixed invalid-parameter sentence never matches. Operator-facing guidance points at the wrong remediation.

Fix: AssociateAlias's input validation / error construction in the cloudfront handler. The invalid-Alias path must raise InvalidArgument carrying AWS's "The parameter <member> contains one or more parameters that are not valid." template filled with the offending member name, and the trusted-certificate paragraph must stay reserved for the certificate-authorization refusal class.

Related but not covering: open issue 20261228T095054Z-cloudfront-associatealias-rejects-an-invalid-alias-with-the.md records the same wording defect from the WIRE corpus (key cloudfront|AssociateAlias|4xx->4xx|$.ErrorResponse.Error.Message); the behavioral replay did not mark these checks as owned by it, so they are filed here and that issue is named for cross-reference.

Traces: cloudfront.op-contract-associate-alias (fails at the Boundary-2 message assertion after NoSuchDistribution passes); cloudfront.associate-alias-to-multi-tenant-distribution-rejected (fails at the standard-target control arm, line 104, after the multi-tenant refusal passes).

Cause 2 of 2: PublishConnectionFunction validates If-Match before it checks that the connection function still exists, so re-publishing a DELETED function is refused as a stale ETag instead of as a missing entity.

AWS: Smithy models PublishConnectionFunction as POST /2020-05-31/connection-function/{Id}/publish with input {Id @httpLabel required @length(1,64), IfMatch @httpHeader("If-Match") required} and errors AccessDenied 403, EntityNotFound 404, InvalidArgument 400, InvalidIfMatchVersion 400, PreconditionFailed 412, UnsupportedOperation 400. The model does not word the messages, so the wording is recorded behavior only: once DeleteConnectionFunction has removed the function, both of its stages are gone and every subsequent operation naming that Id answers EntityNotFound (HTTP 404) with the fixed sentence "The specified connection function does not exist." — entirely fixed text, no variable parts. Existence is judged BEFORE the concurrency token: the ETag the caller holds was the correct one for the resource right up to the delete, and AWS still answers EntityNotFound, not an If-Match error. The same check shows the emulator already answers EntityNotFound with that exact sentence for GetConnectionFunction and DescribeConnectionFunction on both DEVELOPMENT and LIVE after the delete, so only the publish path orders its checks wrongly.

Emulator: PublishConnectionFunction(Id=<deleted id>, IfMatch=<the ETag read immediately before the delete>) answers 400 / InvalidIfMatchVersion / 'The If-Match version is missing or not valid for the resource.' The resource is gone, so there is no version to compare against; the handler reaches its If-Match comparison on a resolved-to-nothing entity and reports a token problem for a deleted resource.

Why: a client cannot distinguish "your ETag is stale, re-read and retry" from "this function no longer exists, stop retrying". Standard CloudFront client logic re-reads the resource and retries the publish on InvalidIfMatchVersion, which here loops against a function that will never come back, and the 400 status hides the 404 that a cleanup or idempotency path keys on.

Fix: the PublishConnectionFunction handler in the cloudfront service — resolve the connection function first and raise EntityNotFound (404) with "The specified connection function does not exist." when neither stage exists, and only evaluate the If-Match header against an entity that was actually found.

Traces: cloudfront.deleted-published-connection-function-refused-in-both-stages (line 87, after the post-delete Get/Describe refusals on both stages pass).

## Evidence
Cause 1 of 2 — AssociateAlias invalid-Alias message.
  check_cloudfront_op_contract_associate_alias.py, line 34, in run
    assert message == expected, f"expected message {expected!r}, got {message!r}"
  AssertionError: expected message 'The parameter Alias contains one or more parameters that are not valid.', got 'To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements'

  check_cloudfront_associate_alias_to_multi_tenant_distribution_rejected.py, line 104, in run
    assert got == (...)
  AssertionError: standard target answered ('InvalidArgument', 'To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements')

  Expected (AWS/recorded): HTTP 400, InvalidArgument, Message = 'The parameter Alias contains one or more parameters that are not valid.'
  Actual (emulator):       HTTP 400, InvalidArgument, Message = the trusted-certificate CNAME paragraph.
  Status and error code agree; only the message diverges. Fixed text: the whole sentence 'The parameter <member> contains one or more parameters that are not valid.'; variable part: the input member name ('Alias') from the request.
  Correct neighbours in the same checks: NoSuchDistribution / 'The specified distribution does not exist.' for TargetDistributionId=EDFDVBD6EXAMPLE, and InvalidArgument / "You can't specify the Alias field for a multi-tenant distribution." for a ConnectionMode=tenant-only target.
  Smithy: AssociateAlias input {TargetDistributionId @httpLabel required, Alias @httpQuery("Alias") required}; errors AccessDenied(403), IllegalUpdate(400), InvalidArgument(400), NoSuchDistribution(404), TooManyDistributionCNAMEs(400).

Cause 2 of 2 — PublishConnectionFunction on a deleted function.
  check_cloudfront_deleted_published_connection_function_refused_in_both_stages.py, line 87, in run
    assert republish == ("EntityNotFound", _GONE), f"publish of the deleted function: {republish!r}"
  AssertionError: publish of the deleted function: ('InvalidIfMatchVersion', 'The If-Match version is missing or not valid for the resource.')

  Expected (AWS/recorded): HTTP 404, EntityNotFound, Message = 'The specified connection function does not exist.' (entirely fixed text)
  Actual (emulator):       HTTP 400, InvalidIfMatchVersion, Message = 'The If-Match version is missing or not valid for the resource.'
  Both the status class, the error code and the message diverge.
  Positive controls in the same check that PASS: after the delete, GetConnectionFunction and DescribeConnectionFunction answer EntityNotFound / 'The specified connection function does not exist.' for Stage=DEVELOPMENT and Stage=LIVE, so only the publish path's check ordering is wrong.
  Smithy: PublishConnectionFunction input {Id @httpLabel required @length(1,64), IfMatch @httpHeader("If-Match") required}; errors AccessDenied(403), EntityNotFound(404), InvalidArgument(400), InvalidIfMatchVersion(400), PreconditionFailed(412), UnsupportedOperation(400).

## Steps to Reproduce
Cause 1 of 2 (AssociateAlias):
1. Clone the repo and boot the emulator built from it.
2. CreateDistribution with a minimal config (Enabled=false, one CustomOriginConfig origin, DefaultCacheBehavior using managed cache policy 658327ea-f89d-4fab-a63d-7e88639e58f6, no Aliases) and note its Id.
3. Control: AssociateAlias(TargetDistributionId='EDFDVBD6EXAMPLE', Alias='<anything>.example.com'). Expect and observe 404 NoSuchDistribution / 'The specified distribution does not exist.' — this passes.
4. AssociateAlias(TargetDistributionId=<the distribution from step 2>, Alias='<unique-token>.example.com') — an alias no certificate in the account covers.
   Expected: 400 InvalidArgument / 'The parameter Alias contains one or more parameters that are not valid.'
   Observed: 400 InvalidArgument / the trusted-certificate CNAME paragraph.
5. GetDistributionConfig(Id=<distribution>) confirms the alias was not attached (no state defect, message only).
6. Repeat step 4 against a ConnectionMode=tenant-only distribution to see the multi-tenant refusal is correct, confirming the defect is confined to the invalid-Alias class.

Cause 2 of 2 (PublishConnectionFunction):
1. CreateConnectionFunction(Name=<alphanumeric name>, ConnectionFunctionConfig={Comment, Runtime:'cloudfront-js-2.0'}, ConnectionFunctionCode=<a connectionHandler that calls connection.allow()>). Note Id and ETag.
2. PublishConnectionFunction(Id, IfMatch=<that ETag>); confirm ConnectionFunctionSummary.Stage == 'LIVE' and GetConnectionFunction(Identifier=Id, Stage='LIVE') serves the published code.
3. etag = DescribeConnectionFunction(Identifier=Id).ETag; DeleteConnectionFunction(Id, IfMatch=etag).
4. Confirm GetConnectionFunction / DescribeConnectionFunction for Stage=DEVELOPMENT and Stage=LIVE each answer EntityNotFound / 'The specified connection function does not exist.' — these pass today.
5. PublishConnectionFunction(Id, IfMatch=etag).
   Expected: 404 EntityNotFound / 'The specified connection function does not exist.'
   Observed: 400 InvalidIfMatchVersion / 'The If-Match version is missing or not valid for the resource.'
