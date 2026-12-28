Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: medialive.e2e-create-medialive-channel-lifecycle
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive.e2e-create-medialive-channel-lifecycle|phase#7|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive
Issue-Commit: 97b98369f8f0484f27ae870b36a0f7e8d7e73936

# medialive: the MediaLive channel end-to-end lifecycle never gets past its deploy phase — the output-bucket stack's AWS::S3::Bucket ends CREATE_FAILED and the stack rolls back

> _Note: this issue was identified against the code base at commit `97b98369f8f0484f27ae870b36a0f7e8d7e73936`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the first phase of the MediaLive channel end-to-end lifecycle deploys a one-resource CloudFormation stack whose only resource is an AWS::S3::Bucket (DeletionPolicy/UpdateReplacePolicy Delete, BucketName from a String parameter, one Tag) and whose single Output Refs it. That stack settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so the check never reaches its CreateInput/CreateChannel/start/stop/delete phases at all. Failing check: medialive.e2e-create-medialive-channel-lifecycle.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the parameterised name in the stack's own region (CreateBucketConfiguration.LocationConstraint = that region outside us-east-1); the resource reaches ResourceStatus CREATE_COMPLETE, Ref resolves to the bucket name for the OutputBucketName output, and DescribeStacks reports StackStatus CREATE_COMPLETE — the later phases then create the input and channel whose HLS destinations are s3://<that bucket>/streamN/index. Smithy (cloudformation): StackStatus carries both CREATE_COMPLETE and ROLLBACK_COMPLETE, so the value is well-formed and the terminal state is what is wrong. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; a SigV4 credential-scope refusal is not a correct answer to a CreateBucket addressed to and signed for the caller's own region. Recorded behavior only for the per-resource reason: the suite output for this check carries the phase verdict and terminal stack status, not the ResourceStatusReason string.

Emulator: the deploy phase fails with [phase 1/5 deploy] stack <stack name> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE. The sibling cloudformation__medialive deploy checks in the same run show the same template shape failing with ('Bucket', 'CREATE_FAILED') as the only failed resource, so the bucket resource is what fails here too. Hypothesis (stated by neither the model nor the recording, quoted verbatim by sibling checks of other services): the bucket row's ResourceStatusReason is Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (HandlerErrorCode: InvalidRequest) — the provisioner's in-process S3 client signs for the stack's region while the emulator's S3 credential-scope gate expects us-east-1. The fixed text there is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the two region names are values from the request and the emulator's expectation, and the ids and attempt count are per-run values, not requirements.

Why: a client following the documented pattern — deploy the output bucket by template, then create the input and channel that write to it — cannot complete step one. Everything downstream in the lifecycle (CreateChannel with the templated destinations, StartChannel, the RUNNING/IDLE transitions, DeleteChannel's tombstone) is unreachable, so the emulator looks like it has no working MediaLive lifecycle at all even though the MediaLive control-plane calls themselves succeed.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves and signs for — equivalently the S3 SigV4 credential-scope region check that insists on us-east-1 for an internally originated regional CreateBucket; file and line citations belong under Traces.

Traces: medialive.e2e-create-medialive-channel-lifecycle (phase 1/5 deploy), with the same cause visible as ('Bucket','CREATE_FAILED') in cloudformation__medialive.deploy-medialive-channel-round-trip-and-delete.

Open issues that do NOT cover this (none carries this check's replay key): 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md and 20261227T082420Z-cloudformation-synthetics-the-aws-s3-bucket-beside-the.md report the same region gate behind other front doors.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 76/90 passed; medialive scored 66/75. This failure is net-new (not marked ALREADY FILED, not OWNED).

Expected (AWS): after CreateStack(StackName=<name>, TemplateBody=<the one-bucket template>, Parameters=[{BucketName: <unique name>}]), DescribeStacks reports StackStatus 'CREATE_COMPLETE' and the OutputBucketName output Refs the created bucket, so the lifecycle proceeds to its input/channel phases.

Actual (emulator): AssertionError: [phase 1/5 deploy] stack <stack name> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE. The stack name and bucket name are this run's generated values; the requirement is that a valid parameterised-BucketName AWS::S3::Bucket in the request's region reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 region and replay simparity-behavioral-aws-v1, re-running medialive.e2e-create-medialive-channel-lifecycle.
2. Or directly: CreateStack with the check's medialive-output-estate template — Parameters {"BucketName": {"Type": "String"}}, Resources {"OutputBucket": {"Type": "AWS::S3::Bucket", "DeletionPolicy": "Delete", "UpdateReplacePolicy": "Delete", "Properties": {"BucketName": {"Ref": "BucketName"}, "Tags": [{"Key": "sim2real", "Value": "create-medialive-channel"}]}}}, Outputs {"OutputBucketName": {"Value": {"Ref": "OutputBucket"}}} — passing a unique lower-case bucket name.
3. Poll DescribeStacks until terminal — observe ROLLBACK_COMPLETE, and DescribeStackEvents showing the OutputBucket logical id CREATE_FAILED with the S3 refusal as its ResourceStatusReason.
4. Requirement: CREATE_COMPLETE for the bucket and the stack, with OutputBucketName resolving to the bucket name, so the channel lifecycle phases that write to s3://<bucket>/streamN/index can run.
