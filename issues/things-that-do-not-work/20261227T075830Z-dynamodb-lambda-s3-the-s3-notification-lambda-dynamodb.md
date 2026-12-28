Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda__s3.deployment-cfn-s3-notification-lambda-dynamodb-stack
Issue-Key: dynamodb__lambda__s3.deployment-cfn-s3-notification-lambda-dynamodb-stack|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# dynamodb__lambda__s3: the S3-notification → Lambda → DynamoDB deployment stack rolls back because its AWS::S3::Bucket never creates

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite's `### dynamodb__lambda__s3` heading, grounded in the single failing check in trace_ids, which the replay marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: a CloudFormation stack that declares an AWS::S3::Bucket together with a Lambda function, its role and a DynamoDB table settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so the bucket→Lambda notification ordering the check grades is never established.
AWS: the stack creates every resource in dependency order — the bucket, the function, the AWS::Lambda::Permission that lets s3.amazonaws.com invoke it and the bucket's NotificationConfiguration — and DescribeStacks reports StackStatus 'CREATE_COMPLETE'. Smithy (cloudformation): CreateStack -> StackId; DescribeStacks -> Stack$StackStatus (enum StackStatus, CREATE_COMPLETE). AWS::S3::Bucket's properties are CloudFormation resource properties rather than Smithy members, so the provisioning is recorded behavior only.
Emulator: the stack settles at 'ROLLBACK_COMPLETE'. The same emulator build quotes the AWS::S3::Bucket handler's own reason verbatim in a sibling heading — 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)' — the handler's S3 calls are refused by a credential-scope Region gate that expects us-east-1. AWS serves AuthorizationHeaderMalformed (HTTP 400) only when the request's signed Region differs from the addressed bucket's Region; in that message the two Region names are values and the surrounding sentence is fixed text. This check asserts only the terminal StackStatus, so re-read DescribeStackEvents' ResourceStatusReason for the bucket row to confirm.
Why: the deployment-order behaviour under test — that an object upload reaches the function through the bucket notification and the function writes the table — cannot be reached at all; a client deploying this everyday pattern gets ROLLBACK_COMPLETE for a template AWS accepts.
Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate and the Region it resolves/signs for when calling S3, or equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created through the Region's own endpoint.
Traces (check ids): dynamodb__lambda__s3.deployment-cfn-s3-notification-lambda-dynamodb-stack.

No open issue covers this: 20261103T093042Z-cloudformation-iam-lambda-s3-a-corrected-bucket-lambda.md concerns a notification that does not fire on an already-created stack, not a stack that cannot create; 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md is the no-Properties bucket cause; neither carries this replay key.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 2710/2829 passed (95.8%); the `### dynamodb__lambda__s3` heading scored 24/25 with this one failure.

dynamodb__lambda__s3.deployment-cfn-s3-notification-lambda-dynamodb-stack [mismatch]: AssertionError: Stack sim2real-xsvc-stk-66714bb833c2 ended in ROLLBACK_COMPLETE (raised from _deploy_cfn at the first step of run()). Expected: DescribeStacks StackStatus 'CREATE_COMPLETE', then an upload to the stack's bucket invoking the function and the function writing the table. The stack name is a per-run value.

Corroborating handler reason from the same build (cloudformation__dynamodb__lambda heading): 'Resource updates failed: <toolkit stack>/StagingBucket (AWS::S3::Bucket StagingBucket) Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)" (HandlerErrorCode: InvalidRequest)'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. CreateStack with the check's deployment template (AWS::S3::Bucket + AWS::DynamoDB::Table + AWS::IAM::Role + AWS::Lambda::Function + AWS::Lambda::Permission + the bucket's NotificationConfiguration) and poll DescribeStacks until terminal. AWS reaches CREATE_COMPLETE; the emulator settles at ROLLBACK_COMPLETE.
3. DescribeStackEvents(StackName=<StackId>) and read the CREATE_FAILED row for the bucket's logical id — its ResourceStatusReason is the S3 refusal the handler relayed.
4. Minimal repro: CreateStack with {"Resources":{"Bucket":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}} in a non-us-east-1 Region — it must reach CREATE_COMPLETE and HeadBucket on the Ref value must answer 200.
