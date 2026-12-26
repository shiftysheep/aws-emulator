Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__ec2.copy-job-mints-an-independent-ec2-snapshot backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested
Issue-Key: backup__ec2.copy-job-mints-an-independent-ec2-snapshot|_snapshot_of#30|AssertionError|assert found, f"an EBS recovery point ARN names an EC2 snapshot; got {rp_arn!r}"
Issue-Key: backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected|run#35|AssertionError|assert got == ("InvalidParameterValue", managed), (
Issue-Key: backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected|run#46|AssertionError|assert got == expected, f"DeregisterImage of the backup's image answered {got!r}"
Issue-Key: backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image|run#44|AssertionError|assert rjob["Status"] == "COMPLETED", (
Issue-Key: backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data|run#36|AssertionError|assert ended["Status"] == "COMPLETED", (
Issue-Key: backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source|run#41|AssertionError|assert restored_job["Status"] == "COMPLETED", (
Issue-Key: backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested|run#32|AssertionError|assert rjob["Status"] == "COMPLETED", (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.ec2#AmazonEC2
Issue-Commit: d6b79342021b0963a6f8431c5124b35c616838c3

# backup__ec2: 4 net-new causes — StartRestoreJob performs no EC2/EBS restore, StartCopyJob's destination recovery point keeps the Backup-namespace ARN, and EC2's DeleteSnapshot/DeregisterImage ownership refusals are emulator-worded

> _Note: this issue was identified against the code base at commit `d6b79342021b0963a6f8431c5124b35c616838c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartRestoreJob

## Description
Four distinct net-new root causes in the AWS Backup <-> EC2 pairing. They are net-new in the sense that the previously-resolved issue 20261217T081844Z-backup-ec2-an-ec2-ebs-recovery-point-is.md (RecoveryPointArn minting) now lets the source recovery point resolve, so each of these checks runs further and stops at a later step; cause 1 is the one place that ARN fix did not reach. Four causes must be closed before submitting.

Cause 1 of 4: StartCopyJob's DESTINATION recovery point is still minted as a Backup-namespace recovery-point ARN.
AWS: Smithy (services/service-com-amazonaws-backup-cryocontrollerusermanager) — StartCopyJob takes RecoveryPointArn/SourceBackupVaultName/DestinationBackupVaultArn and returns CopyJobId; DescribeCopyJob reports DestinationRecoveryPointArn. No pattern constrains the ARN, so the form is recorded behavior only: for an EBS-volume backup the copy job's destination recovery point IS an independent EC2 snapshot, and its ARN is the EC2 snapshot ARN arn:<partition>:ec2:<region>::snapshot/snap-<8-17 lower-case hex> — service namespace ec2, EMPTY account field — resolvable through EC2 DescribeSnapshots.
Emulator: the copy job completes but the destination recovery point ARN is arn:<partition>:backup:<region>:<account-id>:recovery-point:<uuid> — the Backup namespace, account filled in, a UUID where the snap- id belongs. The SOURCE recovery point in the same check already resolves, so only the copy-job side of the ARN minting is missing.
Why: a client cannot reach the copy's artefact at all — it cannot ask EC2 whether the copy is an independent snapshot, cannot read or delete it through EC2, and cannot tell a copied snapshot apart from the source's.
Fix: the StartCopyJob handler's destination recovery-point minting and the copy-job state it writes (DescribeCopyJob/ListCopyJobs/DescribeRecoveryPoint for the destination vault) — derive the destination recovery point's identity from the backed-up resource type exactly as StartBackupJob now does, creating the real EC2 snapshot in the EC2 state and reporting that snapshot's ARN.
Traces: backup__ec2.copy-job-mints-an-independent-ec2-snapshot.

Cause 2 of 4: EC2 DeleteSnapshot's refusal for a Backup-managed snapshot carries emulator-authored message text.
AWS: recorded behavior only (the EC2 Smithy model declares no modeled errors for DeleteSnapshot; EC2's ec2Query protocol carries untyped error codes). EC2 refuses DeleteSnapshot on a snapshot AWS Backup owns with HTTP 400, error code InvalidParameterValue and the FIXED sentence pair, with no variable parts at all: "This snapshot is managed by the AWS Backup service and cannot be deleted via EC2 APIs. If you wish to delete this snapshot, please do so via the Backup console." The snapshot stays 'completed' and the recovery point stays COMPLETED.
Emulator: the code is right (InvalidParameterValue) but the message is re-worded and echoes the snapshot id: "The snapshot <snapshot-id> is managed by AWS Backup. Use AWS Backup to delete it." (the snapshot id is a per-run value taken from the request; AWS's text names no id).
Why: a client that matches on AWS's documented refusal text — the only way to distinguish Backup ownership from the other InvalidParameterValue causes of DeleteSnapshot — does not recognise the refusal, and tooling that surfaces the message tells the operator to use the wrong remedy path.
Fix: the DeleteSnapshot handler's Backup-ownership validation branch — state AWS's fixed sentence pair verbatim and interpolate nothing into it.
Traces: backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected.

Cause 3 of 4: EC2 DeregisterImage's refusal for a Backup-managed AMI uses the wrong error code AND emulator-authored text.
AWS: recorded behavior only (no modeled errors on DeregisterImage in the EC2 model). EC2 refuses DeregisterImage of an AMI AWS Backup owns with HTTP 400 and error code AuthFailure — not InvalidParameterValue — and the FIXED sentence pair, with no variable parts: "This image is managed by AWS Backup and cannot be deleted via EC2 APIs. To delete this image, please use the AWS Backup APIs, CLI, or console." The image stays 'available' afterwards.
Emulator: answers error code InvalidParameterValue with "The image <ami-id> is managed by AWS Backup. Use AWS Backup to delete it." — wrong code class and re-worded text that echoes the AMI id AWS's text does not name.
Why: AuthFailure and InvalidParameterValue are different classes to every SDK and to retry/permission diagnostics; a caller keying on either the code or the message mis-classifies a Backup-ownership refusal as a bad-parameter error and never learns the AMI must be removed through Backup.
Fix: the DeregisterImage handler's Backup-ownership validation branch — answer AuthFailure and state AWS's fixed sentence pair verbatim.
Traces: backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected.

Cause 4 of 4: StartRestoreJob performs no restore at all for EC2 and EBS recovery points — the restore job settles FAILED with an emulator self-description.
AWS: Smithy — StartRestoreJob (PUT /restore-jobs) takes RecoveryPointArn, Metadata and IamRoleArn and returns RestoreJobId; DescribeRestoreJob reports Status and CreatedResourceArn. Status reaches COMPLETED and CreatedResourceArn names the resource the restore created: for an EBS recovery point a NEW EC2 volume (arn:<partition>:ec2:<region>:<account-id>:volume/vol-<hex>) carrying the snapshot's bytes, with the source volume's tags only when the restore metadata requests the tag copy; for an EC2-instance recovery point a NEW running instance launched from the backup's AMI, created beside — not replacing — the still-running source, and NOT carrying the source instance's UserData.
Emulator: the restore job reaches Status FAILED with StatusMessage "this emulator performs no restore of a EC2 recovery point, so no resource was created" (and the EBS wording "...of a EBS recovery point..."); no volume and no instance is ever created, so CreatedResourceArn names nothing. The message is the emulator describing itself, which is never any AWS status text.
Why: restore is the whole point of a backup. A client gets a terminal FAILED for a restore AWS completes, is told the service performs no restores, and can never obtain the restored volume or instance — so no restore-time behaviour (tag copying, user-data omission, side-by-side launch) is reachable.
Fix: the StartRestoreJob handler and the restore-job state it writes — carry out the restore against the EC2 state from the recovery point's resource type (create a volume from the snapshot, or launch an instance from the backup AMI), settle the job COMPLETED, and report the created resource's ARN in DescribeRestoreJob/ListRestoreJobs.
Traces: backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image, backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data, backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source, backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (bootstrap_signal false, 2404/3271 checks passed overall). Per-service line: backup__ec2 1/8 (12%) 7 failed. None of the seven is marked ALREADY FILED or OWNED by an open issue.

Cause 1 — backup__ec2.copy-job-mints-an-independent-ec2-snapshot:
  AssertionError: an EBS recovery point ARN names an EC2 snapshot; got 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f47b4c-f050-c3d6-0000-000000000004'
  (raised from _snapshot_of(ctx, dst_rp) — the COPY job's destination recovery point; the source recovery point read earlier in the same check passed. The uuid/account/region are per-run values; the requirement is the ARN form arn:<partition>:ec2:<region>::snapshot/snap-<hex>.)

Cause 2 — backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected:
  expected ('InvalidParameterValue', 'This snapshot is managed by the AWS Backup service and cannot be deleted via EC2 APIs. If you wish to delete this snapshot, please do so via the Backup console.')
  got      ('InvalidParameterValue', 'The snapshot snap-00000000000000152 is managed by AWS Backup. Use AWS Backup to delete it.')
  (snap-00000000000000152 is this run's id; AWS's message names no id.)

Cause 3 — backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected:
  expected ('AuthFailure', 'This image is managed by AWS Backup and cannot be deleted via EC2 APIs. To delete this image, please use the AWS Backup APIs, CLI, or console.')
  got      ('InvalidParameterValue', 'The image ami-000000100920c73a0 is managed by AWS Backup. Use AWS Backup to delete it.')
  (ami-000000100920c73a0 is this run's id; AWS's message names no id.)

Cause 4 — four checks, same diagnosis, all on DescribeRestoreJob Status:
  backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image — AssertionError: restore ended 'FAILED': 'this emulator performs no restore of a EC2 recovery point, so no resource was created'
  backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data — AssertionError: restore ended 'FAILED': 'this emulator performs no restore of a EC2 recovery point, so no resource was created'
  backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source — AssertionError: restore ended 'FAILED': 'this emulator performs no restore of a EC2 recovery point, so no resource was created'
  backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested — AssertionError: default restore ended 'FAILED': 'this emulator performs no restore of a EBS recovery point, so no resource was created'
  In all four the preceding DescribeBackupJob State == 'COMPLETED' assertion and the recovery-point ARN assertion passed, so the backup itself settles and only the restore is absent.

Related but not covering: the resolved 20261217T081844Z-backup-ec2-an-ec2-ebs-recovery-point-is.md fixed RecoveryPointArn minting for StartBackupJob; its fix is visible here (the source recovery points now resolve) but it did not reach StartCopyJob's destination, and the three later causes were unreachable while that one stood. No open backup issue concerns EC2 restore, copy-job ARNs, or EC2's Backup-ownership refusal text.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite simparity-behavioral-aws-v1 and read the backup__ec2 section.
3. Cause 1: create a gp3 volume with EC2, StartBackupJob against arn:<partition>:ec2:<region>:<account>:volume/<vol-id> into vault A with a role holding AWSBackupServiceRolePolicyForBackup, wait for DescribeBackupJob State=='COMPLETED', then StartCopyJob of that RecoveryPointArn into vault B. Poll DescribeCopyJob to COMPLETED and read DestinationRecoveryPointArn — expect arn:<partition>:ec2:<region>::snapshot/snap-<hex> resolvable through EC2 DescribeSnapshots; observe arn:<partition>:backup:<region>:<account>:recovery-point:<uuid>.
4. Cause 2: with the completed EBS backup's snapshot id, call EC2 DeleteSnapshot on it — expect HTTP 400 InvalidParameterValue with AWS's fixed two-sentence "This snapshot is managed by the AWS Backup service..." text and the snapshot still 'completed'; observe the re-worded id-echoing message.
5. Cause 3: run an instance, StartBackupJob against its instance ARN, wait for COMPLETED, then EC2 DeregisterImage on the backup's AMI — expect HTTP 400 AuthFailure with AWS's fixed "This image is managed by AWS Backup..." text; observe InvalidParameterValue with re-worded text.
6. Cause 4: StartRestoreJob for the EBS recovery point (with and without the source-tag copy in Metadata) and for the EC2-instance recovery point, then poll DescribeRestoreJob — expect Status COMPLETED and CreatedResourceArn naming a new volume / a new running instance beside the still-running source; observe Status FAILED with StatusMessage 'this emulator performs no restore of a EC2|EBS recovery point, so no resource was created' and no resource created.
