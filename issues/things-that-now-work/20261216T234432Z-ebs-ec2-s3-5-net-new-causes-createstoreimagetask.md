Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ebs__ec2__s3.second-store-of-an-ami-into-the-same-bucket-rejected ebs__ec2__s3.store-image-task-second-copy-in-same-bucket-rejected ebs__ec2__s3.store-of-an-ami-whose-snapshot-holds-no-data-rejected ebs__ec2__s3.ami-stored-to-s3-restores-as-a-new-image-carrying-the-written-block ebs__ec2__s3.ami-stored-to-s3-and-restored-serves-original-snapshot-bytes ebs__ec2__s3.restore-without-a-name-while-the-source-image-keeps-it-rejected
Issue-Key: ebs__ec2__s3.second-store-of-an-ami-into-the-same-bucket-rejected|_refusal#27|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ebs__ec2__s3.store-image-task-second-copy-in-same-bucket-rejected|_refusal#29|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {answer!r}")
Issue-Key: ebs__ec2__s3.store-of-an-ami-whose-snapshot-holds-no-data-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ebs__ec2__s3.ami-stored-to-s3-restores-as-a-new-image-carrying-the-written-block|run#34|AssertionError|assert object_tag in tagset, f"stored object's tags are {tagset!r}, missing {object_tag!r}"
Issue-Key: ec2|CreateRestoreImageTask|InvalidRequest
Issue-Key: ebs__ec2__s3.restore-without-a-name-while-the-source-image-keeps-it-rejected|run#30|AssertionError|assert code == "InvalidAMIName.Duplicate", f"a nameless restore gave {code!r}"
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ebs__ec2__s3: 5 net-new causes — CreateStoreImageTask never refuses a duplicate store or an empty-snapshot AMI and drops S3ObjectTags, and CreateRestoreImageTask cannot read back the stored object or detect a duplicate AMI name

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStoreImageTask

## Description
Five independent defects on the AMI store/restore path through S3, all grounded in failing behavioral checks under the suite's `### ebs__ec2__s3` heading.

Cause 1 of 5: a second CreateStoreImageTask for the same AMI into a bucket that already holds its object is accepted.
AWS: Smithy (com.amazonaws.ec2#CreateStoreImageTask) models ImageId and Bucket @required and returns only ObjectKey; the ec2Query protocol carries no modelled errors, so the refusal is recorded behavior only. Two recordings agree: after a store into a bucket has Completed and `<image-id>.bin` is listed there, a repeat store into the SAME bucket is refused with code InvalidRequest and the message `The AMI already exists in the bucket. You can't create multiple copies of an AMI in the same S3 bucket.` — fixed text, no variable parts — the bucket's object list is unchanged, and only one store task is listed for that bucket. A store of the same AMI into a DIFFERENT bucket is accepted and names the same ObjectKey, and a repeat store into the same bucket is accepted again once the object has been deleted.
Emulator: the second store returns 200 with ObjectKey `<image-id>.bin`.
Why: a client relying on the refusal to detect "this AMI is already archived here" silently re-runs the archive, overwriting or duplicating the object and double-charging the transfer, and the per-bucket uniqueness invariant AWS enforces does not hold.
Fix: the duplicate-copy precondition in the EC2 CreateStoreImageTask handler — it must check for an existing object/completed task for this image in the target bucket before admitting the task.
Traces: ebs__ec2__s3.second-store-of-an-ami-into-the-same-bucket-rejected, ebs__ec2__s3.store-image-task-second-copy-in-same-bucket-rejected.

Cause 2 of 5: CreateStoreImageTask accepts an AMI whose only snapshot holds no written blocks.
AWS: recorded behavior only. The recording shows the store of an AMI whose root snapshot has zero blocks written refused with code InvalidRequest and the message `The AMI snapshots do not contain any data.` — fixed text, no variable parts; DescribeStoreImageTasks then lists ONE task for that image with Bucket = the requested bucket, StoreTaskState 'Failed', StoreTaskFailureReason equal to that same message and ProgressPercentage 0, and nothing is written to the bucket. The store of a sibling AMI whose snapshot holds one block succeeds in the same bucket.
Emulator: the store returns 200 with ObjectKey `<image-id>.bin`.
Why: an empty archive is produced and reported as a success, so a restore from it yields an image with no data, and a client that treats a task row's Failed/StoreTaskFailureReason as the signal never learns the AMI was unarchivable.
Fix: the source-snapshot content precondition in the EC2 CreateStoreImageTask handler, plus the failed-task row it must record.
Traces: ebs__ec2__s3.store-of-an-ami-whose-snapshot-holds-no-data-rejected.

Cause 3 of 5: CreateStoreImageTask's S3ObjectTags are dropped — the stored object carries no tags.
AWS: Smithy (com.amazonaws.ec2#CreateStoreImageTask) models S3ObjectTags (S3ObjectTagList, xmlName S3ObjectTag) as the tags to apply to the stored AMI object. The recording shows that after a store issued with S3ObjectTags=[{Key,Value}] Completes, s3.GetObjectTagging on the resulting `<image-id>.bin` returns a TagSet containing exactly those tags.
Emulator: GetObjectTagging on the stored object returns an empty TagSet — the requested object tags are never applied.
Why: tag-based S3 lifecycle rules, access policies and cost allocation on AMI archives never match, and a client cannot identify which image an archived object came from by its tags.
Fix: the object-write path of the EC2 CreateStoreImageTask handler must forward S3ObjectTags onto the object it puts.
Traces: ebs__ec2__s3.ami-stored-to-s3-restores-as-a-new-image-carrying-the-written-block.

Cause 4 of 5: CreateRestoreImageTask cannot read the object a Completed store task wrote.
AWS: recorded behavior only. The recording shows that once DescribeStoreImageTasks reports StoreTaskState 'Completed' for Bucket/S3objectKey, CreateRestoreImageTask(Bucket=<that bucket>, ObjectKey=<that key>, Name=<new name>) is accepted and returns a new ImageId that becomes 'available'. The InvalidRequest message `Error accessing resource in S3. Check permissions, naming, and ensure the bucket is within the same region as the API endpoint. Bucket: <bucket>, Key: <key>.` is AWS's answer when the object genuinely cannot be read — here the bucket and key are exactly those the emulator's own Completed store task reported, in the same region as the endpoint.
Emulator: CreateRestoreImageTask raises ClientError InvalidRequest with that message for the object its own store task just reported as Completed.
Why: the store/restore round trip is unusable — no archived AMI can ever be restored — and the failure is reported as a caller mistake (permissions / naming / region) rather than as the service failing to find what it wrote.
Fix: the object read in the EC2 CreateRestoreImageTask handler must resolve the same bucket/key namespace the CreateStoreImageTask handler writes into.
Traces: ebs__ec2__s3.ami-stored-to-s3-and-restored-serves-original-snapshot-bytes.

Cause 5 of 5: a CreateRestoreImageTask with no Name is refused with the wrong error instead of the duplicate-AMI-name refusal.
AWS: Smithy models Name as optional (ImageNameRequest, @length 3..128); when it is omitted the restored image takes the stored image's name, which the still-registered source image already holds. The recording shows that restore refused with code InvalidAMIName.Duplicate and the message `The AMI name is taken. Specify a different AMI name.<name>` — AWS appends the taken name directly after the sentence with no separator, so the fixed text is `The AMI name is taken. Specify a different AMI name.` and the variable part is the conflicting image name resolved from the stored object/source image. The refusal leaves the source image as the only holder of that name and creates no snapshot; the same restore with Name=<a free name> succeeds.
Emulator: answers code InvalidRequest (the Cause 4 S3-read refusal, which pre-empts the name check), so the duplicate-name class is never reported. Fixing Cause 4 alone will surface — but not necessarily satisfy — this check: the nameless restore must still end in InvalidAMIName.Duplicate with that message.
Why: a client cannot distinguish "pick another AMI name" from "the archive is unreadable", so the obvious remedy (retry with Name=<new>) is never attempted.
Fix: the name-conflict precondition in the EC2 CreateRestoreImageTask handler, evaluated on the name defaulted from the stored image, and its error classification.
Traces: ebs__ec2__s3.restore-without-a-name-while-the-source-image-keeps-it-rejected.

## Evidence
Cause 1 — two checks, same refusal missing:
  ebs__ec2__s3.second-store-of-an-ami-into-the-same-bucket-rejected:
    expected ('InvalidRequest', "The AMI already exists in the bucket. You can't create multiple copies of an AMI in the same S3 bucket.")
    actual   AssertionError: expected the call to be refused, but it succeeded: {'ObjectKey': 'ami-0000001003702d000.bin', ... 'HTTPStatusCode': 200}
  ebs__ec2__s3.store-image-task-second-copy-in-same-bucket-rejected:
    actual   AssertionError: expected a refusal, the call succeeded: {'ObjectKey': 'ami-0000001003702d000.bin', ... 'HTTPStatusCode': 200}

Cause 2 — ebs__ec2__s3.store-of-an-ami-whose-snapshot-holds-no-data-rejected:
  expected ('InvalidRequest', 'The AMI snapshots do not contain any data.') and DescribeStoreImageTasks row (<bucket>, 'Failed', 'The AMI snapshots do not contain any data.', 0)
  actual   AssertionError: expected the call to be refused, but it succeeded: {'ObjectKey': 'ami-0000001003702d000.bin', ... 'HTTPStatusCode': 200}

Cause 3 — ebs__ec2__s3.ami-stored-to-s3-restores-as-a-new-image-carrying-the-written-block:
  store issued with S3ObjectTags=[{'Key': 'archive-of', 'Value': <name>}], task Completed, object listed
  actual   AssertionError: stored object's tags are [], missing {'Key': 'archive-of', 'Value': 'sim2real-amiarc-eccfd8bacb76'}

Cause 4 — ebs__ec2__s3.ami-stored-to-s3-and-restored-serves-original-snapshot-bytes:
  store task reported Completed for (AmiId, Bucket, S3objectKey) == (<ami>, <bucket>, '<ami>.bin')
  actual   botocore.exceptions.ClientError: An error occurred (InvalidRequest) when calling the CreateRestoreImageTask operation: Error accessing resource in S3. Check permissions, naming, and ensure the bucket is within the same region as the API endpoint. Bucket: sim2real-xsvc-amirt-d1d63f59cf07, Key: ami-0000001003702d000.bin.

Cause 5 — ebs__ec2__s3.restore-without-a-name-while-the-source-image-keeps-it-rejected:
  expected code 'InvalidAMIName.Duplicate' with message 'The AMI name is taken. Specify a different AMI name.<source image name>'
  actual   AssertionError: a nameless restore gave 'InvalidRequest'

## Steps to Reproduce
Shared setup: sid = ebs.start_snapshot(VolumeSize=1)['SnapshotId']; put one 512 KiB block at index 0; ebs.complete_snapshot(SnapshotId=sid, ChangedBlocksCount=1); wait for ec2.describe_snapshots -> 'completed'; image = ec2.register_image(Name=<n>, Architecture='x86_64', VirtualizationType='hvm', RootDeviceName='/dev/xvda', BlockDeviceMappings=[{'DeviceName':'/dev/xvda','Ebs':{'SnapshotId':sid}}])['ImageId']; s3.create_bucket(Bucket=<b>, CreateBucketConfiguration={'LocationConstraint': <region>}).

Cause 1: key = ec2.create_store_image_task(ImageId=image, Bucket=<b>)['ObjectKey']; wait for DescribeStoreImageTasks StoreTaskState 'Completed' and for <key> to be listed in the bucket; then call ec2.create_store_image_task(ImageId=image, Bucket=<b>) again.

Cause 2: register a second AMI whose root snapshot was started and completed with NO put_snapshot_block, then ec2.create_store_image_task(ImageId=<that ami>, Bucket=<b>) and inspect ec2.describe_store_image_tasks for it.

Cause 3: ec2.create_store_image_task(ImageId=image, Bucket=<b>, S3ObjectTags=[{'Key':'archive-of','Value':<n>}]); wait for Completed; then s3.get_object_tagging(Bucket=<b>, Key='<image>.bin').

Cause 4: after a Completed store, ec2.create_restore_image_task(Bucket=<b>, ObjectKey='<image>.bin', Name='<n>-restored').

Cause 5: after a Completed store and with the source image still registered under <n>, ec2.create_restore_image_task(Bucket=<b>, ObjectKey='<image>.bin') with NO Name, and read the error Code and Message.
