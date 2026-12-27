Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesisanalyticsv2.enhanced-snapshot-name-held-by-a-ready-snapshot-refuses-a-second-create
Issue-Shape-Id: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Key: kinesisanalyticsv2.enhanced-snapshot-name-held-by-a-ready-snapshot-refuses-a-second-create|run#33|AssertionError|assert again == ("ResourceInUseException", (
Issue-Finder-Service: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Trace-Services: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: d36c2339d1c09eb44962bb70c3fc940e3ce3a2f0

# kinesisanalyticsv2: CreateSnapshot refusing a name held by a READY snapshot uses its own wording instead of AWS's ResourceInUseException message

> _Note: this issue was identified against the code base at commit `d36c2339d1c09eb44962bb70c3fc940e3ce3a2f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSnapshot

## Description
One net-new root cause in the kinesisanalyticsv2 (Managed Service for Apache Flink, API version 2018-05-23) control plane, grounded in one failing behavioral check of this suite.

Cause 1 of 1: CreateSnapshot naming a snapshot that already exists is refused with the right error class but the wrong message text.
AWS: Smithy CreateSnapshot takes required ApplicationName (ApplicationName, @length 1..128, @pattern ^[a-zA-Z0-9_.-]+$) and required SnapshotName (SnapshotV2Name, @length 1..100, @pattern ^[a-zA-Z0-9_.-]+$), and declares ResourceInUseException (client, HTTP 400, httpError defaulted) among its errors. The message template itself is recorded behavior only: when the requested SnapshotName is already held by a snapshot in the account that has reached READY, AWS refuses HTTP 400 ResourceInUseException with the message "Snapshot with name <SnapshotName> already exists under account <accountId>. Delete the existing snapshot before reusing the name." The FIXED text is "Snapshot with name ", " already exists under account ", ". Delete the existing snapshot before reusing the name." — the name and the account id are NOT quoted, there is a period after the account id, and the second sentence is a fixed instruction. The only VARIABLE parts are the SnapshotName taken from the request and the caller's account id. The refusal is inert: the existing snapshot keeps its SnapshotArn, SnapshotStatus READY, SnapshotCreationTimestamp and SnapshotDescription, and ListSnapshotOperations for that name still lists only its original CreateSnapshot operation; after the snapshot is deleted the same name is accepted again.
Emulator: the error code ResourceInUseException is right, but the message reads "A snapshot named '<SnapshotName>' already exists in account '<accountId>'." — a different template entirely: the name and account id are single-quoted, the leading words are "A snapshot named" rather than "Snapshot with name", the preposition is "in" rather than "under", and the "Delete the existing snapshot before reusing the name." sentence is missing. (This is not covered by the open issue 20261222T191105Z-kinesisanalyticsv2-5-net-new-causes-createsnapshot-skips-the.md — none of its five causes is the duplicate-name refusal text — nor by 20261217T024349Z-kinesisanalyticsv2-updateapplication-skips-custom-snapshot-restore-identifier-validation-and.md, whose CreateSnapshot cause is the application-state refusal class.)
Why: a client that distinguishes a name collision from the other ResourceInUseException conditions on this operation, or that parses the colliding snapshot name out of the refusal text, matches neither the wording nor the quoting AWS uses, and never receives the remediation sentence AWS returns telling it to delete the existing snapshot first.
Fix: the CreateSnapshot handler's duplicate-snapshot-name refusal construction (the ResourceInUseException message template it builds for an existing snapshot name), not the detection — the collision itself is detected and the error class is already correct.
Traces: kinesisanalyticsv2.enhanced-snapshot-name-held-by-a-ready-snapshot-refuses-a-second-create.

## Evidence
Cause 1 — a FLINK-1_20 application in RUNNING with ApplicationSnapshotConfiguration {SnapshotsEnabled: false, SnapshotMode: ENHANCED_SNAPSHOTS}, one CreateSnapshot already settled to READY under <SnapshotName>; a second CreateSnapshot(ApplicationName=<app>, SnapshotName=<the same name>, SnapshotDescription='second use of the name'):
  expected ('ResourceInUseException', 'Snapshot with name <SnapshotName> already exists under account <accountId>. Delete the existing snapshot before reusing the name.')
  actual   ('ResourceInUseException', "A snapshot named '<SnapshotName>' already exists in account '<accountId>'.")
The check reported the actual pair with this run's values filling the template (a generated snapshot name and the emulator's account id); those values are not part of the requirement — the divergence is in the fixed text, the quoting of the two values and the dropped second sentence. Every assertion before it passed: the snapshot's ARN matched arn:<partition>:kinesisanalytics:<region>:<account>:snapshot/<name> and ListSnapshotOperations listed only the original CreateSnapshot, so only the refusal message diverges.

## Steps to Reproduce
Replay kinesisanalyticsv2.enhanced-snapshot-name-held-by-a-ready-snapshot-refuses-a-second-create against the emulator. In outline: create a FLINK-1_20 application whose code package is a ZIPFILE in S3 with ApplicationSnapshotConfiguration {SnapshotsEnabled: false, SnapshotMode: ENHANCED_SNAPSHOTS}; StartApplication with ApplicationRestoreType SKIP_RESTORE_FROM_SNAPSHOT and wait for RUNNING; CreateSnapshot under a fresh SnapshotName and poll DescribeSnapshotOperation/DescribeSnapshot until the snapshot is READY; then call CreateSnapshot again with the SAME ApplicationName and SnapshotName and compare the raised error's Code and Message with ('ResourceInUseException', 'Snapshot with name <SnapshotName> already exists under account <accountId>. Delete the existing snapshot before reusing the name.').
