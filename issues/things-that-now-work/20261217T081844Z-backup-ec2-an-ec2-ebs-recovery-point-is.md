Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__ec2.copy-job-mints-an-independent-ec2-snapshot backup__ec2.deleted-ebs-recovery-point-snapshot-seeding-a-volume-rejected backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested
Issue-Key: backup__ec2.copy-job-mints-an-independent-ec2-snapshot|_snapshot_of#23|AssertionError|assert found, f"an EBS recovery point ARN names an EC2 snapshot; got {rp_arn!r}"
Issue-Key: backup__ec2.deleted-ebs-recovery-point-snapshot-seeding-a-volume-rejected|run#25|AssertionError|assert match, f"an EBS recovery point is its snapshot; got an ARN shaped {rp_arn!r}"
Issue-Key: backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected|run#29|AssertionError|assert found, f"an EBS recovery point ARN names an EC2 snapshot; got {rp_arn!r}"
Issue-Key: backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected|run#41|AssertionError|assert found, f"the recovery point is shaped {point!r}, not an image"
Issue-Key: backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image|run#36|AssertionError|assert found, f"an EC2 recovery point is an image; got an ARN shaped {rp_arn!r}"
Issue-Key: backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data|run#32|AssertionError|assert re.fullmatch(rf"arn:[^:]+:ec2:{re.escape(ctx.region)}::image/ami-[0-9a-f]{{8,17}}",
Issue-Key: backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source|run#35|AssertionError|assert image_arn, f"the recovery point is shaped {done['RecoveryPointArn']!r}, not an image"
Issue-Key: backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested|run#23|AssertionError|assert re.fullmatch(
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.ec2#AmazonEC2
Issue-Commit: 6992f90482b7d1e8585d3a9d9c6a644a843d1bc9

# backup__ec2: an EC2/EBS recovery point is minted as a Backup-namespace recovery-point ARN instead of the native EC2 snapshot or AMI ARN, so every EC2 backup/copy/restore flow stops at the first read

> _Note: this issue was identified against the code base at commit `6992f90482b7d1e8585d3a9d9c6a644a843d1bc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBackupJob

## Description
Cause 1 of 1: for an EBS volume or an EC2 instance, the recovery point AWS Backup creates IS the underlying EC2 resource, and its RecoveryPointArn is that EC2 resource's ARN; the emulator instead mints an ARN in the Backup namespace. Every one of the eight backup__ec2 checks (0/8 passing for this service) stops at the first assertion that reads the recovery point ARN, so no EC2 copy, delete-protection or restore behaviour is exercised at all.

AWS: Smithy — StartBackupJob (PUT /backup-jobs) returns RecoveryPointArn targeting ARN, and DescribeBackupJob/ListRecoveryPointsByBackupVault report the same string; the model puts no pattern on it, so the form is recorded behavior only. For a resource ARN naming an EBS volume (arn:<partition>:ec2:<region>:<account-id>:volume/vol-<hex>), the completed job's RecoveryPointArn is the EC2 snapshot ARN arn:<partition>:ec2:<region>::snapshot/snap-<hex> — note the EMPTY account field, which is how EC2 words snapshot and image ARNs — and that snapshot is visible to EC2 DescribeSnapshots. For a resource ARN naming an EC2 instance (arn:<partition>:ec2:<region>:<account-id>:instance/i-<hex>), the RecoveryPointArn is the AMI ARN arn:<partition>:ec2:<region>::image/ami-<hex>, visible to EC2 DescribeImages and distinct from the instance's launch AMI. The hex id widths are EC2's 8-to-17 lower-case hex digits. These ARNs are what the dependent calls take: StartCopyJob's RecoveryPointArn, DeleteRecoveryPoint, EC2's own DeleteSnapshot/DeregisterImage ownership refusals for a Backup-owned snapshot/AMI, and GetRecoveryPointRestoreMetadata.

Emulator: the backup job reaches State COMPLETED (so the job itself is accepted and settled) but RecoveryPointArn is arn:<partition>:backup:<region>:<account-id>:recovery-point:<uuid> for both resource kinds — a Backup-namespace ARN with the account filled in and a UUID where EC2's snap-/ami- id belongs. The resource-type-specific ARN minting is missing: one generic recovery-point ARN is emitted whatever the backed-up resource is, and no EC2-side snapshot or image is addressable from it.

Why: a client cannot reach the artefact AWS created. It cannot hand the recovery point ARN to EC2 (DescribeSnapshots/DescribeImages, DeleteSnapshot, DeregisterImage) to see or probe the Backup-owned snapshot/AMI; it cannot tell a Backup-made snapshot from an EC2-made one, so the ownership refusals Backup relies on for protection are never reachable; and every restore/copy assertion that derives an instance or volume from the backup's image or snapshot is unreachable. The divergence is uniform across EBS and EC2 instance backups, which is why all eight checks in this service fail at the same step.

Fix: the StartBackupJob handler's recovery-point minting and the backup-job state it writes — choose the recovery point's identity from the backed-up resource's type, creating the real EC2 snapshot (for a volume) or image (for an instance) in the EC2 state and using that resource's ARN, with an empty account field, as the recovery point's ARN wherever it is reported (StartBackupJob output, DescribeBackupJob, ListRecoveryPointsByBackupVault, DescribeRecoveryPoint, copy-job source/destination).

Traces: backup__ec2.copy-job-mints-an-independent-ec2-snapshot, backup__ec2.deleted-ebs-recovery-point-snapshot-seeding-a-volume-rejected, backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected, backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected, backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image, backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data, backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source, backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested.

No open issue covers this: the open backup entries concern job-start refusal bodies (StartBackupJob window/Index/StartRestoreJob classification), GetBackupPlan's post-delete 200, events delivery, and the RAM/EFS/KMS pairings — none concerns the recovery point's ARN identity for EC2 resources.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; emulator serving, bootstrap_signal false. Per-service line: backup__ec2 0/8 (0%) 8 failed — all eight with the same diagnosis.

EBS volume backups (expected arn:<partition>:ec2:<region>::snapshot/snap-<8-17 hex>):
  backup__ec2.copy-job-mints-an-independent-ec2-snapshot — "AssertionError: an EBS recovery point ARN names an EC2 snapshot; got 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f1fc28-6cf2-d3e0-0000-000000000002'"
  backup__ec2.deleted-ebs-recovery-point-snapshot-seeding-a-volume-rejected — "AssertionError: an EBS recovery point is its snapshot; got an ARN shaped 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f1fc1a-95c2-17d5-0000-000000000002'"
  backup__ec2.ec2-delete-snapshot-of-backup-recovery-point-rejected — "AssertionError: an EBS recovery point ARN names an EC2 snapshot; got 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f1fbba-16c5-768a-0000-000000000002'"
  backup__ec2.restored-ebs-volume-carries-source-tags-only-when-copy-is-requested — "AssertionError: an EBS recovery point is its snapshot; got an ARN shaped 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f1fc11-a640-79ea-0000-000000000002'"

EC2 instance backups (expected arn:<partition>:ec2:<region>::image/ami-<8-17 hex>):
  backup__ec2.ec2-deregister-image-of-instance-recovery-point-rejected — "AssertionError: the recovery point is shaped 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f1fbf6-69b3-df14-0000-000000000002', not an image"
  backup__ec2.ec2-instance-restore-launches-a-running-instance-from-the-backup-image — "AssertionError: an EC2 recovery point is an image; got an ARN shaped 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f1fb84-20d0-f63a-0000-000000000002'"
  backup__ec2.ec2-restore-does-not-carry-the-source-instance-user-data — "AssertionError: the recovery point is shaped 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f1fbc0-1416-2da8-0000-000000000002', not an image"
  backup__ec2.ec2-restore-launches-a-separate-instance-beside-the-running-source — "AssertionError: the recovery point is shaped 'arn:aws:backup:us-west-2:000000000000:recovery-point:18f1fb9a-c58b-e0d7-0000-000000000002', not an image"

(The uuids, account and region above are per-run values; the requirement is the ARN FORM — service namespace ec2, empty account field, snapshot/snap-<hex> or image/ami-<hex> resource part.)

In every case the immediately preceding assertion, DescribeBackupJob State == 'COMPLETED', passed — the job settles, only the recovery point's identity is wrong.

Model evidence (services/service-com-amazonaws-backup-cryocontrollerusermanager/smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json):
  StartBackupJob -> PUT /backup-jobs; ResourceArn @required (ARN), output RecoveryPointArn (ARN) and IsParent — no pattern constrains the ARN form, so the native-EC2 form is recorded behavior only.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite simparity-behavioral-aws-v1.
3. EBS: create a gp3 volume with EC2, wait for 'available', then StartBackupJob with BackupVaultName=<vault>, ResourceArn=arn:<partition>:ec2:<region>:<account>:volume/<vol-id> and a role holding AWSBackupServiceRolePolicyForBackup. Poll DescribeBackupJob until State=='COMPLETED' and read RecoveryPointArn. Expect arn:<partition>:ec2:<region>::snapshot/snap-<8-17 lower-case hex>, resolvable through EC2 DescribeSnapshots; observe arn:<partition>:backup:<region>:<account>:recovery-point:<uuid>.
4. EC2 instance: run an instance, wait for 'running', then StartBackupJob with ResourceArn=arn:<partition>:ec2:<region>:<account>:instance/<i-id>. Poll DescribeBackupJob until COMPLETED and read RecoveryPointArn. Expect arn:<partition>:ec2:<region>::image/ami-<8-17 lower-case hex>, resolvable through EC2 DescribeImages and different from the launch AMI; observe the same Backup-namespace recovery-point ARN.
5. With the correct ARNs in place, the dependent steps become reachable: EC2 DeleteSnapshot/DeregisterImage on the Backup-owned artefact must be refused, StartCopyJob must mint an independent snapshot in the destination vault, and StartRestoreJob must create a new volume/instance.
