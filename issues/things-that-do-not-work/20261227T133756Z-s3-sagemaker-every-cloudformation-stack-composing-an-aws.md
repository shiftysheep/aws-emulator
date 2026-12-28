Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.cfn-deploy-sagemaker-endpoint-config-s3-kms-negative s3__sagemaker.cfn-deploy-sagemaker-execution-role-trust-policy-positive s3__sagemaker.cfn-deploy-sagemaker-execution-role-trusts-s3-positive s3__sagemaker.cfn-deploy-sagemaker-missing-s3-bucket-policy-negative s3__sagemaker.cfn-deploy-sagemaker-model-s3-artifact-arn-resolution s3__sagemaker.cfn-deploy-sagemaker-model-s3-artifact-reference-positive s3__sagemaker.cfn-deploy-sagemaker-notebook-instance-s3-bucket-access-positive s3__sagemaker.cfn-deploy-sagemaker-notebook-instance-with-s3-role s3__sagemaker.cfn-deploy-sagemaker-role-missing-s3-trust-negative s3__sagemaker.cfn-deploy-sagemaker-role-without-s3-trust-negative s3__sagemaker.cfn-deploy-sagemaker-training-job-stack-positive s3__sagemaker.cfn-deploy-sagemaker-training-job-stack-s3-data-positive s3__sagemaker.cfn-stack-update-sagemaker-model-data-url-positive s3__sagemaker.deploy-cfn-sagemaker-bucket-policy-denies-role-negative s3__sagemaker.deploy-cfn-sagemaker-execution-role-trust-policy-positive s3__sagemaker.deploy-cfn-sagemaker-notebook-instance-role-s3-access-positive s3__sagemaker.deploy-cfn-sagemaker-role-missing-s3-permission-negative s3__sagemaker.deploy-cfn-sagemaker-training-job-s3-bucket-wiring-positive
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-endpoint-config-s3-kms-negative|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-execution-role-trust-policy-positive|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-execution-role-trusts-s3-positive|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-missing-s3-bucket-policy-negative|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-model-s3-artifact-arn-resolution|_deploy_cfn#7|AssertionError|raise AssertionError(
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-model-s3-artifact-reference-positive|_deploy_cfn#4|AssertionError|raise AssertionError(
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-notebook-instance-s3-bucket-access-positive|_deploy_cfn#6|AssertionError|raise AssertionError(
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-notebook-instance-with-s3-role|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-role-missing-s3-trust-negative|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-role-without-s3-trust-negative|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-training-job-stack-positive|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-training-job-stack-s3-data-positive|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.cfn-stack-update-sagemaker-model-data-url-positive|_deploy_cfn#5|AssertionError|raise AssertionError(
Issue-Key: s3__sagemaker.deploy-cfn-sagemaker-bucket-policy-denies-role-negative|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.deploy-cfn-sagemaker-execution-role-trust-policy-positive|_deploy_cfn#1|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.deploy-cfn-sagemaker-notebook-instance-role-s3-access-positive|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.deploy-cfn-sagemaker-role-missing-s3-permission-negative|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: s3__sagemaker.deploy-cfn-sagemaker-training-job-s3-bucket-wiring-positive|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 2396f6455a10da867f6627dcb8dc4f0da5d4ada9

# s3__sagemaker: every CloudFormation stack composing an AWS::S3::Bucket with SageMaker resources ends ROLLBACK_COMPLETE because the bucket's create is refused by a SigV4 'expecting us-east-1' Region gate

> _Note: this issue was identified against the code base at commit `2396f6455a10da867f6627dcb8dc4f0da5d4ada9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 18 failing checks.

Cause 1 of 1: the AWS::S3::Bucket resource in every stack of this service fails to create, because the emulator's S3 refuses the handler's CreateBucket whose SigV4 credential scope names the caller's own Region.
AWS: S3 authorizes a SigV4 request when the credential-scope Region equals the Region of the addressed bucket. CreateBucket against a Regional endpoint (LocationConstraint equal to that endpoint's Region) places the bucket there, so CloudFormation's AWS::S3::Bucket resource reaches CREATE_COMPLETE and the SageMaker resources that depend on it (AWS::SageMaker::Model, ::EndpointConfig, ::NotebookInstance, the training-job custom resource, and the IAM roles and bucket policies around them) are created in order, leaving the stack CREATE_COMPLETE. AuthorizationHeaderMalformed (HTTP 400, <Code>AuthorizationHeaderMalformed</Code>, message "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'" — fixed text with the two Regions taken from the request's credential scope and from the bucket's stored location) is AWS's answer ONLY when the two differ. Smithy: s3 CreateBucket carries no us-east-1-only constraint.
Emulator: the bucket row ends CREATE_FAILED with 'Resource handler returned message: "The authorization header is malformed; the region '<caller-region>' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)" (HandlerErrorCode: InvalidRequest)' and the whole stack settles ROLLBACK_COMPLETE, so no SageMaker resource in the stack is ever created and neither the positive wiring assertions nor the negative permission-boundary assertions can be evaluated.
Why: a client cannot deploy any SageMaker-on-S3 template against the emulator outside us-east-1 — model artifacts, endpoint configs, notebook instances and training jobs all sit behind a bucket that never creates — and the failure it is shown is an unrelated signing error rather than anything in its template.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison (the Region recorded for a bucket at create time and the comparison the request authorizer makes), plus CloudFormation's AWS::S3::Bucket resource handler that propagates it. Related open issue 20261227T121157Z-cloudformation-s3-every-s3-call-the-emulator-makes.md records the same cause, but its replay list carries only cloudformation__s3.* check ids, so none of the s3__sagemaker checks below are covered by it.
Traces: the 18 check ids listed under trace_ids; s3__sagemaker.cfn-deploy-sagemaker-model-s3-artifact-reference-positive is the one that reports the S3 reason text verbatim, the rest report only the resulting ROLLBACK_COMPLETE.

## Evidence
s3__sagemaker.cfn-deploy-sagemaker-model-s3-artifact-reference-positive:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: Stack ... failed to reach CREATE_COMPLETE after 3 attempts; last status ROLLBACK_COMPLETE; first failure reason: DataBucket (AWS::S3::Bucket): Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...)" (HandlerErrorCode: InvalidRequest)

s3__sagemaker.cfn-deploy-sagemaker-endpoint-config-s3-kms-negative, .cfn-deploy-sagemaker-execution-role-trust-policy-positive, .deploy-cfn-sagemaker-training-job-s3-bucket-wiring-positive and the remaining siblings:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: Stack <name> ended in ROLLBACK_COMPLETE

## Steps to Reproduce
In a Region other than us-east-1, CreateStack on any of this service's templates — a stack that declares an AWS::S3::Bucket together with an AWS::SageMaker::Model / ::EndpointConfig / ::NotebookInstance and its execution role. DescribeStackEvents shows the AWS::S3::Bucket row CREATE_FAILED with AuthorizationHeaderMalformed "expecting 'us-east-1'" and HandlerErrorCode InvalidRequest, and DescribeStacks reports ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
