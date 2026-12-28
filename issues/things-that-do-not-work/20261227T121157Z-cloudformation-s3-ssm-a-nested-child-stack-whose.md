Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__ssm.cfn-nested-stack-in-place-parameter-update-reaches-child-resource-then-not-found
Issue-Key: cloudformation__s3__ssm.cfn-nested-stack-in-place-parameter-update-reaches-child-resource-then-not-found|_expect#17|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__s3__ssm: a nested child stack whose TemplateURL is an S3 object fails CREATE with 'S3 error: The authorization header is malformed ... expecting us-east-1', rolling the parent back

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: the AWS::CloudFormation::Stack child resource cannot fetch its template from S3.
AWS: an AWS::CloudFormation::Stack child whose TemplateURL names an object in a bucket in the stack's own Region is fetched with the service's credentials and the child reaches CREATE_COMPLETE, so the parent reaches CREATE_COMPLETE and a later in-place Parameters update propagates to the child's resource. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: the Child row is CREATE_FAILED with reason "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html" and the parent ends ROLLBACK_COMPLETE, so the nested parameter-propagation behaviour is never exercised.
Why: nested stacks are unusable against the emulator outside us-east-1 — the single most common CloudFormation composition pattern never deploys.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, plus the S3 client the AWS::CloudFormation::Stack handler uses for TemplateURL.
Traces: cloudformation__s3__ssm.cfn-nested-stack-in-place-parameter-update-reaches-child-resource-then-not-found

## Evidence
cfn-nested-stack-in-place-parameter-update-reaches-child-resource-then-not-found:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: stack ended 'ROLLBACK_COMPLETE' (None), expected 'CREATE_COMPLETE'; failed events: [('Child', 'CREATE_FAILED', "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html")]

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateBucket (no LocationConstraint); PutObject a child template declaring an AWS::SSM::Parameter driven by a template Parameter.
3. CreateStack on a parent template whose only resource is an AWS::CloudFormation::Stack with TemplateURL pointing at that object.
4. Wait: the parent ends ROLLBACK_COMPLETE and DescribeStackEvents shows the Child CREATE_FAILED with the 'S3 error: The authorization header is malformed' reason.
