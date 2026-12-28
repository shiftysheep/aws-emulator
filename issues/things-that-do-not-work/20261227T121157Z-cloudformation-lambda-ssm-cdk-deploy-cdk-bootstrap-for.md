Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda__ssm.cdk-aws-custom-resource-failed-sdk-call-fails-the-stack-unless-its-code-is-ignored cloudformation__lambda__ssm.cdk-aws-custom-resource-sdk-calls-put-then-delete-an-ssm-parameter cloudformation__lambda__ssm.cdk-custom-resource-lifecycle-wires-response-field-and-rejects-conflict
Issue-Key: cloudformation__lambda__ssm|DescribeStacks|ValidationError
Issue-Key: cloudformation__lambda__ssm.cdk-custom-resource-lifecycle-wires-response-field-and-rejects-conflict|_bootstrap#18|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService com.amazonaws.ssm#AmazonSSM
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__lambda__ssm: `cdk deploy`/`cdk bootstrap` for AwsCustomResource stacks are refused with 'S3 error: The authorization header is malformed ... expecting us-east-1'

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
1 net-new root cause in this service, grounded in 3 failing checks.

Cause 1 of 1: CloudFormation's own read of the CDK-published template (and the toolkit StagingBucket create) is refused by the emulator's S3 Region gate.
AWS: S3 authorizes a SigV4 request whose credential scope Region matches the addressed bucket's Region, so after `cdk deploy` publishes its template to the us-west-2 staging bucket CreateChangeSet reads it, the change set executes and the stack settles CREATE_COMPLETE; the AwsCustomResource then performs its SDK calls (PutParameter/DeleteParameter) and a failed SDK call fails the resource unless its error code is ignored. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the two Regions differ.
Emulator: `cdk deploy` prints "creating CloudFormation changeset..." then "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html", exits 1 and leaves no stack (DescribeStacks then answers ValidationError "Stack with id <name> does not exist"); where the check bootstraps first, the StagingBucket itself ends CREATE_FAILED with the same 400 message.
Why: AwsCustomResource — the CDK's escape hatch for arbitrary SDK calls during a deploy — cannot be used against the emulator outside us-east-1, and neither can the custom-resource response-field wiring and conflict refusal it drives.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, plus CloudFormation's S3 client for TemplateURL and the AWS::S3::Bucket resource handler.
Traces: cloudformation__lambda__ssm.cdk-aws-custom-resource-failed-sdk-call-fails-the-stack-unless-its-code-is-ignored, cloudformation__lambda__ssm.cdk-aws-custom-resource-sdk-calls-put-then-delete-an-ssm-parameter, cloudformation__lambda__ssm.cdk-custom-resource-lifecycle-wires-response-field-and-rejects-conflict

## Evidence
cdk-aws-custom-resource-sdk-calls-put-then-delete-an-ssm-parameter:
  expected: `cdk deploy` exits 0 and the stack exists
  actual:   AssertionError: `cdk deploy` exited 1 and left no stack 'sim2real-cdkawscr-c7b03ce69bae' (ValidationError: Stack with id ... does not exist); output tail "... creating CloudFormation changeset...\nS3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\n..."

cdk-custom-resource-lifecycle-wires-response-field-and-rejects-conflict:
  expected: `cdk bootstrap` for the qualifier exits 0
  actual:   exits 1 — StagingBucket (AWS::S3::Bucket) CREATE_FAILED with the same S3 400 message (HandlerErrorCode: InvalidRequest)

## Steps to Reproduce
1. Point the CDK at the emulator with region us-west-2.
2. `cdk deploy` a stack containing aws_cdk.custom_resources.AwsCustomResource that calls ssm:PutParameter on create and ssm:DeleteParameter on delete.
3. The CLI publishes assets, then prints the "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'" line and exits 1 with no stack created.
