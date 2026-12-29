Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-associate-alias-error-path
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-associate-alias-error-path cloudfront-domain-and-alias-association-error-paths
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|AssociateAlias|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 7e7da31a0ee218f13aecb4e4886048a1a065ebff

# CloudFront AssociateAlias rejects an invalid Alias with the trusted-certificate sentence instead of AWS's InvalidArgument message

> _Note: this issue was identified against the code base at commit `7e7da31a0ee218f13aecb4e4886048a1a065ebff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateAlias

## Description
Cause 1 of 1: AssociateAlias's invalid-Alias refusal carries the wrong error message.

AWS: AssociateAlias (Smithy: PUT /2020-05-31/distribution/{TargetDistributionId}/associate-alias, input members TargetDistributionId @httpLabel required and Alias @httpQuery("Alias") required; modeled errors AccessDenied 403, IllegalUpdate 400, InvalidArgument 400, NoSuchDistribution 404, TooManyDistributionCNAMEs 400; InvalidArgument doc "An argument is invalid."). When the Alias query parameter is not a value CloudFront accepts for this operation, AWS answers HTTP 400 with an ErrorResponse whose Error.Message is the fixed sentence "The parameter Alias contains one or more parameters that are not valid." — the whole sentence is fixed text, and the only variable part is the member name ("Alias") taken from the request's offending input member. Recorded behavior confirms the 400 status and this message for the fixture's invalid-alias step.

Emulator: the emulator returns the right status (400) and the right error code — the replay reports only $.ErrorResponse.Error.Message as the diverging key — but the message body is the CNAME/certificate-authorization paragraph: "To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements". That text belongs to the separate class of refusal where an otherwise well-formed alternate domain name is not covered by a trusted certificate; it is served here for a malformed/invalid Alias argument, so every invalid-argument refusal on this operation is described as a certificate problem.

Why: a client cannot tell the two refusal classes apart. Code that branches on the message — retrying after attaching/validating a certificate, or surfacing guidance to an operator — is sent to fix a certificate when the actual defect is the Alias value itself, and an invalid-argument assertion in a test or SDK error-mapping layer that matches AWS's fixed sentence never matches.

Fix: AssociateAlias's input validation / error construction in the cloudfront handler — the invalid-Alias path must raise InvalidArgument with AWS's "The parameter <member> contains one or more parameters that are not valid." template filled with the offending member name, and must keep the trusted-certificate paragraph reserved for the certificate-authorization refusal. This is a distinct operation and message from the already-open message-fidelity issue 20261226T012321Z-cloudfront-getpublickey-s-nosuchpublickey-message-is-id-format.md, which covers GetPublicKey's NoSuchPublicKey text only and does not cover AssociateAlias.

Traces: cloudfront-associate-alias-error-path#task#2 (representative) and cloudfront-domain-and-alias-association-error-paths#task#2 (same cluster).

## Evidence
Divergence key service=cloudfront|AssociateAlias|status=400->400|keys=$.ErrorResponse.Error.Message, verdict mismatch, affected_count 2.
Expected (AWS/recorded): HTTP 400, $.ErrorResponse.Error.Message = 'The parameter Alias contains one or more parameters that are not valid.'
Actual (emulator): HTTP 400, $.ErrorResponse.Error.Message = 'To add an alternate domain name (CNAME) to a CloudFront distribution, you must attach a trusted certificate that validates your authorization to use the domain name. For more details, see: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements'
Status and error code agree; only the message diverges. Fixed text: the entire sentence 'The parameter <member> contains one or more parameters that are not valid.'; variable part: the input member name ('Alias') from the request.
Smithy: AssociateAlias input {TargetDistributionId @httpLabel required, Alias @httpQuery("Alias") required}; errors AccessDenied(403), IllegalUpdate(400), InvalidArgument(400), NoSuchDistribution(404), TooManyDistributionCNAMEs(400).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay wire fixture cloudfront-associate-alias-error-path, step task#2 (also reproduced by cloudfront-domain-and-alias-association-error-paths#task#2): PUT /2020-05-31/distribution/{TargetDistributionId}/associate-alias?Alias=<an Alias value CloudFront rejects as invalid>.
3. Observe the response is HTTP 400 as expected, but ErrorResponse/Error/Message is the trusted-certificate CNAME paragraph.
4. Expected: ErrorResponse/Error/Message = 'The parameter Alias contains one or more parameters that are not valid.'
