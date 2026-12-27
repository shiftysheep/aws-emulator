Issue-Source: trace-sweep-divergence
Issue-Trace: kdav2-enhanced-snapshot-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kdav2-enhanced-snapshot-refusals kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals kinesisanalyticsv2-custom-snapshot-restore-names-exactly-one-identifier
Issue-Shape-Id: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Key: kinesisanalyticsv2|CreateSnapshot|4xx->4xx|$.__type
Issue-Key: kinesisanalyticsv2|UpdateApplication|4xx->2xx|$.Message
Issue-Key: kinesisanalyticsv2|UpdateApplication|4xx->2xx|$.__type
Issue-Key: kinesisanalyticsv2|UpdateApplication|4xx->2xx|status
Issue-Key: kinesisanalyticsv2|UpdateApplication|4xx->4xx|$.Message
Issue-Key: kinesisanalyticsv2|UpdateApplication|4xx->4xx|$.__type
Issue-Key: kinesisanalyticsv2|DescribeApplication|2xx->2xx|$.ApplicationDetail.ApplicationVersionId
Issue-Related: 20261217T024349Z-kinesisanalyticsv2-snapshot-and-application-error-messages-diverge-from-aws.md
Issue-Finder-Service: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Trace-Services: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# UpdateApplication skips custom-snapshot restore identifier validation and CreateSnapshot mis-types state refusal

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApplication

## Description
Four divergences in which the emulator reaches the WRONG outcome, not merely the wrong wording: a snapshot refusal is raised as the wrong modeled error, and an invalid RESTORE_FROM_CUSTOM_SNAPSHOT update is ACCEPTED, which then corrupts the application's version state and turns a later legitimate refusal into a version conflict. All four causes must be closed before this issue is submitted.

Cause 1 of 4 - CreateSnapshot against an application that is not RUNNING raises the wrong error type.
AWS: Smithy: CreateSnapshot is bound to InvalidApplicationConfigurationException (client, httpError 400, defaulted) as well as ResourceInUseException; snapshot creation requires the source application to be in RUNNING state. Recorded behavior: HTTP 400, __type InvalidApplicationConfigurationException, Message "Application is not in Running state. Please retry when the application is running." - wholly fixed text; the application name and its current status are NOT interpolated.
Emulator: HTTP 400, but __type ResourceInUseException and Message "Application <name> is in <STATUS> status. Snapshot creation is only allowed when application is in RUNNING status" - a different modeled error shape plus a rewritten message that interpolates the application name and status.
Why: the error code is what SDK clients branch on. ResourceInUseException reads as a transient conflict with a concurrent operation (retry the same call); InvalidApplicationConfigurationException tells the caller the application's configuration/state is wrong and the app must be started first. A client following AWS's contract retries forever against the emulator.
Fix: the CreateSnapshot handler's application-state precondition check - it must raise InvalidApplicationConfigurationException with AWS's fixed message, not ResourceInUseException.
Traces: kdav2-enhanced-snapshot-refusals#task#3, plus kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#6.

Cause 2 of 4 - UpdateApplication does not validate the exactly-one-identifier rule for RESTORE_FROM_CUSTOM_SNAPSHOT and returns 200.
AWS: Smithy: UpdateApplication is bound to InvalidArgumentException (client, httpError 400, defaulted) and carries ApplicationConfigurationUpdate, whose application-restore configuration selects an ApplicationRestoreType; the exactly-one-of rule is recorded behavior only. Recorded behavior: HTTP 400, __type InvalidArgumentException, Message "Exactly one of SnapshotName (for APPLICATION_SNAPSHOTS_LEGACY SnapshotMode) or SnapshotArn (for ENHANCED_SNAPSHOTS SnapshotMode) must be provided for the application restore type : RESTORE_FROM_CUSTOM_SNAPSHOT" - wholly fixed text (including the space before the colon); no request values are interpolated. The rule: when ApplicationRestoreType is RESTORE_FROM_CUSTOM_SNAPSHOT, exactly one of SnapshotName or SnapshotArn must be present - neither zero nor both.
Emulator: returns HTTP 200 with a full ApplicationDetail, emitting no $.__type and no $.Message at all. The invalid restore configuration is accepted.
Why: the caller believes a restore configuration AWS rejects was persisted, and the error that should have told it which identifier to supply never arrives. Worse, the accepted call mutates state (see Causes 3 and 4).
Fix: the UpdateApplication handler's ApplicationConfigurationUpdate validation - add the RESTORE_FROM_CUSTOM_SNAPSHOT exactly-one-of SnapshotName/SnapshotArn check, raising InvalidArgumentException BEFORE any state mutation or version bump.
Traces: kinesisanalyticsv2-custom-snapshot-restore-names-exactly-one-identifier#task#3.

Cause 3 of 4 - the follow-up invalid UpdateApplication is refused as a version conflict instead of an argument error.
AWS: Smithy: UpdateApplication is bound to both InvalidArgumentException (400, defaulted) and ConcurrentModificationException (409). Recorded behavior: HTTP 400, __type InvalidArgumentException, with the same fixed "Exactly one of SnapshotName ... RESTORE_FROM_CUSTOM_SNAPSHOT" message as Cause 2 - because the preceding invalid update was rejected, CurrentApplicationVersionId is still valid and the argument error is what surfaces.
Emulator: HTTP 400 with __type ConcurrentModificationException and Message "The provided application version ID does not match the most recent version for the application." Hypothesis: because Cause 2 accepted the invalid update and bumped the version, the CurrentApplicationVersionId the caller legitimately sends is now stale, and the version check fires before any argument validation.
Why: the caller is told to re-read the application and retry with a newer version id, when the real and only problem is the restore-identifier argument. Retrying with the refreshed version id just repeats the wrong acceptance.
Fix: the UpdateApplication handler - restore-configuration argument validation must run and the invalid update must not advance the version; the order of the version check versus argument validation follows from that.
Traces: kinesisanalyticsv2-custom-snapshot-restore-names-exactly-one-identifier#task#4, plus #task#5.

Cause 4 of 4 - DescribeApplication reports an application version advanced by a request AWS rejected.
AWS: Smithy: DescribeApplication returns ApplicationDetail.ApplicationVersionId (ApplicationVersionId, range 1..999999999). Recorded behavior: HTTP 200 with ApplicationVersionId still at its pre-update value, because the invalid RESTORE_FROM_CUSTOM_SNAPSHOT update in Cause 2 was refused and a refused update never increments the version. In this fixture that value is 1 (the application had never been successfully updated).
Emulator: HTTP 200 but ApplicationVersionId is one greater than it should be (2 where AWS reports 1) - the rejected update was counted as a successful one.
Why: ApplicationVersionId is the optimistic-concurrency token for every subsequent UpdateApplication, DeleteApplication* and AddApplication* call. An off-by-one version desynchronises every client that caches it, and it silently claims a configuration change happened that AWS never applied.
Fix: UpdateApplication's state mutation - the version counter must only advance on a request that is fully validated and applied; this falls out of fixing Cause 2.
Traces: kinesisanalyticsv2-custom-snapshot-restore-names-exactly-one-identifier#task#6.

Note: the open issue "Kinesis Analytics V2 is entirely unreachable: router refuses every request with AmbiguousService" does NOT cover these - the replay shows these operations being dispatched and answered.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 4 divergence clusters (7 affected steps):

1) CreateSnapshot, kdav2-enhanced-snapshot-refusals#task#3, expected 400 / actual 400:
   $.__type   expected "InvalidApplicationConfigurationException", got "ResourceInUseException"
   $.Message  expected "Application is not in Running state. Please retry when the application is running."
              got "Application sim2real-probe-esnap-app-042855b7 is in READY status. Snapshot creation is only allowed when application is in RUNNING status"
   (also affects kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#6)

2) UpdateApplication, kinesisanalyticsv2-custom-snapshot-restore-names-exactly-one-identifier#task#3, expected 400 / actual 200:
   status   expected 400, got 200
   $.__type expected "InvalidArgumentException", got None (absent)
   $.Message expected "Exactly one of SnapshotName (for APPLICATION_SNAPSHOTS_LEGACY SnapshotMode) or SnapshotArn (for ENHANCED_SNAPSHOTS SnapshotMode) must be provided for the application restore type : RESTORE_FROM_CUSTOM_SNAPSHOT", got None (absent)

3) UpdateApplication, kinesisanalyticsv2-custom-snapshot-restore-names-exactly-one-identifier#task#4, expected 400 / actual 400:
   $.__type  expected "InvalidArgumentException", got "ConcurrentModificationException"
   $.Message expected the same "Exactly one of SnapshotName ... RESTORE_FROM_CUSTOM_SNAPSHOT" text,
             got "The provided application version ID does not match the most recent version for the application."
   (also affects #task#5 of the same fixture)

4) DescribeApplication, kinesisanalyticsv2-custom-snapshot-restore-names-exactly-one-identifier#task#6, expected 200 / actual 200:
   $.ApplicationDetail.ApplicationVersionId expected 1, got 2

The application names and the literal version numbers above are this recording's values; the requirements are the error codes, the fixed message texts, and the rule that a refused update does not advance the version.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: create a KDA v2 application, leave it in READY (do not start it), then call CreateSnapshot against it (kdav2-enhanced-snapshot-refusals#task#3). Expect 400 InvalidApplicationConfigurationException with "Application is not in Running state. Please retry when the application is running."; the emulator returns 400 ResourceInUseException with a rewritten message.
3. Cause 2: call UpdateApplication with an ApplicationConfigurationUpdate whose ApplicationRestoreType is RESTORE_FROM_CUSTOM_SNAPSHOT and which supplies neither SnapshotName nor SnapshotArn (or supplies both) - kinesisanalyticsv2-custom-snapshot-restore-names-exactly-one-identifier#task#3. Expect 400 InvalidArgumentException; the emulator returns 200.
4. Cause 3: repeat the same invalid UpdateApplication with the CurrentApplicationVersionId that was current before step 3 (#task#4, #task#5). Expect the same 400 InvalidArgumentException; the emulator returns 400 ConcurrentModificationException about a stale version id.
5. Cause 4: call DescribeApplication on that application (#task#6) and read ApplicationDetail.ApplicationVersionId. Expect the pre-update version (1 in this fixture); the emulator reports it incremented (2).
