Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3.restore-from-a-stored-ami-object-brings-back-ami-and-snapshot-tags
Issue-Key: ec2__s3.restore-from-a-stored-ami-object-brings-back-ami-and-snapshot-tags|run#23|AssertionError|assert image_tags == want_image, f"restored AMI tags {image_tags!r}, expected {want_image!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3
Issue-Commit: 311fedcd6186988f3967b19a2454ef8277d39615

# ec2__s3: an AMI restored from its stored S3 object comes back with no tags — CreateRestoreImageTask drops the stored AMI's and snapshot's user tags

> _Note: this issue was identified against the code base at commit `311fedcd6186988f3967b19a2454ef8277d39615`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRestoreImageTask

## Description
Cause 1 of 1: CreateRestoreImageTask mints the new AMI but gives it none of the user tags the stored AMI carried, so the restored image reads back with an empty tag set. Failing check: ec2__s3.restore-from-a-stored-ami-object-brings-back-ami-and-snapshot-tags.

AWS: Smithy (com-amazonaws-ec2-amazonec2.json) CreateRestoreImageTask takes Bucket, ObjectKey, optional Name and optional TagSpecifications, and answers only ImageId — there is no member through which a caller supplies the original tags, because AWS's store/restore carries them in the stored object itself: the AMI-store feature stores the AMI together with its tags and the restore recreates the AMI (and its snapshot) with those tags, with request TagSpecifications adding to, not replacing, them (https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/store-restore-how-it-works.html). The requirement is behavioral, not a message: DescribeImages on the restored id must report the stored AMI's user tags, and DescribeSnapshots on the newly minted snapshot must report the stored snapshot's user tags.

Emulator: the restored AMI becomes available with its requested Name but reports no tags at all — 'AssertionError: restored AMI tags {}, expected {'sim2real': <check>, 'release': 'r42'}'. The snapshot-tag half of the contract is left unreached behind that assertion.

Why: a client that stores an AMI to S3 for cross-partition transfer and restores it loses every tag it used to identify, bill, or key automation on that image — tag-driven lookups of the restored AMI and its snapshot find nothing, with no error anywhere to signal the loss.

Fix: the CreateStoreImageTask/CreateRestoreImageTask pair in the ec2 service — the stored object's AMI payload must carry the image's and its snapshot's user tags, and the restore handler must apply them to the new image and new snapshot (merging any request TagSpecifications) rather than creating untagged resources.

Traces: ec2__s3.restore-from-a-stored-ami-object-brings-back-ami-and-snapshot-tags.

## Evidence
Expected: RegisterImage with TagSpecifications [{sim2real: <check>}, {release: r42}] on a snapshot tagged {sim2real: <check>, layer: root-disk}, then CreateStoreImageTask -> Completed, then CreateRestoreImageTask(Bucket, ObjectKey=<ami-id>.bin, Name=<new name>): DescribeImages on the new id reports user tags {sim2real: <check>, release: r42} and the new snapshot reports {sim2real: <check>, layer: root-disk}.
Actual: the restored AMI reaches state 'available' under the requested Name but with an empty user-tag set — 'AssertionError: restored AMI tags {}, expected {'sim2real': 'restore-from-a-stored-ami-object-brings-back-ami-and-snapshot-tags', 'release': 'r42'}'. (The tag keys/values are the check's own; the requirement is that whatever tags the stored AMI carried come back, not these literals.)

## Steps to Reproduce
1. Create a snapshot and tag it; RegisterImage over it with TagSpecifications for the image.
2. ec2.CreateStoreImageTask(ImageId=<ami>, Bucket=<bucket>) and wait for DescribeStoreImageTasks to report StoreTaskState 'Completed'.
3. ec2.CreateRestoreImageTask(Bucket=<bucket>, ObjectKey='<ami>.bin', Name=<new name>) and wait for the new image to be 'available'.
4. DescribeImages(ImageIds=[<restored id>]) and DescribeSnapshots on its block-device snapshot.
Observed: the restored AMI has no tags (and so its snapshot's tags are never reached either).
