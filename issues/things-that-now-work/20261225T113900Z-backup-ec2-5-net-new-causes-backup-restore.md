Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested backup__ec2.copy-job-mints-an-independent-ec2-snapshot backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected
Issue-Key: backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image|run#44|AssertionError|assert rjob["Status"] == "COMPLETED", (
Issue-Key: backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data|run#36|AssertionError|assert ended["Status"] == "COMPLETED", (
Issue-Key: backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source|run#41|AssertionError|assert restored_job["Status"] == "COMPLETED", (
Issue-Key: backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested|run#32|AssertionError|assert rjob["Status"] == "COMPLETED", (
Issue-Key: backup__ec2.copy-job-mints-an-independent-ec2-snapshot|_snapshot_of#30|AssertionError|assert found, f"an EBS recovery point ARN names an EC2 snapshot; got {rp_arn!r}"
Issue-Key: backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected|run#35|AssertionError|assert got == ("InvalidParameterValue", managed), (
Issue-Key: backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected|run#46|AssertionError|assert got == expected, f"DeregisterImage of the backup's image answered {got!r}"
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.ec2#AmazonEC2
Issue-Commit: 2ae31ff15afc8bf00f137159c954764115e45082

# backup__ec2: 5 net-new causes — Backup restore of EC2/EBS recovery points never creates a resource, a copy job's destination recovery point is not an EC2 snapshot, and the two Backup-managed EC2 refusals carry the wrong code/wording

> _Note: this issue was identified against the code base at commit `2ae31ff15afc8bf00f137159c954764115e45082`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartRestoreJob

## Description
Five distinct root causes in the AWS Backup <-> EC2 cross-service surface, all grounded in failing behavioral checks listed under `### backup__ec2`. None is marked ALREADY FILED or OWNED, and no open issue covers them (the nearest open Backup issues — 20261221T234750Z-backup-efs-reopens-an-efs-backup-job-still.md, 20261221T034316Z-backup-startbackupjob-accepts-recoverypointtags-with-a-reserved-aws.md — are about EFS backup jobs never leaving CREATED and about RecoveryPointTags validation, not about restore, copy, or EC2-side refusals).

=== Cause 1 of 5: StartRestoreJob of an EC2 (instance) recovery point never restores anything ===
AWS: StartRestoreJob (Smithy: PUT /restore-jobs, input RecoveryPointArn/Metadata required, ResourceType, CopySourceTagsToRestoredResource; errors InvalidParameterValueException, InvalidRequestException, MissingParameterValueException, ResourceNotFoundException, ServiceUnavailableException) accepts a restore of an EC2 recovery point (an `arn:<partition>:ec2:<region>::image/ami-...` AMI minted by the backup job) and actually launches an instance. DescribeRestoreJob then reaches Status COMPLETED and publishes CreatedResourceArn shaped `arn:<partition>:ec2:<region>:<account>:instance/i-<hex>` naming a NEW instance, which comes up with the backup image, the InstanceType/SubnetId/SecurityGroupIds given in Metadata, and eventually passes both status checks. Recorded behavior only for the restore mechanics; the model states only the member set, including CreatedResourceArn on DescribeRestoreJob.
Emulator: the restore job is accepted but settles at Status 'FAILED' with StatusMessage 'this emulator performs no restore of a EC2 recovery point, so no resource was created'. No CreatedResourceArn is published and no instance exists. The StatusMessage is emulator-authored prose (it even says "this emulator"), which AWS never emits, and it is served to clients as a real AWS status message.
Why: a client that restores an EC2 backup gets a terminal FAILED job and no instance, so every disaster-recovery flow built on Backup — restore, verify, re-point — fails at the first step, and a client that logs the StatusMessage records a message that identifies the emulator rather than any AWS failure reason.
Fix: the backup service's StartRestoreJob handler and its restore materialization for ResourceType EC2 — it must create the instance from the recovery point's AMI honouring the Metadata keys, record CreatedResourceArn, and drive the restore job to COMPLETED.
Traces: backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image, backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data, backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source.

=== Cause 2 of 5: StartRestoreJob of an EBS (volume) recovery point never restores anything ===
AWS: the same operation, for an EBS recovery point (an `arn:<partition>:ec2:<region>::snapshot/snap-...` ARN), creates a new EBS volume from that snapshot and the restore job reaches COMPLETED with CreatedResourceArn naming the created volume; whether the source resource's tags land on the restored volume is governed by the restore metadata/CopySourceTagsToRestoredResource, which is exactly what the check differentiates. Recorded behavior only.
Emulator: the restore job settles at Status 'FAILED' with StatusMessage 'this emulator performs no restore of a EBS recovery point, so no resource was created'; no volume is created and no CreatedResourceArn is published. Same emulator-authored StatusMessage defect as Cause 1, with the resource type substituted.
Why: no EBS recovery point can be restored, so the tag-propagation behaviour a client depends on (restored volume carries source tags only when the copy is requested) can never be observed, and restore-from-snapshot automation gets a hard FAILED.
Fix: the backup service's StartRestoreJob handler and its restore materialization for ResourceType EBS — create the volume from the snapshot behind the recovery point, apply or withhold source tags per the request, record CreatedResourceArn, and complete the job.
Traces: backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested.

=== Cause 3 of 5: a completed copy job of an EBS recovery point publishes a backup recovery-point ARN and mints no second snapshot ===
AWS: a Backup copy of an EBS recovery point into another vault produces a SECOND EC2 snapshot; DescribeCopyJob's CopyJob.DestinationRecoveryPointArn for that copy is the destination snapshot's EC2 ARN, shaped `arn:<partition>:ec2:<region>::snapshot/snap-<hex>`, and that snapshot is a different id from the source recovery point's snapshot and carries the recovery point tags. (Smithy documents CopyJob.DestinationRecoveryPointArn only as "An ARN that uniquely identifies a destination recovery point" with a generic backup-ARN example, so the EBS-specific shape is recorded behavior only — and the emulator itself already mints the EC2-snapshot form for StartBackupJob's RecoveryPointArn, so it is internally inconsistent.) Deleting the copy's recovery point then removes only the copy's snapshot, never the source's.
Emulator: the copy job completes but DestinationRecoveryPointArn comes back shaped `arn:aws:backup:<region>:<account>:recovery-point:<uuid>` — a backup-service recovery-point ARN naming no EC2 snapshot. Because no snapshot is named, no second snapshot exists to describe, tag-check, or delete.
Why: a client that resolves a copy's destination recovery point to the underlying EBS snapshot (to check its state, read its tags, or size the copy) cannot parse the ARN at all, and the independence guarantee between a copy and its source cannot be relied on because the copy never materialises its own snapshot.
Fix: the backup service's StartCopyJob/DescribeCopyJob handling and the copy materialization for EBS recovery points — mint a real destination EC2 snapshot carrying the recovery point tags and publish its EC2 snapshot ARN as DestinationRecoveryPointArn, the same ARN form StartBackupJob already produces.
Traces: backup__ec2.copy-job-mints-an-independent-ec2-snapshot.

=== Cause 4 of 5: DeleteSnapshot's Backup-managed refusal is emulator-worded and interpolates the snapshot id ===
AWS: ec2 DeleteSnapshot on a snapshot owned by AWS Backup is refused with error code `InvalidParameterValue` and this message, whose text is ENTIRELY fixed — it contains no value from the request or from state, not even the snapshot id: "This snapshot is managed by the AWS Backup service and cannot be deleted via EC2 APIs. If you wish to delete this snapshot, please do so via the Backup console." The snapshot stays `completed` and the recovery point stays COMPLETED. (EC2 is ec2Query and does not model per-operation error shapes, so the code/message pair is recorded behavior only.)
Emulator: the code is right (`InvalidParameterValue`) but the message is emulator-authored and templated on the snapshot id: "The snapshot snap-<hex> is managed by AWS Backup. Use AWS Backup to delete it." (recorded instance: `The snapshot snap-00000000000000152 is managed by AWS Backup. Use AWS Backup to delete it.` — the id in that one run fills the emulator's template and is not part of the requirement; AWS's template has no such slot).
Why: clients and operators that match on the refusal text (runbooks, log scrapers, tests that distinguish a Backup-owned snapshot from an in-use one) do not match, and the message points at "AWS Backup" generically instead of naming the Backup console as the remediation AWS documents.
Fix: the ec2 DeleteSnapshot handler's Backup-managed-snapshot refusal — emit AWS's fixed sentence pair verbatim with no interpolated id.
Traces: backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected.

=== Cause 5 of 5: DeregisterImage's Backup-managed refusal uses the wrong error code AND the wrong message ===
AWS: ec2 DeregisterImage on an AMI owned by AWS Backup is refused with error code `AuthFailure` and this fixed message, again carrying no request or state value: "This image is managed by AWS Backup and cannot be deleted via EC2 APIs. To delete this image, please use the AWS Backup APIs, CLI, or console." The image stays `available` and the recovery point stays COMPLETED. Recorded behavior only (ec2Query models no per-operation error shapes).
Emulator: answers code `InvalidParameterValue` — a different error class entirely, which clients classify as a bad-parameter retry-never rather than an authorization refusal — with the emulator-authored, id-interpolated message "The image ami-<hex> is managed by AWS Backup. Use AWS Backup to delete it." (recorded instance: `The image ami-000000100920c73a0 is managed by AWS Backup. Use AWS Backup to delete it.`; the ami id is this run's value filling the emulator's template, not part of AWS's text).
Why: a client branching on the error code takes the wrong branch (parameter error vs. authorization refusal), and nothing in the answer tells it the AWS Backup APIs/CLI/console are the path to delete the image.
Fix: the ec2 DeregisterImage handler's Backup-managed-image refusal — classify it as AuthFailure and emit AWS's fixed sentence pair verbatim.
Traces: backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected.

## Evidence
Cause 1 — expected: DescribeRestoreJob Status 'COMPLETED' with CreatedResourceArn matching arn:[^:]+:ec2:<region>:<account>:instance/i-[0-9a-f]{8,17}. Actual: AssertionError: restore ended 'FAILED': 'this emulator performs no restore of a EC2 recovery point, so no resource was created' (three checks, identical message).

Cause 2 — expected: DescribeRestoreJob Status 'COMPLETED' with a created EBS volume. Actual: AssertionError: default restore ended 'FAILED': 'this emulator performs no restore of a EBS recovery point, so no resource was created'.

Cause 3 — expected: DescribeCopyJob -> CopyJob.DestinationRecoveryPointArn matching arn:[^:]+:ec2:<region>::snapshot/(snap-[0-9a-f]{8,17}) naming a NEW snapshot. Actual: AssertionError: an EBS recovery point ARN names an EC2 snapshot; got 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f47be8-6b73-b230-0000-000000000004'. (The SOURCE recovery point in the same flow parsed fine, so only the copy destination diverges.)

Cause 4 — expected: ('InvalidParameterValue', 'This snapshot is managed by the AWS Backup service and cannot be deleted via EC2 APIs. If you wish to delete this snapshot, please do so via the Backup console.'). Actual: ('InvalidParameterValue', 'The snapshot snap-00000000000000152 is managed by AWS Backup. Use AWS Backup to delete it.'). Fixed text diverges; the emulator additionally interpolates the snapshot id, a slot AWS's message does not have.

Cause 5 — expected: ('AuthFailure', 'This image is managed by AWS Backup and cannot be deleted via EC2 APIs. To delete this image, please use the AWS Backup APIs, CLI, or console.'). Actual: ('InvalidParameterValue', 'The image ami-000000100920c73a0 is managed by AWS Backup. Use AWS Backup to delete it.'). Both the error code and the message diverge.

## Steps to Reproduce
Common prefix (all causes): create an IAM role trusted by backup.amazonaws.com with AWSBackupServiceRolePolicyForBackup attached, and create a backup vault.

Cause 1 (EC2 restore): run an instance, StartBackupJob with ResourceArn arn:aws:ec2:<region>:<account>:instance/<i-id>, wait for the job to reach COMPLETED and take its RecoveryPointArn (an ec2 image ARN). Call StartRestoreJob(RecoveryPointArn=<that>, ResourceType='EC2', Metadata={InstanceType, SubnetId, SecurityGroupIds}, IamRoleArn=<role>, CopySourceTagsToRestoredResource=True), then poll DescribeRestoreJob. Observe Status 'FAILED' and the 'this emulator performs no restore of a EC2 recovery point' StatusMessage instead of COMPLETED + CreatedResourceArn naming a new instance.

Cause 2 (EBS restore): create a 1 GiB gp3 volume, StartBackupJob on arn:aws:ec2:<region>:<account>:volume/<vol-id>, wait for COMPLETED, then StartRestoreJob on the resulting snapshot recovery point and poll DescribeRestoreJob. Observe Status 'FAILED' with the 'no restore of a EBS recovery point' StatusMessage.

Cause 3 (copy): with two vaults src/dst, back up the volume into src, then StartCopyJob(RecoveryPointArn=<src rp>, SourceBackupVaultName=src, DestinationBackupVaultArn=<dst arn>, IamRoleArn=<role>) and poll DescribeCopyJob until COMPLETED. Read CopyJob.DestinationRecoveryPointArn: it is arn:aws:backup:...:recovery-point:<uuid>, not arn:aws:ec2:<region>::snapshot/snap-...; DescribeSnapshots can find no second snapshot for the copy.

Cause 4 (DeleteSnapshot): after the EBS backup job completes, call ec2 DeleteSnapshot on the snap-... id in the recovery point ARN and read the Error Code/Message.

Cause 5 (DeregisterImage): after the EC2 instance backup job completes, call ec2 DeregisterImage on the ami-... id in the recovery point ARN and read the Error Code/Message.
