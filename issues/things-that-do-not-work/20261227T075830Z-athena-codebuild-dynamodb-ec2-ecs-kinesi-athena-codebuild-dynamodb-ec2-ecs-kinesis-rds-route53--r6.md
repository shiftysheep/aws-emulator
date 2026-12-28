Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys
Issue-Key: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys|_run_cli#12|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.rds#AmazonRDSv19 com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm: `cdk bootstrap` fails because the toolkit StagingBucket's handler S3 calls are refused 'the region us-west-2 is wrong; expecting us-east-1'

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite's `### athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm` heading, grounded in the single failing check in trace_ids, which the replay marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: the CDK toolkit stack's AWS::S3::Bucket StagingBucket cannot be created, so `cdk bootstrap` exits 1 and the two-Region storage estate is never deployed.
AWS: `cdk bootstrap` deploys the toolkit stack in each target Region; its StagingBucket (AWS::S3::Bucket) reaches CREATE_COMPLETE/UPDATE_COMPLETE and the CLI exits 0, after which `cdk deploy` can stage assets. S3 answers 400 AuthorizationHeaderMalformed with message "The authorization header is malformed; the region '<signed region>' is wrong; expecting '<bucket region>'" ONLY when a request's SigV4 credential-scope Region differs from the Region of the bucket it addresses — the two Region names are values taken from the request and from the bucket's actual location; the rest of the sentence is fixed text. Smithy (cloudformation): DescribeStacks -> Stack$StackStatus; AWS::S3::Bucket's properties are CloudFormation resource properties, not Smithy members, so the provisioning behaviour itself is recorded behavior only.
Emulator: the StagingBucket resource ends failed with 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..."', the CDK reports deploymentErrorCode 'S3Bucket:InvalidRequest', and the bootstrap command exits 1. The handler created a bucket and then could not address it again, so the Region the emulator attributes to a freshly created bucket is not the Region of the request that created it.
Why: no CDK-managed estate can be stood up at all — asset staging is unavailable, so every stack of the multi-Region storage estate (and its serve/destroy behaviour across two Regions) is unreachable.
Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate and the Region it resolves/signs for when calling S3, or equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created through a regional endpoint.
Traces (check ids): athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys.

No open issue covers this heading's failure: 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md reports the same S3 sentence on the Service Catalog plane and does not carry this replay key, and the CDK-bootstrap issues filed for other headings name different causes.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 2710/2829 passed (95.8%); this heading scored 0/1.

athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys [mismatch]: AssertionError: `cdk bootstrap` for qualifier 'q836b5719a' exited 1, expected 0; output tail: "... type: 'deployment', source: 'user', cause: undefined, deploymentErrorCode: 'S3Bucket:InvalidRequest' } Resource updates failed: sim2real-cdktk-0862ad877333/StagingBucket (AWS::S3::Bucket StagingBucket) Resource handler returned message: \"The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: 2A96645AD7E837FB, Extended Request ID: 22eb...) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: FD00417EDFC402F4, ...)\"".
Expected: `cdk bootstrap` exits 0 and the toolkit stack reaches a *_COMPLETE status in each Region. Qualifier, stack name and request ids are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. Minimal repro: run `cdk bootstrap --qualifier <q> --toolkit-stack-name <name> aws://<account>/us-west-2` against the emulator — it must exit 0.
3. Independent of the CDK: CreateStack with TemplateBody {"AWSTemplateFormatVersion":"2010-09-09","Resources":{"StagingBucket":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique-name>"}}}} in us-west-2, poll DescribeStacks to a terminal status (AWS: CREATE_COMPLETE) and read DescribeStackEvents' ResourceStatusReason for the StagingBucket row.
4. Confirm the fix by addressing the bucket the handler created with the same credential scope (HeadBucket/DeleteBucket signed for us-west-2) — it must answer rather than AuthorizationHeaderMalformed.
