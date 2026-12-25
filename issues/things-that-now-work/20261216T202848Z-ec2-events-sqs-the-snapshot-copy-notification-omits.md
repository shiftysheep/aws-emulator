Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__events__sqs.snapshot-copy-emits-succeeded-notification-naming-source-and-copy ec2__events__sqs.volume-resize-emits-modify-volume-notification-carrying-its-request-id
Issue-Key: ec2__events__sqs.snapshot-copy-emits-succeeded-notification-naming-source-and-copy|run#36|AssertionError|assert detail.get("transferType") == "standard", (
Issue-Key: ec2__events__sqs.volume-resize-emits-modify-volume-notification-carrying-its-request-id|_wait_for#18|AssertionError|raise AssertionError(f"{label}: not reached in {limit_s:.0f}s, last read {seen!r}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# ec2__events__sqs: the snapshot-copy notification omits transferType and a volume resize publishes no modifyVolume notification (2 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopySnapshot

## Description
Cause 1 of 2: the 'EBS Snapshot Notification' for a completed copy carries no transferType.
AWS: recorded behavior only. The succeeded copy notification's detail names the source and the copy and carries transferType 'standard' for a standard (non time-based) snapshot copy.
Emulator: detail.transferType is absent (None).
Why: a consumer that branches on the transfer type of a copy (standard vs time-based) finds the field missing and cannot classify the copy.
Failing check: ec2__events__sqs.snapshot-copy-emits-succeeded-notification-naming-source-and-copy

Cause 2 of 2: ModifyVolume publishes no 'EBS Volume Notification' for the resize.
AWS: recorded behavior only. A volume resize publishes an EBS Volume Notification whose detail event is 'modifyVolume' for the volume, carrying the request-id of the ModifyVolume call that caused it, so a rule on the volume's notifications delivers it.
Emulator: no modifyVolume notification ever arrives for the resized volume ('modifyVolume event for vol-...: not reached in 5s, last read []').
Why: automation that tracks volume modification progress through events (the documented alternative to polling DescribeVolumesModifications) never fires.
Failing check: ec2__events__sqs.volume-resize-emits-modify-volume-notification-carrying-its-request-id

Fix: cause 1 in the EBS snapshot-notification event builder (populate transferType); cause 2 in the ModifyVolume handler's EBS Volume Notification publisher.

Traces: the two failing checks named above.

## Evidence
Cause 1 — Expected detail.transferType == 'standard'. Actual: AssertionError: detail.transferType None.
Cause 2 — Expected an EBS Volume Notification with detail.event 'modifyVolume' for the resized volume carrying the ModifyVolume request-id. Actual: AssertionError: modifyVolume event for vol-0000000000000008f: not reached in 5s, last read [].

## Steps to Reproduce
Cause 1: create a snapshot, CopySnapshot it, subscribe a queue to the EBS Snapshot Notification rule and read detail.transferType of the succeeded copy event.
Cause 2: create a volume, subscribe a queue to the EBS Volume Notification rule, call ModifyVolume to grow it, and read the queue.
