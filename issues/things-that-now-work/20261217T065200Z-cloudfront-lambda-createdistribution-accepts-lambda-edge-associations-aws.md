Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__lambda.edge-association-arm64-version-rejected cloudfront__lambda.edge-association-environment-variables-version-rejected cloudfront__lambda.edge-association-version-outside-us-east-1-rejected
Issue-Key: cloudfront__lambda.edge-association-arm64-version-rejected|_refusal#32|AssertionError|raise AssertionError(f"the request was expected to be refused, but it was accepted: {answer!r}")
Issue-Key: cloudfront__lambda.edge-association-environment-variables-version-rejected|_refusal#32|AssertionError|raise AssertionError(f"the request was expected to be refused, but it was accepted: {answer!r}")
Issue-Key: cloudfront__lambda.edge-association-version-outside-us-east-1-rejected|_refusal#33|AssertionError|raise AssertionError(f"the request was expected to be refused, but it was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# cloudfront__lambda: CreateDistribution accepts Lambda@Edge associations AWS refuses (arm64 version, function with environment variables, function outside us-east-1)

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Three net-new causes, all in CloudFront's validation of DefaultCacheBehavior.LambdaFunctionAssociations. In every case the emulator accepted the CreateDistribution and answered a distribution (Id/ARN/Status InProgress) where AWS refuses the request.

Cause 1 of 3: an association naming a function version built for arm64 is accepted.
AWS: recorded behavior only — Lambda@Edge runs only x86_64 functions, and CreateDistribution refuses an association whose target version has Architectures ['arm64'] with an InvalidLambdaFunctionAssociation client error (HTTP 400); the message's fixed text names the invalid association and its variable part is the offending LambdaFunctionARN from the request.
Emulator: the request was accepted and a distribution created.
Fix: CreateDistribution's LambdaFunctionAssociations validation (resolve the target version and check its architecture).
Traces: cloudfront__lambda.edge-association-arm64-version-rejected

Cause 2 of 3: an association naming a version that has environment variables is accepted.
AWS: recorded behavior only — Lambda@Edge forbids environment variables on the associated version; CreateDistribution refuses with InvalidLambdaFunctionAssociation (HTTP 400), naming the offending LambdaFunctionARN.
Emulator: accepted, distribution created.
Fix: same validation path (resolve the version configuration and reject a non-empty Environment).
Traces: cloudfront__lambda.edge-association-environment-variables-version-rejected

Cause 3 of 3: an association naming a function outside us-east-1 is accepted.
AWS: recorded behavior only — Lambda@Edge accepts only functions in US East (N. Virginia); the Region in the LambdaFunctionARN is the contract, and an ARN in any other Region is refused with InvalidLambdaFunctionAssociation (HTTP 400).
Emulator: an association on `arn:aws:lambda:us-west-2:<account>:function:<name>:1` was accepted and a distribution created.
Fix: same validation path (compare the ARN's Region to us-east-1).
Traces: cloudfront__lambda.edge-association-version-outside-us-east-1-rejected

Why (all three): a distribution that cannot exist on AWS deploys green against the emulator, so Lambda@Edge misconfigurations are discovered only in production.

## Evidence
All three checks: `AssertionError: the request was expected to be refused, but it was accepted: {'Id': 'E...', 'ARN': 'arn:aws:cloudfront::<account>:distribution/E...', 'Status': 'InProgress', ... 'LambdaFunctionAssociations': {'Quantity': 1, 'Items': [{'LambdaFunctionARN': '<version arn>', 'EventType': 'viewer-request', ...}]}}` — for cause 3 the ARN recorded is in us-west-2 rather than us-east-1.

## Steps to Reproduce
1. PublishVersion of a Lambda function with Architectures ['arm64'] in us-east-1; CreateDistribution with that version in DefaultCacheBehavior.LambdaFunctionAssociations — AWS: 400 InvalidLambdaFunctionAssociation.
2. Same with a us-east-1 version that carries Environment.Variables — AWS: 400 InvalidLambdaFunctionAssociation.
3. Same with a version whose ARN is in us-west-2 — AWS: 400 InvalidLambdaFunctionAssociation.
