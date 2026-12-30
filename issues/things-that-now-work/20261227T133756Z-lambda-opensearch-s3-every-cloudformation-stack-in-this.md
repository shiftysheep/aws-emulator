Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__opensearch__s3.deploy-iam-role-trusts-s3-service-positive lambda__opensearch__s3.deploy-lambda-opensearch-s3-stack-positive lambda__opensearch__s3.deploy-lambda-role-missing-opensearch-policy-denied lambda__opensearch__s3.deploy-opensearch-domain-policy-restricts-lambda-denied lambda__opensearch__s3.deploy-s3-notification-lambda-opensearch-pipeline-positive
Issue-Key: lambda__opensearch__s3.deploy-iam-role-trusts-s3-service-positive|_deploy_cfn#7|AssertionError|raise AssertionError(
Issue-Key: lambda__opensearch__s3.deploy-lambda-opensearch-s3-stack-positive|_deploy_cfn#7|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: lambda__opensearch__s3.deploy-lambda-role-missing-opensearch-policy-denied|_deploy_cfn#9|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: lambda__opensearch__s3.deploy-opensearch-domain-policy-restricts-lambda-denied|_deploy_cfn#9|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: lambda__opensearch__s3.deploy-s3-notification-lambda-opensearch-pipeline-positive|_deploy_cfn#7|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.s3#AmazonS3
Issue-Commit: 2396f6455a10da867f6627dcb8dc4f0da5d4ada9

# lambda__opensearch__s3: every CloudFormation stack in this service ends ROLLBACK_COMPLETE because its AWS::S3::Bucket create is refused by a SigV4 'expecting us-east-1' Region gate

> _Note: this issue was identified against the code base at commit `2396f6455a10da867f6627dcb8dc4f0da5d4ada9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 5 failing checks.

Cause 1 of 1: the AWS::S3::Bucket resource of every stack in this service fails to create, because the emulator's S3 refuses the resource handler's CreateBucket whose SigV4 credential scope names the caller's own Region.
AWS: S3 authorizes a SigV4 request when the credential-scope Region equals the Region of the addressed bucket; CreateBucket against a Regional endpoint with LocationConstraint equal to that endpoint's Region places the bucket there, so AWS::S3::Bucket reaches CREATE_COMPLETE and the rest of the stack — the Lambda function, its execution role and policies, the OpenSearch domain and its access policy, and the S3 notification wiring — is created, leaving the stack CREATE_COMPLETE. AuthorizationHeaderMalformed (HTTP 400, <Code>AuthorizationHeaderMalformed</Code>, message "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'" — fixed text with the two Regions taken from the request's credential scope and the bucket's stored location) is AWS's answer ONLY when the two differ, and the compensating DeleteBucket on rollback is authorized the same way. Smithy: s3 CreateBucket carries no us-east-1-only constraint.
Emulator: the bucket row ends CREATE_FAILED with 'Resource handler returned message: "The authorization header is malformed; the region '<caller-region>' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)"; the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ... (HandlerErrorCode: InvalidRequest)', and the stack settles ROLLBACK_COMPLETE — so the positive pipeline checks never get a deployed pipeline and the negative permission checks never get the deny they are there to observe.
Why: no client can deploy an S3-to-Lambda-to-OpenSearch template against the emulator outside us-east-1, and the rollback it sees names a signing problem instead of anything in its template; the rollback also reports the bucket as undeletable, so the environment is left dirty.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison (the Region recorded for a bucket at create time and the comparison made by the request authorizer), plus CloudFormation's AWS::S3::Bucket resource handler that propagates it. Related open issue 20261227T121157Z-cloudformation-s3-every-s3-call-the-emulator-makes.md records the same cause but its replay list names only cloudformation__s3.* checks, so it does not cover these.
Traces: lambda__opensearch__s3.deploy-iam-role-trusts-s3-service-positive (the one reporting the S3 reason text verbatim), .deploy-lambda-opensearch-s3-stack-positive, .deploy-lambda-role-missing-opensearch-policy-denied, .deploy-opensearch-domain-policy-restricts-lambda-denied, .deploy-s3-notification-lambda-opensearch-pipeline-positive

## Evidence
lambda__opensearch__s3.deploy-iam-role-trusts-s3-service-positive:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: Stack ... ended in ROLLBACK_COMPLETE; reasons=['DestBucket: Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, ...)"; the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' ...' (HandlerErrorCode: InvalidRequest)]

lambda__opensearch__s3.deploy-lambda-opensearch-s3-stack-positive, .deploy-lambda-role-missing-opensearch-policy-denied, .deploy-opensearch-domain-policy-restricts-lambda-denied, .deploy-s3-notification-lambda-opensearch-pipeline-positive:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: Stack <name> ended in ROLLBACK_COMPLETE

## Steps to Reproduce
In a Region other than us-east-1, CreateStack on a template that declares an AWS::S3::Bucket together with an AWS::Lambda::Function, its IAM role and an AWS::OpenSearchService::Domain. DescribeStackEvents shows the bucket CREATE_FAILED with AuthorizationHeaderMalformed "expecting 'us-east-1'" and HandlerErrorCode InvalidRequest; DescribeStacks reports ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
