Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.annotation-writes-on-a-governance-retained-version-rejected s3.bucket-policy-statement-with-action-and-notaction-rejected-notaction-alone-accepted s3.directory-bucket-default-storage-class-rejected s3.legal-hold-read-through-a-delete-marker-rejected s3.object-writer-copy-with-exec-read-canned-acl-adds-one-read-grant s3.put-object-retention-event-hold-reads-back-and-release-fixes-the-retain-until-date s3.put-object-retention-event-hold-duration-past-its-maximum-rejected s3.queue-notification-padded-event-name-and-empty-filter-rules-rejected s3.replication-duplicate-rule-id-negative-priority-and-non-replica-storage-classes-rejected s3.replication-metrics-threshold-without-replication-time-and-empty-bucket-arn-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.annotation-writes-on-a-governance-retained-version-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: s3.bucket-policy-statement-with-action-and-notaction-rejected-notaction-alone-accepted|_refusal#26|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: s3.directory-bucket-default-storage-class-rejected|run#15|AssertionError|assert set_code == "NotImplemented", f"setting a directory bucket's default gave {set_code!r}"
Issue-Key: s3.legal-hold-read-through-a-delete-marker-rejected|run#19|AssertionError|assert (code, message) == expected, (
Issue-Key: s3.object-writer-copy-with-exec-read-canned-acl-adds-one-read-grant|run#23|AssertionError|assert len(put_grants) == 2 and owner_grant in put_grants, (
Issue-Key: s3|PutObjectRetention|InvalidArgument
Issue-Key: s3.queue-notification-padded-event-name-and-empty-filter-rules-rejected|_refused#26|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {out!r}")
Issue-Key: s3.replication-duplicate-rule-id-negative-priority-and-non-replica-storage-classes-rejected|_refused#18|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {out!r}")
Issue-Key: s3.replication-metrics-threshold-without-replication-time-and-empty-bucket-arn-rejected|_refused#21|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {out!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# s3: 9 net-new causes — unvalidated bucket policy, notification and replication configurations, object-lock refusals and ACL grants

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketReplication

## Description
Nine independent defects where S3 configuration writes are accepted without validation, or object-lock/ACL behaviour diverges.

Cause 1 of 9: an annotation write on a governance-retained version is accepted.
AWS: recorded behavior only — writing an object annotation on a version under GOVERNANCE retention is refused while the retention stands (as the other governance-protected writes are), with no new version created.
Emulator: returns 200 and writes the annotation (`ObjectVersionId`, `AnnotationName: 'reviewer'`).
Why: object-lock governance does not actually protect the version's annotations, so a retained record can be altered.
Fix: the annotation write path's object-lock check.
Traces: s3.annotation-writes-on-a-governance-retained-version-rejected.

Cause 2 of 9: PutBucketPolicy accepts a statement carrying both Action and NotAction.
AWS: recorded behavior only — a bucket policy statement that names both `Action` and `NotAction` is refused as a malformed policy; `NotAction` alone is accepted.
Emulator: answers HTTP 204 and stores the policy.
Why: a policy AWS would never accept is stored and then evaluated, so authorization decisions diverge from the real account's.
Fix: PutBucketPolicy's policy-document validation.
Traces: s3.bucket-policy-statement-with-action-and-notaction-rejected-notaction-alone-accepted.

Cause 3 of 9: setting a directory bucket's default storage class is refused with the wrong code.
AWS: recorded behavior only — the attempt is refused with code `NotImplemented` (the feature does not exist for directory buckets), not with an argument error.
Emulator: answers `InvalidArgument`.
Why: a client that distinguishes "unsupported on this bucket type" from "bad value" takes the wrong branch and retries with a different value forever.
Fix: the directory-bucket default-storage-class refusal's error code.
Traces: s3.directory-bucket-default-storage-class-rejected.

Cause 4 of 9: GetObjectLegalHold through a delete marker answers 404 NoSuchKey.
AWS: recorded behavior only — a versionless GetObjectLegalHold whose current version is a delete marker is refused HTTP 405 `MethodNotAllowed` with `The specified method is not allowed against this resource.`; reading the held version by VersionId still reports `Status: ON`. Smithy: GetObjectLegalHold models no errors, so this refusal is the data plane's delete-marker rule.
Emulator: answers `NoSuchKey` / `The specified key does not exist.` (HTTP 404).
Why: a client cannot tell a delete-marked key (whose versions still hold data) from a key that never existed.
Fix: the delete-marker handling in the object-lock read paths' error mapping.
Traces: s3.legal-hold-read-through-a-delete-marker-rejected.

Cause 5 of 9: the `aws-exec-read` canned ACL adds no second grant.
AWS: recorded behavior only — PutObject (and CopyObject) with `ACL=aws-exec-read` stores an ACL of exactly two grants: the owner's FULL_CONTROL plus one READ grant for the EC2 service's canonical user.
Emulator: the object's ACL holds the owner's FULL_CONTROL only (`[('CanonicalUser', 'FULL_CONTROL', True)]`).
Why: an AMI/bundle written with `aws-exec-read` is not readable by the service that canned ACL exists for.
Fix: the canned-ACL expansion in the object write path.
Traces: s3.object-writer-copy-with-exec-read-canned-acl-adds-one-read-grant.

Cause 6 of 9: PutObjectRetention refuses an event-based hold.
AWS: Smithy — PutObjectRetention takes an `ObjectLockRetention` payload and models no errors. Recorded behavior: a retention that places an event-based hold (a Mode without a settled RetainUntilDate) is accepted, reads back, and a later release fixes the retain-until date; only a duration past its documented maximum is refused.
Emulator: refuses every such call with `InvalidArgument` / `RetainUntilDate and Mode must both be supplied`, so neither the accepted hold nor the over-maximum refusal can be observed.
Why: event-based legal/retention holds are unusable, and the maximum-duration boundary is untestable.
Fix: PutObjectRetention's input validation — stop requiring RetainUntilDate for an event hold, and enforce the maximum duration instead.
Traces: s3.put-object-retention-event-hold-reads-back-and-release-fixes-the-retain-until-date, s3.put-object-retention-event-hold-duration-past-its-maximum-rejected.

Cause 7 of 9: PutBucketNotificationConfiguration accepts a padded event name and empty filter rules.
AWS: recorded behavior only — a queue configuration whose `Events` entry carries surrounding whitespace, or whose `Filter.Key.FilterRules` list is empty, is refused as a malformed configuration.
Emulator: returns HTTP 200 and stores it.
Why: a typo'd event name is stored and silently matches nothing, so the operator believes notifications are armed when they are not.
Fix: PutBucketNotificationConfiguration's validation of event names and filter rules.
Traces: s3.queue-notification-padded-event-name-and-empty-filter-rules-rejected.

Cause 8 of 9: PutBucketReplication accepts duplicate rule IDs, a negative priority and non-replica storage classes.
AWS: recorded behavior only — a replication configuration with two rules sharing one ID, with a negative `Priority`, or with a destination `StorageClass` that is not a valid replica class is refused, and the previously stored configuration is kept.
Emulator: returns HTTP 200 for each of them.
Why: invalid replication configurations are stored and then either misroute or silently drop replicas.
Fix: PutBucketReplication's rule validation (ID uniqueness, priority range, destination storage class).
Traces: s3.replication-duplicate-rule-id-negative-priority-and-non-replica-storage-classes-rejected.

Cause 9 of 9: PutBucketReplication accepts Metrics without ReplicationTime and an empty destination bucket ARN.
AWS: recorded behavior only — a destination that sets `Metrics.EventThreshold` without a `ReplicationTime` block, or whose `Bucket` is the empty string, is refused.
Emulator: returns HTTP 200 for both.
Why: a replication rule with no destination bucket, or with an RTC threshold that can never be evaluated, is accepted and then replicates nothing.
Fix: PutBucketReplication's destination validation (Bucket ARN non-empty; Metrics/ReplicationTime pairing).
Traces: s3.replication-metrics-threshold-without-replication-time-and-empty-bucket-arn-rejected.

## Evidence
Cause 1 — `AssertionError: expected a refusal, but the call succeeded: {... 'HTTPStatusCode': 200 ..., 'AnnotationName': 'reviewer'}`.
Cause 2 — `AssertionError: expected the call to be refused, but it succeeded: {... 'HTTPStatusCode': 204 ...}`.
Cause 3 — `AssertionError: setting a directory bucket's default gave 'InvalidArgument'`, expected `'NotImplemented'`.
Cause 4 — got `('NoSuchKey', 'The specified key does not exist.')`, expected `('MethodNotAllowed', 'The specified method is not allowed against this resource.')` with HTTP 405.
Cause 5 — `AssertionError: PutObject with aws-exec-read must carry the owner FULL_CONTROL and one more grant; got [('CanonicalUser', 'FULL_CONTROL', True)]`.
Cause 6 — `ClientError: An error occurred (InvalidArgument) when calling the PutObjectRetention operation: RetainUntilDate and Mode must both be supplied` (both checks).
Cause 7 — `AssertionError: the call was accepted where a refusal was expected: {... 'HTTPStatusCode': 200 ...}`.
Causes 8 and 9 — `AssertionError: the call was accepted where a refusal was expected: {... 'HTTPStatusCode': 200 ...}` for each refused configuration.

## Steps to Reproduce
1. Version a bucket with object lock, put an object under GOVERNANCE retention and write an annotation on that version (cause 1).
2. PutBucketPolicy with a statement naming both Action and NotAction (cause 2).
3. Set a default storage class on a directory bucket and read the error code (cause 3).
4. Put an object with a legal hold, DeleteObject versionlessly to create a delete marker, then GetObjectLegalHold without VersionId (cause 4).
5. PutObject with ACL=aws-exec-read and read GetObjectAcl (cause 5).
6. PutObjectRetention with an event-based hold (Mode, no settled RetainUntilDate) (cause 6).
7. PutBucketNotificationConfiguration with a whitespace-padded event name and an empty FilterRules list (cause 7).
8. PutBucketReplication with two rules sharing an ID / a negative Priority / a non-replica destination StorageClass (cause 8), and with Metrics.EventThreshold but no ReplicationTime and with Destination.Bucket='' (cause 9).
