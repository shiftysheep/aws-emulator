Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ivs-realtime.deploy-ivs-realtime-resource-types-round-trip-and-delete
Issue-Key: cloudformation__ivs-realtime.deploy-ivs-realtime-resource-types-round-trip-and-delete|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.ivsrealtime#AmazonInteractiveVideoServiceRealTime
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ivsrealtime#AmazonInteractiveVideoServiceRealTime
Issue-Commit: ddc1c7a70a628a6de80e464df1a73b361ab8b9c2

# cloudformation__ivs-realtime: a plain AWS::S3::Bucket declared beside the IVS real-time types fails creation, so the stack rolls back (ROLLBACK_COMPLETE) and AWS::IVS::StorageConfiguration is never provisioned

> _Note: this issue was identified against the code base at commit `ddc1c7a70a628a6de80e464df1a73b361ab8b9c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::S3::Bucket with nothing but an explicit, valid BucketName — alongside AWS::IVS::EncoderConfiguration, AWS::IVS::PublicKey, AWS::IVS::Stage, AWS::IVS::IngestConfiguration and an AWS::IVS::StorageConfiguration whose S3.BucketName is {"Ref": "Bucket"} — fails that bucket resource and drives the stack to ROLLBACK_COMPLETE. The four IVS real-time resources are created (CREATE_COMPLETE) and then deleted again by the rollback; the StorageConfiguration, which depends on the bucket through Ref, is never attempted at all. Failing check: cloudformation__ivs-realtime.deploy-ivs-realtime-resource-types-round-trip-and-delete.

AWS: recorded behavior only for the resource-type semantics (these are CloudFormation resource properties, not Smithy members). AWS::S3::Bucket with only BucketName set is the plainest possible declaration of that type: CloudFormation calls S3 CreateBucket for the named bucket in the stack's region, propagates the stack's Tags to it, and the resource reaches CREATE_COMPLETE; Ref returns the bucket name. With all six resources created the stack settles at StackStatus CREATE_COMPLETE (Smithy: cloudformation#StackStatus carries both CREATE_COMPLETE and ROLLBACK_COMPLETE, and cloudformation#ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the values are well-formed, it is the terminal state that is wrong). ROLLBACK_COMPLETE is reserved for a stack whose creation genuinely failed; AWS has no reason to refuse a CreateBucket for an unused, syntactically valid, lower-case bucket name of 30 characters.

Emulator: DescribeStacks settles the stack at ROLLBACK_COMPLETE. DescribeStackEvents' decisive (non *_IN_PROGRESS) rows are, in order: (Bucket, CREATE_FAILED), (Ingest, CREATE_COMPLETE), (Stage, CREATE_COMPLETE), (PubKey, CREATE_COMPLETE), (Encoder, CREATE_COMPLETE), then the four DELETE_COMPLETE rows of the rollback and (<stack name>, ROLLBACK_COMPLETE). So the per-resource CREATE_FAILED row IS recorded against the bucket's logical id — only the creation itself is refused. The check's row dump carries no ResourceStatusReason, so the exact S3 refusal code/message the emulator recorded is not in the replay output; what is deterministic is that the bucket resource fails and the stack rolls back. Hypothesis (stated neither by the model nor by the recording): the AWS::S3::Bucket create arm is refused by the in-process S3 call it makes — services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/data_and_storage.rs:2626 create_bucket (CreateBucket with the region's LocationConstraint) or one of the follow-up calls configure_bucket makes on the created bucket (line 2739; the propagated-tag PutBucketTagging at line 2978 is the only one a property-less declaration reaches), whose refusal is reported after discard_created_bucket (line 2707) deletes the bucket again.

Why: a client cannot deploy IVS real-time recording the documented way. AWS::IVS::StorageConfiguration must name an S3 bucket, and the getting-started template puts that bucket in the same stack; because the bucket is the dependency of the storage configuration, the whole stack is lost and no storage configuration, encoder configuration, public key, stage or ingest configuration survives. Any template that declares an S3 bucket beside resources of another service is equally unusable, and the client gets ROLLBACK_COMPLETE with every created resource torn down rather than a working estate.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm (state/provisioner/data_and_storage.rs: create_bucket and configure_bucket) and the in-process S3 transport it calls through — a declaration carrying only BucketName must create the bucket and reach CREATE_COMPLETE; file and line citations are under Traces/Evidence.

Traces: cloudformation__ivs-realtime.deploy-ivs-realtime-resource-types-round-trip-and-delete.

Related open issues that do NOT cover this: 20261226T024045Z-cloudformation-s3-5-causes-aws-s3-bucket-bucketnamespace.md (its cause 1 is the BucketNamespace/BucketNamePrefix naming form, not an explicit BucketName, and it carries none of this check's replay keys) and 20261227T070430Z-s3-sagemaker-a-cloudformation-stack-of-aws-s3.md (an unnamed bucket plus a named IAM role with inline Fn::GetAtt/Fn::Sub policies, filed under the s3__sagemaker heading). The fixed issue 20261109T223435Z-cloudformation-ivs-realtime-cloudformation-does-not-register-the.md did land: the four IVS real-time resources now create and delete correctly — only the bucket fails.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 70/76 checks passed (92.1%), 6 mismatched. cloudformation__ivs-realtime scored 1/2 with this one failure (the five ivs-realtime failures are all OWNED by 20261201T131340Z-ivs-realtime-reopens-ivs-realtime-stage-rtmp-rtmps-contribution-plane.md and are skipped).

Expected (AWS): DescribeStacks(StackName=<stack id>).Stacks[0].StackStatus == "CREATE_COMPLETE", with Outputs resolving BucketName (Ref Bucket), the five IVS Refs/GetAtts, and StorageConfiguration.s3.bucketName equal to the stack's bucket.

Actual (emulator):
  File "check_cloudformation__ivs_realtime_deploy_ivs_realtime_resource_types_round_trip_and_delete.py", line 276, in run
    assert status == "CREATE_COMPLETE", (
  AssertionError: stack 'sim2real-cfnivsrt-5961887e160e' ended 'ROLLBACK_COMPLETE': [('Bucket', 'CREATE_FAILED'), ('Ingest', 'CREATE_COMPLETE'), ('Stage', 'CREATE_COMPLETE'), ('PubKey', 'CREATE_COMPLETE'), ('Encoder', 'CREATE_COMPLETE'), ('Bucket', 'DELETE_COMPLETE'), ('Encoder', 'DELETE_COMPLETE'), ('PubKey', 'DELETE_COMPLETE'), ('Stage', 'DELETE_COMPLETE'), ('Ingest', 'DELETE_COMPLETE'), ('sim2real-cfnivsrt-5961887e160e', 'ROLLBACK_COMPLETE')]

The stack name and the generated bucket name in that line are per-run values and are not part of the requirement; the requirements are the terminal status CREATE_COMPLETE and a CREATE_COMPLETE row for the Bucket resource. Note that 'Storage' (AWS::IVS::StorageConfiguration, whose S3.BucketName is {"Ref": "Bucket"}) appears in no row: its create was never attempted because its dependency failed.

Code the hypothesis points at, in services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/data_and_storage.rs: line 2626 `pub(super) async fn create_bucket` (CreateBucket, with CreateBucketConfiguration.location_constraint set whenever region != DEFAULT_REGION, line 2636), line 2739 `async fn configure_bucket`, line 2978 the propagated-tag `put_bucket_tagging`, and line 2707 `discard_created_bucket`, which deletes the bucket again when any follow-up call is refused — which is consistent with the rollback leaving no bucket behind.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running cloudformation__ivs-realtime.deploy-ivs-realtime-resource-types-round-trip-and-delete.
2. Or, directly: CreateStack(StackName=<unique>, Tags=[{Key: sim2real, Value: <stack name>}], TemplateBody=JSON with Resources = {"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name, <=63 chars>"}}, "Encoder": AWS::IVS::EncoderConfiguration {Name, Video {Width 1280, Height 720, Framerate 30, Bitrate 2500000}, Tags}, "PubKey": AWS::IVS::PublicKey {Name, PublicKeyMaterial = a secp384r1 EC public key PEM, Tags}, "Stage": AWS::IVS::Stage {Name, Tags}, "Ingest": AWS::IVS::IngestConfiguration {Name, IngestProtocol RTMPS, Tags}, "Storage": AWS::IVS::StorageConfiguration {Name, S3 {BucketName: {"Ref": "Bucket"}}, Tags}} and Outputs taking Ref/Fn::GetAtt of each.
3. Poll DescribeStacks(StackName=<StackId>) every 2 s until the status is terminal.
4. Observe ROLLBACK_COMPLETE instead of CREATE_COMPLETE, and DescribeStackEvents showing ('Bucket', 'CREATE_FAILED') with no event at all for 'Storage'. Read that event's ResourceStatusReason to see the S3 refusal the provisioner recorded.
5. The requirement: the bucket resource reaches CREATE_COMPLETE, the stack reaches CREATE_COMPLETE, Ref Bucket is the declared bucket name, GetStorageConfiguration(arn=<Storage Ref>).storageConfiguration.s3.bucketName equals it, and DeleteStack then removes all six resources (DELETE_COMPLETE) with the five ivs-realtime reads answering ResourceNotFoundException "Resource: <arn> not found".
