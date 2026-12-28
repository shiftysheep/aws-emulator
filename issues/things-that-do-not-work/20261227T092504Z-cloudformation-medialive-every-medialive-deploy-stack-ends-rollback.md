Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__medialive.deploy-medialive-channel-round-trip-and-delete cloudformation__medialive.deploy-medialive-signal-map-round-trip-and-delete
Issue-Key: cloudformation__medialive.deploy-medialive-channel-round-trip-and-delete|run#11|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__medialive.deploy-medialive-signal-map-round-trip-and-delete|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.medialive#MediaLive
Issue-Commit: 97b98369f8f0484f27ae870b36a0f7e8d7e73936

# cloudformation__medialive: every MediaLive deploy stack ends ROLLBACK_COMPLETE — its AWS::S3::Bucket resource ends CREATE_FAILED, so no templated Channel/Input or SignalMap can ever be read back

> _Note: this issue was identified against the code base at commit `97b98369f8f0484f27ae870b36a0f7e8d7e73936`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares a plain AWS::S3::Bucket (explicit, valid lower-case BucketName) next to AWS::MediaLive::Input, AWS::IAM::Role and AWS::MediaLive::Channel resources settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE. DescribeStackEvents shows every other resource reaching CREATE_COMPLETE (Input, ChannelRole, Channel) and ONLY the Bucket row at CREATE_FAILED, which then rolls the whole stack back and DELETEs the resources that did create. Failing checks: cloudformation__medialive.deploy-medialive-channel-round-trip-and-delete, cloudformation__medialive.deploy-medialive-signal-map-round-trip-and-delete.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own region (CreateBucketConfiguration.LocationConstraint = that region outside us-east-1); the resource reaches ResourceStatus CREATE_COMPLETE, Ref resolves to the bucket name, and the stack reaches StackStatus CREATE_COMPLETE, at which point Ref/Fn::GetAtt Arn on the MediaLive resources match what ListInputs/ListChannels and DescribeInput/DescribeChannel report, and DeleteStack leaves the channel and input as DELETED tombstones. Smithy (cloudformation): StackStatus carries CREATE_COMPLETE and ROLLBACK_COMPLETE and ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the values are well-formed, the terminal state is wrong. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose region does not match the addressed bucket/endpoint region and is not a correct answer to a CreateBucket addressed to and signed for the caller's own region. Recorded behavior only for the per-resource reason: the suite output of these two checks carries the terminal status and the per-resource status list, not the ResourceStatusReason string.

Emulator: wait_stack/DescribeStacks settles the stack at 'ROLLBACK_COMPLETE' with decisive rows [('Bucket','CREATE_FAILED'), ('Input','CREATE_COMPLETE'), ('ChannelRole','CREATE_COMPLETE'), ('Channel','CREATE_COMPLETE'), ('Bucket','DELETE_COMPLETE'), ('Channel','DELETE_COMPLETE'), ('ChannelRole','DELETE_COMPLETE'), ('Input','DELETE_COMPLETE'), (<stack name>,'ROLLBACK_COMPLETE')] — the bucket is the only resource that fails, and it fails first. Hypothesis (stated by neither the model nor the recording, and already quoted verbatim by sibling checks of other services): the bucket row's ResourceStatusReason is Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (HandlerErrorCode: InvalidRequest), i.e. the provisioner's in-process S3 client signs for the stack's region while the emulator's S3 credential-scope gate expects us-east-1. In that message the fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'" and the two region names are values taken from the request and the emulator's expectation; ids and attempt count are per-run values, not part of the requirement.

Why: a client cannot deploy the documented MediaLive estate (channel + input + its output bucket, or a signal map over them) by CloudFormation at all. It receives ROLLBACK_COMPLETE with every resource torn down, so no Ref/GetAtt value, no read-back of the templated channel properties, and no DELETED tombstone behaviour after DeleteStack is ever observable — including the signal-map round trip that is built on the same stack.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves and signs for — equivalently the S3 SigV4 credential-scope region check that insists on us-east-1 for an internally originated regional CreateBucket; file and line citations belong under Traces.

Traces: cloudformation__medialive.deploy-medialive-channel-round-trip-and-delete, cloudformation__medialive.deploy-medialive-signal-map-round-trip-and-delete.

Open issues that do NOT cover these (they carry neither of these replay keys, and each is a different front door): 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md, 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md, 20261227T082420Z-cloudformation-synthetics-the-aws-s3-bucket-beside-the.md and 20261226T024045Z-cloudformation-s3-5-causes-aws-s3-bucket-bucketnamespace.md (whose bucket cause is the BucketNamespace/BucketNamePrefix naming form, not an explicit BucketName).

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 76/90 passed; cloudformation__medialive scored 7/9 with both failures net-new (neither marked ALREADY FILED nor OWNED).

Expected (AWS): DescribeStacks(StackName=<stack id>).Stacks[0].StackStatus == 'CREATE_COMPLETE', with the Bucket resource at CREATE_COMPLETE, after which the stack Outputs' InputRef/InputArn and ChannelRef/ChannelArn equal MediaLive's own ListInputs/ListChannels entries for those names, DescribeChannel reads back the templated Name/ChannelClass/RoleArn/InputSpecification/InputAttachments/Destinations/EncoderSettings in State IDLE, and after DeleteStack both DescribeChannel and DescribeInput report State 'DELETED'.

Actual (emulator):
- deploy-medialive-channel-round-trip-and-delete: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket', 'CREATE_FAILED'), ('Input', 'CREATE_COMPLETE'), ('ChannelRole', 'CREATE_COMPLETE'), ('Channel', 'CREATE_COMPLETE'), ('Bucket', 'DELETE_COMPLETE'), ('Channel', 'DELETE_COMPLETE'), ('ChannelRole', 'DELETE_COMPLETE'), ('Input', 'DELETE_COMPLETE'), (<stack name>, 'ROLLBACK_COMPLETE')]
- deploy-medialive-signal-map-round-trip-and-delete: AssertionError: stack ended 'ROLLBACK_COMPLETE': the identical row sequence, with ('Bucket', 'CREATE_FAILED') again the only failure.

The generated bucket/stack names and any ids in the per-resource reason are this run's values; the requirement is that a valid explicit-BucketName AWS::S3::Bucket in the request's region reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 region and replay simparity-behavioral-aws-v1, re-running cloudformation__medialive.deploy-medialive-channel-round-trip-and-delete and cloudformation__medialive.deploy-medialive-signal-map-round-trip-and-delete.
2. Or directly: CreateStack(Capabilities=['CAPABILITY_IAM']) with Resources = {"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name>"}}, "ChannelRole": {"Type": "AWS::IAM::Role", ...medialive.amazonaws.com trust...}, "Input": {"Type": "AWS::MediaLive::Input", "Properties": {"Type": "MP4_FILE", "Sources": [{"Url": "https://<bucket>.s3.<region>.amazonaws.com/placeholder.mp4"}]}}, "Channel": {"Type": "AWS::MediaLive::Channel", ...Refs the Input and GetAtts the role Arn...}}.
3. Poll DescribeStacks until terminal — observe ROLLBACK_COMPLETE, and DescribeStackEvents showing the Bucket logical id at CREATE_FAILED (the only CREATE_FAILED row) with the S3 refusal as its ResourceStatusReason, followed by the rollback DELETEs of Channel/ChannelRole/Input.
4. Requirement: the Bucket and the stack reach CREATE_COMPLETE; Outputs' Refs/Arns then match MediaLive's list and describe reads, and DeleteStack leaves channel and input as DELETED tombstones.
