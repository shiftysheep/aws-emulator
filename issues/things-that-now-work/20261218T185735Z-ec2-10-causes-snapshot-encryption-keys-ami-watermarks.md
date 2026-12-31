Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.copy-image-keeps-each-snapshot-encryption-state-on-a-two-snapshot-ami ec2.launch-from-encrypted-snapshot-ami-keeps-the-snapshot-key ec2.launch-from-own-encrypted-snapshot-keeps-the-snapshot-kms-key ec2.encrypted-mapping-of-an-owned-encrypted-snapshot-keeps-the-snapshot-key ec2.image-watermark-carries-into-copy-and-outlives-source-detach ec2.image-watermark-key-filter-follows-copies-after-source-detach ec2.attach-image-watermark-name-outside-character-set-rejected ec2.replace-root-volume-keeps-original-detached-when-not-deleting ec2.replace-root-volume-with-existing-volume-accepts-initialization-rate-and-attaches-it ec2.replace-root-volume-foreign-architecture-image-rejected ec2.replace-root-volume-tasks-record-snapshot-and-image-sources ec2.replace-iam-profile-on-stopped-instance-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.copy-image-keeps-each-snapshot-encryption-state-on-a-two-snapshot-ami|run#16|AssertionError|assert snaps[_DATA]["Encrypted"] is True and snaps[_DATA].get("KmsKeyId"), (
Issue-Key: ec2.launch-from-encrypted-snapshot-ami-keeps-the-snapshot-key|run#43|AssertionError|assert root.get("KmsKeyId") == snapshot_key, (
Issue-Key: ec2.launch-from-own-encrypted-snapshot-keeps-the-snapshot-kms-key|run#38|AssertionError|assert vol.get("Encrypted") is True, f"the restored volume reads Encrypted={vol.get('Encrypted')!r}"
Issue-Key: ec2.encrypted-mapping-of-an-owned-encrypted-snapshot-keeps-the-snapshot-key|run#41|AssertionError|assert restored.get("KmsKeyId") == key_arn, (
Issue-Key: ec2.image-watermark-carries-into-copy-and-outlives-source-detach|_poll#17|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last read {value!r}")
Issue-Key: ec2.image-watermark-key-filter-follows-copies-after-source-detach|run#26|AssertionError|assert [w["WatermarkKey"] for w in inherited] == [key], f"copy should carry exactly the source key, got {inherited!r}"
Issue-Key: ec2.attach-image-watermark-name-outside-character-set-rejected|run#8|AssertionError|assert got == ("InvalidParameter", rule), f"a name containing '#' answered {got!r}"
Issue-Key: ec2.replace-root-volume-keeps-original-detached-when-not-deleting|run#21|AssertionError|assert replacement and replacement != original, (
Issue-Key: ec2|CreateVolume|InvalidSnapshot.NotFound
Issue-Key: ec2.replace-root-volume-foreign-architecture-image-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected the replacement to be refused, it returned {answer!r}")
Issue-Key: ec2.replace-root-volume-tasks-record-snapshot-and-image-sources|_two_newest_al2023#4|AssertionError|assert len(images) >= 2, f"expected at least two Amazon Linux 2023 AMIs, found {len(images)}"
Issue-Key: ec2.replace-iam-profile-on-stopped-instance-rejected|_refused#31|AssertionError|raise AssertionError(f"the replace was expected to be refused but answered {answer!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: snapshot encryption keys, AMI watermarks and ReplaceRootVolume are lost or never applied

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReplaceRootVolumeTask

## Description
Ten net-new root causes about EBS/KMS encryption state carried through AMIs and launches, AMI watermarks carried through CopyImage, and the ReplaceRootVolume task. Open issue 20261217T025403Z-ec2-kms-5-net-new-causes-ebs-ami.md covers the ec2__kms service pairing; the checks below are the plain `ec2` ones it does not carry.

Cause 1 of 10: CopyImage does not keep each snapshot's own encryption state on a two-snapshot AMI.
AWS: a copy preserves, snapshot by snapshot, whether that snapshot was encrypted.
Emulator: the Encrypted=True volume's snapshot reads Encrypted=True where the recording shows the other state for that mapping — the per-mapping state is not carried, it is flattened.
Why: a client reading DescribeSnapshots after a copy sees the wrong encryption posture.
Fix: the CopyImage handler's per-mapping snapshot state.
Checks: ec2.copy-image-keeps-each-snapshot-encryption-state-on-a-two-snapshot-ami.

Cause 2 of 10: launching from an AMI whose snapshot is encrypted loses KmsKeyId.
AWS: with no KmsKeyId in the launch, the root volume keeps the snapshot's key — DescribeVolumes reports that key ARN.
Emulator: KmsKeyId is None.
Why: a client auditing which CMK protects a volume sees no key at all.
Fix: RunInstances block-device-mapping key inheritance.
Checks: ec2.launch-from-encrypted-snapshot-ami-keeps-the-snapshot-key.

Cause 3 of 10: launching from an owned encrypted snapshot reports Encrypted=False.
AWS: the restored volume is encrypted under the snapshot's key.
Emulator: the restored volume reads Encrypted=False.
Why: an encrypted-at-rest guarantee is reported as absent.
Fix: the snapshot-restore path in RunInstances/CreateVolume state.
Checks: ec2.launch-from-own-encrypted-snapshot-keeps-the-snapshot-kms-key.

Cause 4 of 10: an explicitly encrypted mapping over an owned encrypted snapshot drops the key.
AWS: the restored volume stays under the snapshot's key.
Emulator: KmsKeyId is absent on the restored volume.
Why: same as cause 2, on the explicit-Encrypted path.
Fix: block-device-mapping key resolution.
Checks: ec2.encrypted-mapping-of-an-owned-encrypted-snapshot-keeps-the-snapshot-key.

Cause 5 of 10: AMI watermarks are not carried into a copy.
AWS: a watermark attached to a source AMI appears on the copy (ImageWatermarks), survives detaching it from the source, and is selectable by the watermark-key filter on DescribeImages.
Emulator: the copy's watermark never appears (last read {}), and the key filter returns [].
Why: a client that tracks image provenance by watermark cannot follow copies.
Fix: CopyImage watermark propagation and the DescribeImages watermark filter.
Checks: ec2.image-watermark-carries-into-copy-and-outlives-source-detach, ec2.image-watermark-key-filter-follows-copies-after-source-detach.

Cause 6 of 10: AttachImageWatermark name character-set refusal wording.
AWS: refuses a watermark name outside the allowed character set with AWS's own InvalidParameterValue text; recorded behavior only.
Emulator: "Invalid value '<name>' for watermarkName. A watermark name carries alphanumeric characters and the punctuation '()[] ./-'@_'" — the emulator's own template (variable part is the submitted name).
Why: unmatched refusal message.
Fix: AttachImageWatermark validation message.
Checks: ec2.attach-image-watermark-name-outside-character-set-rejected.

Cause 7 of 10: CreateReplaceRootVolumeTask never actually replaces the root volume.
AWS: the task detaches the original and attaches a new root volume; with DeleteReplacedRootVolume=false the original survives, detached.
Emulator: after the task the root volume is unchanged (replaced=False); the root is still the original volume id.
Why: a client that uses ReplaceRootVolume to reimage or roll back an instance gets no change at all.
Fix: the CreateReplaceRootVolumeTask handler and the instance's root-volume state.
Checks: ec2.replace-root-volume-keeps-original-detached-when-not-deleting, ec2.replace-root-volume-with-existing-volume-accepts-initialization-rate-and-attaches-it.

Cause 8 of 10: ReplaceRootVolume accepts an image of a foreign architecture.
AWS: refuses an ImageId whose architecture does not match the instance.
Emulator: accepts it.
Why: an unbootable root volume is reported as applied.
Fix: CreateReplaceRootVolumeTask image validation.
Checks: ec2.replace-root-volume-foreign-architecture-image-rejected.

Cause 9 of 10: DescribeReplaceRootVolumeTasks does not record snapshot and image sources, and the public image catalog carries only one Amazon Linux 2023 AMI.
AWS: each task records the SnapshotId or ImageId it was created from, and the catalog offers more than one AL2023 image.
Emulator: the check cannot even find two AL2023 AMIs ("expected at least two Amazon Linux 2023 AMIs, found 1"), and the task does not carry its source.
Why: callers cannot tell what a task restored from.
Fix: the replace-root-volume task state and the seeded public image catalog.
Checks: ec2.replace-root-volume-tasks-record-snapshot-and-image-sources.

Cause 10 of 10: ReplaceIamInstanceProfileAssociation on a stopped instance.
AWS: refuses the replacement on a stopped instance.
Emulator: accepts it.
Why: a profile swap that AWS would not permit reads as applied.
Fix: ReplaceIamInstanceProfileAssociation instance-state check.
Checks: ec2.replace-iam-profile-on-stopped-instance-rejected.

## Evidence
Replay excerpts:
- launch-from-encrypted-snapshot-ami-keeps-the-snapshot-key: "with no KmsKeyId in the launch the root volume must keep the snapshot's key 'arn:aws:kms:us-west-2:…:key/…', got None"
- launch-from-own-encrypted-snapshot-keeps-the-snapshot-kms-key: "the restored volume reads Encrypted=False"
- encrypted-mapping-of-an-owned-encrypted-snapshot-keeps-the-snapshot-key: "restored volume must stay under the snapshot's key; KmsKeyId is absent"
- copy-image-keeps-each-snapshot-encryption-state-on-a-two-snapshot-ami: "the Encrypted=True volume's snapshot read Encrypted=True"
- image-watermark-carries-into-copy-and-outlives-source-detach: "the watermark on the copy not reached within 5s; last read {}"
- image-watermark-key-filter-follows-copies-after-source-detach: "copy should carry exactly the source key, got []"
- attach-image-watermark-name-outside-character-set-rejected: answered ('InvalidParameterValue', "Invalid value 'sim2real-origin…#approved' for watermarkName. A watermark name carries alphanumeric characters and the punctuation '()[] ./-'@_'")
- replace-root-volume-keeps-original-detached-when-not-deleting: "the root volume is 'vol-000000000000000ab', which is not a new volume in place of the original"
- replace-root-volume-task-client-token-retry-replaces-the-root-once (owned elsewhere) shows the same shape: "after the task the root volume is unchanged (replaced=False)"
- replace-root-volume-tasks-record-snapshot-and-image-sources: "expected at least two Amazon Linux 2023 AMIs, found 1"

## Steps to Reproduce
Boot the emulator and replay the suite. Causes 1-5 are read-backs after CopyImage/RunInstances; cause 7 creates a ReplaceRootVolume task and re-reads the instance's root volume; causes 6, 8 and 10 send one request AWS refuses.
