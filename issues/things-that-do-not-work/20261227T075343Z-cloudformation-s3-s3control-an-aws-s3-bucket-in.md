Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__s3control.cfn-s3-access-point-tag-value-over-256-characters-rejected cloudformation__s3__s3control.cfn-s3-access-point-two-character-bucket-passes-schema-and-is-rejected-at-create cloudformation__s3__s3control.deploy-access-point-alias-of-longest-name-serves-bucket-objects cloudformation__s3__s3control.deploy-access-point-name-held-by-a-stack-rejected-for-a-direct-create cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket cloudformation__s3__s3control.deploy-s3-access-point-carries-stack-system-tags-and-writes-through-to-its-bucket
Issue-Key: cloudformation__s3__s3control.cfn-s3-access-point-tag-value-over-256-characters-rejected|_settle#11|AssertionError|assert status == goal, f"stack came to rest at {status!r}, expected {goal!r}"
Issue-Key: cloudformation__s3__s3control.cfn-s3-access-point-two-character-bucket-passes-schema-and-is-rejected-at-create|run#10|AssertionError|assert status == "CREATE_COMPLETE", f"the control stack settled as {status!r}"
Issue-Key: cloudformation__s3__s3control.deploy-access-point-alias-of-longest-name-serves-bucket-objects|run#9|WaiterError|cfn.get_waiter("stack_create_complete").wait(
Issue-Key: cloudformation__s3__s3control.deploy-access-point-name-held-by-a-stack-rejected-for-a-direct-create|run#14|AssertionError|assert status == "CREATE_COMPLETE", f"stack should create, got {status!r}"
Issue-Key: cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket|run#12|AssertionError|assert stack["StackStatus"] == "CREATE_COMPLETE", f"stack ended {stack['StackStatus']!r}"
Issue-Key: cloudformation__s3__s3control.deploy-s3-access-point-carries-stack-system-tags-and-writes-through-to-its-bucket|_settle#10|AssertionError|assert status == goal, f"stack settled on {status!r}, expected {goal!r}"
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# cloudformation__s3__s3control: an AWS::S3::Bucket in the template is refused by S3 with AuthorizationHeaderMalformed ('expecting us-east-1'), so all six surviving access-point deploy checks roll the stack back

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: every CreateStack under this heading declares an AWS::S3::Bucket beside its AWS::S3::AccessPoint, and the bucket resource's create is refused, driving the stack to ROLLBACK_COMPLETE instead of CREATE_COMPLETE. Failing checks: cloudformation__s3__s3control.cfn-s3-access-point-tag-value-over-256-characters-rejected, cloudformation__s3__s3control.cfn-s3-access-point-two-character-bucket-passes-schema-and-is-rejected-at-create, cloudformation__s3__s3control.deploy-access-point-alias-of-longest-name-serves-bucket-objects, cloudformation__s3__s3control.deploy-access-point-name-held-by-a-stack-rejected-for-a-direct-create, cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket, cloudformation__s3__s3control.deploy-s3-access-point-carries-stack-system-tags-and-writes-through-to-its-bucket.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the declared BucketName in the stack's own region (CreateBucketConfiguration.LocationConstraint = that region outside us-east-1), propagates the stack tags and the three aws:cloudformation:* system tags, and the resource reaches ResourceStatus CREATE_COMPLETE with Ref resolving to the bucket name; the access point that Refs it is then created and the stack settles at StackStatus CREATE_COMPLETE. Smithy (cloudformation): StackStatus carries CREATE_COMPLETE and ROLLBACK_COMPLETE, ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the values are well-formed, the terminal state is wrong. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose region does not match the addressed endpoint/bucket region, and AWS never answers it for a CreateBucket addressed to and signed for the caller's own region. Recorded behavior: these same checks' direct s3 CreateBucket/PutObject calls, signed for the request region, succeed against this emulator.

Emulator: the stack settles at ROLLBACK_COMPLETE. Sibling checks under the cloudformation__s3control heading, which deploy the same two-resource template, quote the reason verbatim on the Bucket row: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: …" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). The fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the region names are values (the region the provisioner signs for, and the region the emulator believes the endpoint/bucket is in — us-west-2 and us-east-1 in this run) and the ids/token/attempt count are per-run. The six checks of this heading dump only the stack's terminal status, so their own per-resource reason is not in the replay output; what is deterministic is that the stack never reaches CREATE_COMPLETE. Hypothesis (stated by neither the model nor the recording): the provisioner's in-process S3 client addresses an endpoint the emulator resolves as us-east-1 while signing for the stack's region, or the S3 credential-scope region gate fixes the expected region at us-east-1 for internally originated calls.

Why: no client can deploy the documented access-point template — a bucket plus an access point that Refs it — outside us-east-1. Everything behind the deploy is unreachable: the created access point's alias, its create-time tags, the stack's system tags, the write-through to the bucket, and the refusals a second stack or a direct CreateAccessPoint should get for a name a stack already holds.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves — equivalently the S3 sigv4 credential-scope region check that insists on us-east-1 for a regional bucket; file and line citations are under Traces/Evidence.

Traces: the six failing checks listed above; the verbatim refusal is quoted by cloudformation__s3control.cfn-s3-access-point-tags-update-in-place-then-name-replacement-retains-old and cloudformation__s3control.cfn-s3-access-point-update-to-nonexistent-bucket-rolls-back-unchanged (filed separately under their own heading).

Open issues that do NOT cover this: 20261226T021302Z-cloudformation-s3-s3control-2-net-new-causes-an.md (its cause 1 is an AWS::S3::AccessPoint declared WITHOUT a Name — every template here names its access point — and its cause 2 is the unserved s3control account-id host prefix, a later step these checks never reach) and 20261216T221148Z-cloudformation-s3-s3control-the-modeled-s3control-accountid-host.md (the access-grant checks' host prefix). 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md, 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md and 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md report the same S3 region gate behind other front doors and carry none of this heading's replay keys.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 4/88 passed; cloudformation__s3__s3control scored 0/12, of which 6 failures are OWNED by existing issues and skipped.

Expected (AWS): DescribeStacks(...).Stacks[0].StackStatus == 'CREATE_COMPLETE' with a ('Bucket'/'Hold'/'Objects', 'CREATE_COMPLETE') event row and the access point readable through s3control.

Actual (emulator):
- cfn-s3-access-point-tag-value-over-256-characters-rejected: AssertionError: stack came to rest at 'ROLLBACK_COMPLETE', expected 'CREATE_COMPLETE'
- cfn-s3-access-point-two-character-bucket-passes-schema-and-is-rejected-at-create: AssertionError: the control stack settled as 'ROLLBACK_COMPLETE'
- deploy-access-point-alias-of-longest-name-serves-bucket-objects: botocore.exceptions.WaiterError: Waiter StackCreateComplete failed: … matched expected path: "ROLLBACK_COMPLETE"
- deploy-access-point-name-held-by-a-stack-rejected-for-a-direct-create: AssertionError: stack should create, got 'ROLLBACK_COMPLETE'
- deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket: AssertionError: stack ended 'ROLLBACK_COMPLETE'
- deploy-s3-access-point-carries-stack-system-tags-and-writes-through-to-its-bucket: AssertionError: stack settled on 'ROLLBACK_COMPLETE', expected 'CREATE_COMPLETE'

The reason recorded on the Bucket row in the sibling checks of the same template shape: Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, …) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: …" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). Region names, ids and generated names are per-run values; the requirement is that the bucket is created in the request's region and both the resource and the stack reach CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 region and replay simparity-behavioral-aws-v1, re-running the six checks in trace_ids.
2. Or directly: CreateStack(StackName=<unique>, Tags=[{Key: sim2real, Value: <stack>}], TemplateBody={"Resources": {"Hold": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name>"}}, "Tap": {"Type": "AWS::S3::AccessPoint", "Properties": {"Bucket": {"Ref": "Hold"}, "Name": "<unique name>", "Tags": [{"Key": "label", "Value": "<=256 chars>"}]}}}}).
3. Poll DescribeStacks(StackName=<StackId>) until terminal; observe ROLLBACK_COMPLETE.
4. Read DescribeStackEvents' ResourceStatusReason on the bucket's logical id: S3's AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'", although the same client's s3.create_bucket(CreateBucketConfiguration={'LocationConstraint': <request region>}) succeeds against the same emulator.
5. Requirement: both resources reach CREATE_COMPLETE, the stack reaches CREATE_COMPLETE, s3control.get_access_point/list_tags_for_resource report the access point and its create-time tags, and writes through the access point land in the bucket.
