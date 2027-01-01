Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__kms.replace-root-from-ami-keeps-the-larger-size-and-the-customer-key ec2__kms.replace-root-volume-with-a-prepared-cmk-volume-keeps-its-attributes-and-not-delete-on-termination
Issue-Key: ec2__kms.replace-root-from-ami-keeps-the-larger-size-and-the-customer-key|_assert_root#30|AssertionError|assert replaced["Size"] == gib, (
Issue-Key: ec2__kms.replace-root-volume-with-a-prepared-cmk-volume-keeps-its-attributes-and-not-delete-on-termination|run#23|AssertionError|assert root[0]["Ebs"]["DeleteOnTermination"] is False, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: 806c094990d1f283e6b86a26d7b0d5dec326a86c

# ec2__kms: 2 net-new causes — CreateReplaceRootVolumeTask shrinks the root to the AMI's snapshot size and marks an attached pre-existing volume delete-on-termination

> _Note: this issue was identified against the code base at commit `806c094990d1f283e6b86a26d7b0d5dec326a86c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReplaceRootVolumeTask

## Description
Two net-new root causes in the emulator's root-volume replacement, both observable on an instance whose root is a customer-managed-key volume. Each must be closed separately.

Cause 1 of 2: replacing the root from an AMI shrinks the volume to the AMI's snapshot size.
AWS: CreateReplaceRootVolumeTask(ImageId=...) restores the AMI onto a new root volume sized at the LARGER of the instance's current root volume size and the AMI's root snapshot size — a 10 GiB current root replaced from an 8 GiB AMI yields a 10 GiB replacement, keeping the volume type and the customer key of the volume it replaces. Smithy: CreateReplaceRootVolumeTask.ImageId -> ImageId, errors: [] (the sizing rule is recorded behavior).
Emulator: the replacement root reads the AMI's size (8 GiB), discarding the larger current size.
Why: a caller that has grown its root volume loses capacity on every AMI-based root replacement — the guest comes back with a smaller disk than it had, and any partition/filesystem sized for the larger volume no longer fits.
Fix: the CreateReplaceRootVolumeTask handler's sizing of the replacement volume (and the volume state it writes).
Traces: ec2__kms.replace-root-from-ami-keeps-the-larger-size-and-the-customer-key.

Cause 2 of 2: replacing the root with a pre-existing volume reports DeleteOnTermination=true.
AWS: CreateReplaceRootVolumeTask(VolumeId=<an existing volume>) attaches that volume as the root and the instance's block device mapping for the root device reports Ebs.DeleteOnTermination=false — a volume the caller created and handed in is not taken over by the instance's lifecycle, even when the original root mapping was DeleteOnTermination=true. The attached volume keeps its own prepared attributes (size, type, Iops, Throughput, Encrypted and its KMS key).
Emulator: after the task succeeds, the root mapping reports Ebs.DeleteOnTermination=true.
Why: the caller's volume is silently enrolled for deletion with the instance, so terminating the instance destroys a volume AWS would have preserved — data loss a client has no way to anticipate.
Fix: the CreateReplaceRootVolumeTask handler's attachment of a caller-supplied VolumeId and the DeleteOnTermination it records in the instance's block device mapping.
Traces: ec2__kms.replace-root-volume-with-a-prepared-cmk-volume-keeps-its-attributes-and-not-delete-on-termination.

## Evidence
Replayed behavioral checks, expected (AWS) vs actual (emulator):
1. ec2__kms.replace-root-from-ami-keeps-the-larger-size-and-the-customer-key — with a current root of 10 GiB and an AMI root snapshot of 8 GiB, expected the replacement root volume Size to be the larger (10); got 8 ('current root 10 GiB over AMI root 8 GiB: the replacement root is 8 GiB, expected 10'). The 10/8 figures are this run's values; the requirement is max(current root size, AMI snapshot size).
2. ec2__kms.replace-root-volume-with-a-prepared-cmk-volume-keeps-its-attributes-and-not-delete-on-termination — after the task reached TaskState 'succeeded' with the prepared volume as root, expected instance BlockDeviceMappings[root].Ebs.DeleteOnTermination is False; got True ('the original root volume was delete-on-termination, and the replacement reports DeleteOnTermination=True').

## Steps to Reproduce
1. Cause 1: create a KMS key, RunInstances with a root BlockDeviceMapping of 10 GiB encrypted under it, wait for running, then CreateReplaceRootVolumeTask(InstanceId=..., ImageId=<an AMI whose root snapshot is 8 GiB>). When the task reaches 'succeeded', DescribeVolumes on the new root volume and read Size — AWS reports 10, the emulator reports 8.
2. Cause 2: with the same instance (original root mapping DeleteOnTermination=true), CreateVolume a 10 GiB gp3 volume (Iops/Throughput set, Encrypted under a second CMK), then CreateReplaceRootVolumeTask(InstanceId=..., VolumeId=<that volume>). When the task reaches 'succeeded', DescribeInstances and read BlockDeviceMappings[<root device>].Ebs.DeleteOnTermination — AWS reports false, the emulator reports true.
