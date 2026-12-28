Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda__s3.cdk-bucket-deployment-copies-sources-and-removes-them-on-delete cloudformation__lambda__s3.cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back
Issue-Key: cloudformation__lambda__s3|DescribeStacks|ValidationError
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__lambda__s3: `cdk deploy` of a BucketDeployment is refused at CreateChangeSet with 'S3 error: The authorization header is malformed ... expecting us-east-1' and leaves no stack

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
1 net-new root cause in this service.

Cause 1 of 1: after the CDK publishes its assets, CreateChangeSet's own read of the staged template is refused by the emulator's S3 Region gate.
AWS: S3 authorizes a SigV4 request whose credential scope Region matches the addressed bucket's Region, so the CDK's published template in a us-west-2 staging bucket is read successfully; `cdk deploy` creates the change set, executes it and the stack settles CREATE_COMPLETE, with the BucketDeployment custom resource copying its sources into the target bucket (and a deployment into a missing bucket failing the resource and rolling the stack back). `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: `cdk deploy` prints "creating CloudFormation changeset..." then "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html", exits 1, and DescribeStacks then answers ValidationError "Stack with id <name> does not exist" — so neither the copy-and-prune behaviour nor the missing-bucket failure is observable.
Why: no CDK BucketDeployment (the standard way to seed a bucket from a CDK app) can be deployed against the emulator outside us-east-1.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, plus CloudFormation's S3 client for TemplateURL fetches.
Traces: cloudformation__lambda__s3.cdk-bucket-deployment-copies-sources-and-removes-them-on-delete, cloudformation__lambda__s3.cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back

## Evidence
cdk-bucket-deployment-copies-sources-and-removes-them-on-delete:
  expected: `cdk deploy` exits 0 and the stack exists
  actual:   AssertionError: `cdk deploy` exited 1 and left no stack 'sim2real-cdkbd-700d151897bc' (ValidationError: Stack with id sim2real-cdkbd-700d151897bc does not exist); output tail ends "creating CloudFormation changeset...\nS3 error: The au..."

cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back:
  expected: `cdk deploy` exits 0 and the stack rolls back on the BucketDeployment resource
  actual:   AssertionError: `cdk deploy` exited 1 and left no stack 'sim2real-cdkbdgone-ae7dd0018eee'; output tail ends "creating CloudFormation changeset...\nS3..."

## Steps to Reproduce
1. Point the CDK at the emulator with region us-west-2 and a bootstrapped staging bucket.
2. `cdk deploy` a stack with aws_s3_deployment.BucketDeployment into a target bucket.
3. The CLI publishes the assets, then prints "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'" and exits 1; DescribeStacks reports the stack does not exist.
