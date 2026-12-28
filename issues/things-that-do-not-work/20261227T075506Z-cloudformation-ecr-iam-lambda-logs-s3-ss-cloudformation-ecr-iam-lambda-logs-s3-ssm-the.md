Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-legacy-upgrade-in-use-retains-old-bucket-redeploys-from-new
Issue-Key: cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-legacy-upgrade-in-use-retains-old-bucket-redeploys-from-new|_bootstrap#15|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# cloudformation__ecr__iam__lambda__logs__s3__ssm: the AWS::S3::Bucket handler's own S3 call is refused with AuthorizationHeaderMalformed (region 'us-west-2' wrong, expecting 'us-east-1'), so the CDK toolkit StagingBucket fails and `cdk bootstrap` exits 1

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
This issue carries ONE net-new root cause under the cloudformation__ecr__iam__lambda__logs__s3__ssm heading, grounded in the single failing check in trace_ids. The replay marked it neither ALREADY FILED nor OWNED (the four sibling cdk-bootstrap checks under this heading ARE marked OWNED by 20261130T123411Z-cloudformation-iam-2-causes-the-aws-managed-policy.md; this one is not, and its failure is this cause, not that one).

Cause 1 of 1: provisioning an AWS::S3::Bucket resource fails because the S3 call the resource handler makes is refused with HTTP 400 AuthorizationHeaderMalformed, 'The authorization header is malformed; the region <signed region> is wrong; expecting <other region>'. CloudFormation therefore reports the resource failed with HandlerErrorCode InvalidRequest, and the CDK toolkit stack cannot be created or updated.

AWS: recorded behavior only — AWS::S3::Bucket is a CloudFormation resource type, not a member of any Smithy shape; the CloudFormation model describes CreateStack/UpdateStack/DescribeStackEvents but says nothing about resource provisioning. `cdk bootstrap` deploys the CDKToolkit stack whose StagingBucket (AWS::S3::Bucket, BucketName supplied by the CDK template) is created in the account's bootstrap region and the stack reaches CREATE_COMPLETE/UPDATE_COMPLETE; the CLI exits 0. S3's AuthorizationHeaderMalformed is a genuine AWS error, but AWS raises it only when a request's SigV4 credential scope names a region other than the addressed bucket's own region — never for a bucket created and addressed through the same regional endpoint.

Emulator: `cdk bootstrap --bootstrap-bucket-name <name>` exits 1. The CLI output names the failing resource and relays CloudFormation's reason verbatim: `<toolkit stack>/StagingBucket (AWS::S3::Bucket StagingBucket) Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)`, with deploymentErrorCode 'S3Bucket:InvalidRequest'. In that reason the fixed text is the S3 error class and sentence "The authorization header is malformed; the region '<scope region>' is wrong; expecting '<expected region>'" plus the SDK trailer; the two region names, the request ids and the request token are variable (here the region the emulator serves, us-west-2, against a hard-wired us-east-1). The same refusal, verbatim, also breaks the CodePipeline S3-source read under the codepipeline__ecr heading in this same replay, which is what points at S3's authentication path rather than at anything CDK-specific. Hypothesis: the S3 front end validates the credential-scope region of this internally-issued request against a default us-east-1 (or the bucket's recorded location is us-east-1 whatever endpoint created it) instead of the region the emulator serves.

Why: no stack that contains an S3 bucket can be deployed, and since every CDK application needs the toolkit's StagingBucket, the whole CDK surface (bootstrap, asset publishing, `cdk deploy`) is unreachable on this emulator. The legacy-to-new-style bootstrap upgrade this check exercises — retain the old bucket, redeploy assets from the new one — cannot be observed at all.

Fix: the S3 request-authentication path that checks the SigV4 credential-scope region (accept the region the emulator serves / the bucket's actual location), and/or the region the internal S3 client used by the CloudFormation AWS::S3::Bucket resource handler signs for. The CloudFormation side is only relaying the refusal.

Traces: cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-legacy-upgrade-in-use-retains-old-bucket-redeploys-from-new, as an example.

## Evidence
cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-legacy-upgrade-in-use-retains-old-bucket-redeploys-from-new — AssertionError: `cdk bootstrap --bootstrap-bucket-name <name>` exited 1, expected 0; output tail: "... deploymentErrorCode: 'S3Bucket:InvalidRequest' } Resource updates failed: <toolkit stack>/StagingBucket (AWS::S3::Bucket StagingBucket) Resource handler returned message: \"The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ...\" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)".
Expected: the bootstrap command exits 0 and the toolkit stack settles complete with its StagingBucket created.
Corroboration that the cause is S3-side and not CDK-side: the same AuthorizationHeaderMalformed sentence is the summary/errorDetails of the failed CodePipeline S3 source action in codepipeline__ecr.v1-pipeline-with-ecr-build-and-publish-action-rejected in this same replay.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-legacy-upgrade-in-use-retains-old-bucket-redeploys-from-new.
2. Minimal repro without CDK: CreateStack with TemplateBody {"Resources": {"StagingBucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique-name>"}}}} against the region the emulator serves.
3. Poll DescribeStacks until terminal and read DescribeStackEvents' ResourceStatusReason for the StagingBucket row: it carries the AuthorizationHeaderMalformed refusal above with HandlerErrorCode InvalidRequest. AWS reaches CREATE_COMPLETE.
4. Then run `cdk bootstrap --bootstrap-bucket-name <name>` and observe exit code 1 with deploymentErrorCode 'S3Bucket:InvalidRequest'.
