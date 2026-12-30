Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative firehose__kinesis__s3.cfn-deploy-firehose-missing-s3-permission-negative firehose__kinesis__s3.cfn-deploy-kinesis-firehose-s3-stack-positive firehose__kinesis__s3.cfn-firehose-role-trust-policy-from-template-positive firehose__kinesis__s3.cfn-stack-update-firehose-s3-prefix-positive
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-s3-permission-negative|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: firehose__kinesis__s3.cfn-deploy-kinesis-firehose-s3-stack-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: firehose__kinesis__s3.cfn-firehose-role-trust-policy-from-template-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: firehose__kinesis__s3.cfn-stack-update-firehose-s3-prefix-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: f8e009abcfc36b07031a901e1ea37f33d29934b1

# firehose__kinesis__s3: all five Kinesis→Firehose→S3 CloudFormation deploys end ROLLBACK_COMPLETE — the template's AWS::S3::Bucket is refused by the emulator's own S3 with 400 AuthorizationHeaderMalformed ("the region 'us-west-2' is wrong; expecting 'us-east-1'")

> _Note: this issue was identified against the code base at commit `f8e009abcfc36b07031a901e1ea37f33d29934b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the CloudFormation AWS::S3::Bucket resource handler's own S3 calls are refused by the emulator's S3 with a SigV4 credential-scope region gate, so the sink bucket every Kinesis→Firehose→S3 template declares ends CREATE_FAILED and each stack settles ROLLBACK_COMPLETE before any AWS::Kinesis::Stream / AWS::IAM::Role / AWS::KinesisFirehose::DeliveryStream contract can be exercised. Both the positive deploys and the two negative (missing-permission) scenarios are therefore ungraded: a negative check cannot distinguish AWS's intended refusal from a rollback caused by the emulator's own bucket handler.

Failing check ids for this cause: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative, firehose__kinesis__s3.cfn-deploy-firehose-missing-s3-permission-negative, firehose__kinesis__s3.cfn-deploy-kinesis-firehose-s3-stack-positive, firehose__kinesis__s3.cfn-firehose-role-trust-policy-from-template-positive, firehose__kinesis__s3.cfn-stack-update-firehose-s3-prefix-positive.

AWS: recorded behavior only for the signing gate — the Smithy model does not model credential-scope checks. On AWS, a CreateBucket issued in the caller's own Region and signed with SigV4 whose credential scope names that Region succeeds (HTTP 200); AuthorizationHeaderMalformed is reserved for a request whose signing scope truly does not match the endpoint it reached. Its message template is the fixed text "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'", with both region names variable parts drawn from the request and the endpoint. With the bucket created, the stack reaches CREATE_COMPLETE, the KinesisStreamAsSource delivery stream becomes ACTIVE (Smithy: firehose DescribeDeliveryStream.DeliveryStreamDescription.DeliveryStreamStatus includes ACTIVE; DeliveryStreamType includes KinesisStreamAsSource), and an UPDATE that changes only S3DestinationConfiguration.Prefix is an in-place Modify.

Emulator: every CreateStack in this service settles ROLLBACK_COMPLETE, with the AWS::S3::Bucket resource ending CREATE_FAILED and ResourceStatusReason `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)`. The emulator refuses its own call: it is reached on one Region and demands a credential scope naming another, and the same gate also blocks the rollback DeleteBucket, so the bucket it created is leaked.

Why: a client cannot stand up the standard KDS→Firehose→S3 estate from a template at all. Unobservable as a result: the stack's delivery stream reaching ACTIVE with KinesisStreamSourceConfiguration pointing at the stack's Kinesis stream; records put to the Kinesis stream landing in the stack's bucket; the firehose.amazonaws.com trust policy materialised from the template; an in-place Prefix update changing where subsequent records land; and the two negative scenarios where a role missing only kinesis:GetRecords or only s3:PutObject must stop delivery and log Kinesis.AccessDenied / S3.AccessDenied while a correctly-permissioned sibling still delivers.

Fix: the S3 request-signing/region gate the CloudFormation AWS::S3::Bucket resource handler's internal S3 client trips — the handler must sign for, and S3 must accept, the Region the emulator serves rather than a hard-wired 'us-east-1' scope; the same applies to the rollback DeleteBucket path.

Traces: the five firehose__kinesis__s3 cfn-* checks listed above. The open issue 20261226T010446Z-firehose-kinesis-s3-a-cloudformation-deployed-kinesisstreamassource-delivery.md describes the same service's deploy pipeline reaching no verdict but does not carry these check ids, and the replay did not mark these checks as owned by it; 20261227T074935Z-events-firehose-s3-*, 20261227T092052Z-firehose-glue-kinesis-s3-* and 20261227T105548Z-cloudwatch-firehose-s3-* name the same bucket-handler gate in other services.

## Evidence
Expected: CreateStack on a template of {AWS::S3::Bucket sink, AWS::Kinesis::Stream source, AWS::IAM::Role trusting firehose.amazonaws.com with kinesis:GetRecords + s3:PutObject, AWS::KinesisFirehose::DeliveryStream of DeliveryStreamType KinesisStreamAsSource} settles CREATE_COMPLETE and exposes BucketName/StreamName/LogGroupName Outputs.

Actual: ROLLBACK_COMPLETE on all five. Replay output:
- cfn-deploy-firehose-missing-kinesis-permission-negative: AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
- cfn-deploy-firehose-missing-s3-permission-negative: AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
- cfn-deploy-kinesis-firehose-s3-stack-positive: AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
- cfn-firehose-role-trust-policy-from-template-positive: AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
- cfn-stack-update-firehose-s3-prefix-positive: AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE (raised from _deploy_cfn(ctx, template, parameters={"S3Prefix": "before/"}), i.e. before any UPDATE is attempted)

Failing resource reason for the bucket, as this replay records it: ('Bucket', 'CREATE_FAILED', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <id>, HandlerErrorCode: InvalidRequest)'). Fixed text: HTTP 400, code AuthorizationHeaderMalformed, message "The authorization header is malformed; the region '...' is wrong; expecting '...'"; variable parts: both region names (request credential scope / endpoint), request ids, RequestToken — per-run values, not requirements.

## Steps to Reproduce
1. Point a CloudFormation client at the emulator in the Region it serves (the replay used us-west-2).
2. CreateStack with a template declaring an AWS::S3::Bucket sink, an AWS::Kinesis::Stream source, an AWS::IAM::Role trusting firehose.amazonaws.com (kinesis:GetRecords, kinesis:GetShardIterator, kinesis:DescribeStream, s3:PutObject on the bucket), an AWS::Logs::LogGroup, and an AWS::KinesisFirehose::DeliveryStream of DeliveryStreamType KinesisStreamAsSource wired to all three; Outputs BucketName/StreamName/LogGroupName.
3. Poll DescribeStacks until terminal.
4. Observe StackStatus ROLLBACK_COMPLETE instead of CREATE_COMPLETE, with no Outputs available.
5. DescribeStackEvents, filtering ResourceStatus == CREATE_FAILED: the AWS::S3::Bucket resource carries the AuthorizationHeaderMalformed reason above, and its rollback DeleteBucket is refused by the same gate.
6. Repeat with an S3Prefix parameter to reach the update scenario: the create already rolls back, so the in-place Prefix UPDATE is never attempted.

## Resolution

The refusal this issue is keyed on is gone. A deployment reaches the service that OWNS each
declared resource at the endpoint of the Region the stack is deployed in and signs for that same
Region — the in-process Amazon S3 hop builds its endpoint from the Region it signs for
(`services/common/src/s3_client.rs`), and the CloudFormation resource providers reach it with the
stack's own Region (`state/provisioner/application_services.rs`) — so a Kinesis -> Firehose -> S3
estate declared from any Region's endpoint is created there, the stack reaches `CREATE_COMPLETE`,
and the rollback's own `DeleteBucket` leaves no bucket behind.

Four of this issue's five recorded units replay green. The fifth,
`cfn-deploy-firehose-missing-kinesis-permission-negative`, no longer reaches the `_deploy_cfn`
assertion this issue carries at all: it gets past the deploy and is cut by the replay harness's
60 s wall-clock cap inside the check's own late poll loop, which sleeps 10 s before each look —
the failure mode filed separately as
`20261228T232414Z-firehose-kinesis-s3-the-missing-kinesis-permission-cfn.md`. The emulator serves
that whole scenario end to end in seconds.

Pinned by `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/firehose_prefix_update_in_the_stacks_region.rs`
(the estate deployed, and its `S3DestinationConfiguration.Prefix` revised IN PLACE, in three
Regions and under both destination members), beside the suites that already held the other halves:
`firehose_kinesis_sourced_estate_delivers.rs`, `firehose_delivery_stream_deployed_by_a_stack.rs`,
`stack_deploys_in_the_callers_region.rs` and
`core/router/tests/all/cloudformation_rollback_deletes_the_buckets_it_created.rs`.
