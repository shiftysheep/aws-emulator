Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.deploy-cfn-delivery-stream-behaves-after-create firehose.deploy-cfn-firehose-stream-becomes-active firehose.deploy-cfn-stack-deletion-removes-delivery-stream firehose.deploy-cfn-stream-accepts-put-record firehose.deploy-cfn-stream-active-and-delivers-records-to-s3 firehose.deploy-cfn-stream-delivers-to-s3 firehose.deploy-cfn-stream-s3-destination-config-applied firehose.deploy-cfn-stream-tags-and-encryption-applied
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.deploy-cfn-delivery-stream-behaves-after-create|run#10|AssertionError|assert status == "CREATE_COMPLETE", f"stack {stack_name} ended in {status}"
Issue-Key: firehose.deploy-cfn-firehose-stream-becomes-active|_deploy_cfn#4|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 450})
Issue-Key: firehose.deploy-cfn-stack-deletion-removes-delivery-stream|run#11|AssertionError|assert status == "CREATE_COMPLETE", f"stack {stack_name} ended in {status}"
Issue-Key: firehose.deploy-cfn-stream-accepts-put-record|_deploy_cfn#4|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 450})
Issue-Key: firehose.deploy-cfn-stream-active-and-delivers-records-to-s3|_wait_for_stack_complete#9|AssertionError|raise AssertionError(f"stack {stack_name} entered {status}")
Issue-Key: firehose.deploy-cfn-stream-delivers-to-s3|run#11|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 1800})
Issue-Key: firehose.deploy-cfn-stream-s3-destination-config-applied|_deploy_cfn#5|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 450})
Issue-Key: firehose.deploy-cfn-stream-tags-and-encryption-applied|_wait_for_stack_complete#10|AssertionError|raise AssertionError(f"stack {stack_name} entered {status}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: f8e009abcfc36b07031a901e1ea37f33d29934b1

# firehose: every CloudFormation deploy of AWS::KinesisFirehose::DeliveryStream rolls back — the template's AWS::S3::Bucket is refused by the emulator's own S3 with 400 AuthorizationHeaderMalformed ("the region 'us-west-2' is wrong; expecting 'us-east-1'")

> _Note: this issue was identified against the code base at commit `f8e009abcfc36b07031a901e1ea37f33d29934b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the CloudFormation AWS::S3::Bucket resource handler's own S3 CreateBucket/DeleteBucket calls are refused by the emulator's S3 with a SigV4 credential-scope region gate, so the delivery bucket every Firehose deploy template declares ends CREATE_FAILED and the whole stack settles ROLLBACK_COMPLETE. No AWS::KinesisFirehose::DeliveryStream in this service is ever provisioned through CloudFormation, so the entire `concern:deploy` group for firehose is ungraded.

Failing check ids for this cause: firehose.deploy-cfn-delivery-stream-behaves-after-create, firehose.deploy-cfn-firehose-stream-becomes-active, firehose.deploy-cfn-stack-deletion-removes-delivery-stream, firehose.deploy-cfn-stream-accepts-put-record, firehose.deploy-cfn-stream-active-and-delivers-records-to-s3, firehose.deploy-cfn-stream-delivers-to-s3, firehose.deploy-cfn-stream-s3-destination-config-applied, firehose.deploy-cfn-stream-tags-and-encryption-applied.

AWS: recorded behavior only for the signing gate — the Smithy model does not model credential-scope checks. On AWS, a CreateBucket issued in the caller's own Region, signed with SigV4 whose credential scope names that same Region, succeeds (HTTP 200); AuthorizationHeaderMalformed is reserved for a request whose signing-scope Region genuinely does not match the endpoint it was sent to. The S3 message template for that refusal is the fixed text "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'" — both regions are variable parts taken from the request's credential scope and the endpoint it reached, never constants. A stack whose AWS::S3::Bucket creates successfully reaches CREATE_COMPLETE, and AWS::KinesisFirehose::DeliveryStream is then created with the S3DestinationConfiguration/ExtendedS3DestinationConfiguration BucketARN and RoleARN resolved by Fn::GetAtt, reaching DeliveryStreamStatus ACTIVE (Smithy: firehose CreateDeliveryStream -> DescribeDeliveryStream.DeliveryStreamDescription.DeliveryStreamStatus enum includes ACTIVE).

Emulator: the bucket resource ends CREATE_FAILED with ResourceStatusReason `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' ..." (HandlerErrorCode: InvalidRequest)`, and the stack settles ROLLBACK_COMPLETE. The second clause of that reason shows the rollback's DeleteBucket is refused by the same gate, so the handler cannot even unwind what it made. The emulator is reached on, and signs for, the same Region in both halves of the request, yet refuses itself — the endpoint region it expects ('us-east-1') is not the region it is being reached on ('us-west-2'). Note the 'expecting' region is a value from this environment, not a requirement; the requirement is that the two agree.

Why: a client that provisions Firehose the normal way — a CloudFormation/CDK template carrying the delivery bucket, the firehose.amazonaws.com-trusted role and the DeliveryStream — never gets a stack. Every downstream contract is unobservable: that the stream becomes ACTIVE, that PutRecord is accepted against a stack-created stream, that records land under the template's Prefix in the template's bucket, that S3DestinationConfiguration (BufferingHints, CompressionFormat, Prefix) is reflected by DescribeDeliveryStream, that template Tags and encryption are reflected by ListTagsForDeliveryStream, and that DeleteStack removes the stream. Rollback also leaks: the bucket the handler created cannot be deleted.

Fix: the S3 request-signing/region gate the CloudFormation AWS::S3::Bucket resource handler's internal S3 client trips — it must sign for (and S3 must accept) the Region the emulator is actually serving, not a hard-wired 'us-east-1' credential scope. The same gate must be lifted on the rollback DeleteBucket path so a failed create can unwind.

Traces: the eight firehose `deploy-cfn-*` checks listed above; the verbatim CREATE_FAILED reason is quoted from the sibling cloudwatch__firehose__s3 metric-stream rollbacks in the same replay, which exercise the identical bucket handler. Related open issues that name the same gate in other services but do NOT carry these check ids: 20261227T074935Z-events-firehose-s3-every-cloudformation-deploy-in-this.md, 20261227T105548Z-cloudwatch-firehose-s3-every-metric-stream-deploy-rolls.md, 20261227T092052Z-firehose-glue-kinesis-s3-the-kds-firehose-iceberg.md.

## Evidence
Expected: CreateStack on a template of {AWS::S3::Bucket DeliveryBucket, AWS::IAM::Role FirehoseRole trusting firehose.amazonaws.com, AWS::KinesisFirehose::DeliveryStream with S3DestinationConfiguration{BucketARN: !GetAtt DeliveryBucket.Arn, RoleARN: !GetAtt FirehoseRole.Arn, Prefix, CompressionFormat: UNCOMPRESSED, BufferingHints{IntervalInSeconds:60,SizeInMBs:1}}} settles CREATE_COMPLETE; DescribeDeliveryStream then reports DeliveryStreamStatus ACTIVE.

Actual: the stack settles ROLLBACK_COMPLETE. Replay output:
- firehose.deploy-cfn-delivery-stream-behaves-after-create: AssertionError: stack sim2real-behav-fh-stack-<id> ended in ROLLBACK_COMPLETE
- firehose.deploy-cfn-stack-deletion-removes-delivery-stream: AssertionError: stack sim2real-behav-fh-stack2-<id> ended in ROLLBACK_COMPLETE
- firehose.deploy-cfn-stream-active-and-delivers-records-to-s3: AssertionError: stack sim2real-behav-fhstack-<id> entered ROLLBACK_COMPLETE
- firehose.deploy-cfn-stream-tags-and-encryption-applied: AssertionError: stack sim2real-behav-fhstack-<id> entered ROLLBACK_COMPLETE
- firehose.deploy-cfn-firehose-stream-becomes-active / deploy-cfn-stream-accepts-put-record / deploy-cfn-stream-delivers-to-s3 / deploy-cfn-stream-s3-destination-config-applied: botocore.exceptions.WaiterError: Waiter StackCreateComplete failed: Waiter encountered a terminal failure state: For expression "Stacks[].StackStatus" we matched expected path: "ROLLBACK_COMPLETE" at least once

Failing resource reason (same bucket handler, quoted from this replay): ('Bucket', 'CREATE_FAILED', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' ..." (RequestToken: <id>, HandlerErrorCode: InvalidRequest)'). Fixed text: "The authorization header is malformed; the region '...' is wrong; expecting '...'" and HTTP 400 / AuthorizationHeaderMalformed; variable parts: the two region names (from the request's credential scope and the endpoint), the request ids and the RequestToken (per-run values, not requirements).

## Steps to Reproduce
1. Point a CloudFormation client at the emulator in the Region it serves (the replay used us-west-2).
2. CreateStack with a template declaring: AWS::S3::Bucket (BucketName: !Ref BucketName); AWS::IAM::Role with an AssumeRolePolicyDocument trusting firehose.amazonaws.com and an inline S3-access policy over !GetAtt DeliveryBucket.Arn; AWS::KinesisFirehose::DeliveryStream (DeliveryStreamType DirectPut, S3DestinationConfiguration{BucketARN: !GetAtt DeliveryBucket.Arn, RoleARN: !GetAtt FirehoseRole.Arn, Prefix, CompressionFormat UNCOMPRESSED, BufferingHints}).
3. Poll DescribeStacks (or wait on the StackCreateComplete waiter) until terminal.
4. Observe StackStatus ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
5. DescribeStackEvents and filter ResourceStatus == CREATE_FAILED: the AWS::S3::Bucket resource carries the AuthorizationHeaderMalformed reason above, and its rollback DeleteBucket is refused by the same gate.
6. DescribeDeliveryStream on the template's DeliveryStreamName: ResourceNotFoundException — the stream was never created.
