Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.annotation-writes-on-a-governance-retained-version-rejected s3.directory-bucket-default-storage-class-rejected s3.replication-metrics-threshold-without-replication-time-and-empty-bucket-arn-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.annotation-writes-on-a-governance-retained-version-rejected|run#18|AssertionError|assert put_refusal == ("AccessDenied", _LOCKED_MESSAGE), (
Issue-Key: s3.directory-bucket-default-storage-class-rejected|run#16|AssertionError|assert set_message == _UNIMPLEMENTED_MESSAGE, f"the set refusal said {set_message!r}"
Issue-Key: s3.replication-metrics-threshold-without-replication-time-and-empty-bucket-arn-rejected|run#22|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 0a64d440bdad148b6093a8c0b94a88f24f14abc2

# s3: 3 net-new refusal causes — the object-lock annotation sentence drops "retention", a directory bucket's default-storage-class refusal is emulator-worded, and the Metrics-without-ReplicationTime refusal carries the wrong code and sentence

> _Note: this issue was identified against the code base at commit `0a64d440bdad148b6093a8c0b94a88f24f14abc2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketReplication

## Description
Three net-new root causes in S3 refusal responses, each grounded in its own failing behavioral check. All three are refusals that reach the client with the right HTTP class but the wrong code and/or the wrong sentence, so a client that branches on S3's own wording or code mis-handles them.

Cause 1 of 3: PutObjectAnnotation / DeleteObjectAnnotation on a version under GOVERNANCE retention refuses with a truncated object-lock sentence. Failing check: s3.annotation-writes-on-a-governance-retained-version-rejected.
AWS: Smithy: PutObjectAnnotation (PUT /{Bucket}/{Key+}?annotation) models errors AnnotationLimitExceeded, AnnotationNameTooLong, InvalidAnnotationName, InvalidRequest, NoSuchBucket, NoSuchKey, UnsupportedMediaType — the object-lock refusal itself is recorded behavior only. The recording has the write refused with Code AccessDenied (HTTP 403) and the message 'Access Denied because object protected by object lock retention.' That whole sentence is fixed text — it carries no value from the request or from state — so it must be reproduced verbatim, ending in the word 'retention'.
Emulator: answers Code AccessDenied with the message 'Access Denied because object protected by object lock.' — the same sentence with the trailing word 'retention' dropped.
Why: a client (or an operator reading a log) that distinguishes an object-lock *retention* refusal from a legal-hold or policy refusal by S3's sentence cannot tell them apart; the AccessDenied code alone is shared by every refusal class on this path.
Fix: the PutObjectAnnotation / DeleteObjectAnnotation handlers' object-lock refusal path (the message constant used when a version's GOVERNANCE/COMPLIANCE retention blocks an annotation write), not the retention state itself — the lock is correctly detected, only the sentence is wrong.

Cause 2 of 3: PutBucketDefaultStorageClass on a directory bucket refuses with an emulator-authored sentence instead of S3's NotImplemented sentence. Failing check: s3.directory-bucket-default-storage-class-rejected.
AWS: Smithy: PutBucketDefaultStorageClass (PUT /{Bucket}?default-storage-class) declares no modeled errors, so the refusal is recorded behavior only: a directory bucket (…--<az-id>--x-s3) has no default storage class, and the set is refused with Code NotImplemented and S3's standard sentence for that code, 'The information you provided implies functionality that is not implemented.' — fixed text in full, with no request- or state-derived part. (The paired read, GetBucketDefaultStorageClass, is refused MethodNotAllowed / 'The specified method is not allowed against this resource.')
Emulator: returns the right code, NotImplemented, but the message 'This bucket does not support Default Storage Class.' — an emulator-authored sentence S3 never sends.
Why: the message is the only part of a NotImplemented answer that tells a client *which* unsupported feature it asked for in the way S3 words it; tooling that matches S3's canonical NotImplemented sentence (or replays it to a user) sees text that does not exist in AWS.
Fix: the PutBucketDefaultStorageClass handler's directory-bucket rejection path — it must raise the service-standard NotImplemented error with S3's own sentence rather than composing a local one.

Cause 3 of 3: PutBucketReplication refuses Metrics carrying an EventThreshold with no ReplicationTime under the wrong error code and the wrong sentence. Failing check: s3.replication-metrics-threshold-without-replication-time-and-empty-bucket-arn-rejected.
AWS: Smithy: PutBucketReplication (PUT /{Bucket}?replication) declares no modeled errors and Metrics.EventThreshold is documented only as 'A container specifying the time threshold for emitting the s3:Replication:OperationMissedThreshold event', so the rule is recorded behavior only: a Destination whose Metrics carries an EventThreshold while ReplicationTime is absent (or Disabled) is refused with Code InvalidArgument (HTTP 400) and the message 'Metrics cannot contain an event threshold when ReplicationTime is not specified or Disabled' — fixed text naming the two member names Metrics/ReplicationTime and nothing drawn from the request. The same Metrics beside an Enabled ReplicationTime is accepted, and the refused call must store nothing (GetBucketReplication still answers ReplicationConfigurationNotFoundError).
Emulator: refuses, but with Code InvalidRequest and the message 'Replication destination must contain both ReplicationTime and Metrics or neither.' — both the code and the sentence differ, and the sentence states a different rule (it claims the two containers must be paired, whereas AWS admits Metrics alone and only forbids an EventThreshold without ReplicationTime).
Why: a client that retries or branches on InvalidArgument for malformed replication configuration never matches InvalidRequest, and the substituted sentence sends an operator to fix the wrong thing — it says to add or remove ReplicationTime/Metrics together, when AWS's rule is only about EventThreshold.
Fix: PutBucketReplication's request validation for Destination.Metrics/ReplicationTime — the predicate (EventThreshold present while ReplicationTime is missing or Disabled) and the error it raises (InvalidArgument with AWS's sentence), in the replication validation path rather than the state write.

Note on neighbouring open issues, none of which carries these checks: 20261129T100000Z-s3-two-putbucketreplication-refusal-sentences-are-not-aws-wording.md covers two other PutBucketReplication refusal sentences (non-ASCII rule id, replication-time-with-metrics-disabled) and not Cause 3's EventThreshold predicate, code or sentence; 20261129T083755Z-s3-directory-bucket-unsupported-feature-refusals-createsession-encryption.md covers other directory-bucket unsupported-feature refusals and not Cause 2's PutBucketDefaultStorageClass.

Traces: s3.annotation-writes-on-a-governance-retained-version-rejected (Cause 1), s3.directory-bucket-default-storage-class-rejected (Cause 2), s3.replication-metrics-threshold-without-replication-time-and-empty-bucket-arn-rejected (Cause 3).

## Evidence
Cause 1 — Expected: PutObjectAnnotation on a version under GOVERNANCE retention is refused ('AccessDenied', 'Access Denied because object protected by object lock retention.'), and so is DeleteObjectAnnotation. Actual (replay): AssertionError: PutObjectAnnotation on a retained version answered ('AccessDenied', 'Access Denied because object protected by object lock.') — the sentence ends at 'object lock.' instead of 'object lock retention.'

Cause 2 — Expected: PutBucketDefaultStorageClass on a directory bucket is refused ('NotImplemented', 'The information you provided implies functionality that is not implemented.'). Actual (replay): AssertionError: the set refusal said 'This bucket does not support Default Storage Class.' (the code NotImplemented matched; only the message diverged).

Cause 3 — Expected: PutBucketReplication with Destination={Bucket: <target arn>, Metrics: {Status: Enabled, EventThreshold: {Minutes: 15}}} and no ReplicationTime is refused ('InvalidArgument', 'Metrics cannot contain an event threshold when ReplicationTime is not specified or Disabled'). Actual (replay): AssertionError: Metrics with an EventThreshold and no ReplicationTime answered ('InvalidRequest', 'Replication destination must contain both ReplicationTime and Metrics or neither.')

## Steps to Reproduce
Cause 1:
1. CreateBucket with ObjectLockEnabledForBucket=true; PutObject a key and keep its VersionId.
2. PutObjectAnnotation(AnnotationName='classification') on that version, then PutObjectRetention(Mode='GOVERNANCE', RetainUntilDate=now+1d).
3. PutObjectAnnotation(AnnotationName='reviewer') on the retained version (and DeleteObjectAnnotation on the existing one).
Observed: AccessDenied with 'Access Denied because object protected by object lock.'; expected the same code with 'Access Denied because object protected by object lock retention.'

Cause 2:
1. CreateBucket a directory bucket: Bucket='<name>--<az-id>--x-s3', CreateBucketConfiguration={Location:{Type:'AvailabilityZone',Name:<az-id>}, Bucket:{Type:'Directory',DataRedundancy:'SingleAvailabilityZone'}}.
2. PutBucketDefaultStorageClass(Bucket=<that directory bucket>, DefaultStorageClassConfiguration={'DefaultStorageClass':'INTELLIGENT_TIERING'}).
Observed: NotImplemented with 'This bucket does not support Default Storage Class.'; expected NotImplemented with 'The information you provided implies functionality that is not implemented.'

Cause 3:
1. Create two versioned buckets (source, target) and a replication role.
2. PutBucketReplication on the source with one rule whose Destination = {Bucket: 'arn:aws:s3:::<target>', Metrics: {Status: 'Enabled', EventThreshold: {Minutes: 15}}} and NO ReplicationTime member.
Observed: InvalidRequest / 'Replication destination must contain both ReplicationTime and Metrics or neither.'; expected InvalidArgument / 'Metrics cannot contain an event threshold when ReplicationTime is not specified or Disabled'. (The same Metrics beside ReplicationTime={Status:'Enabled',Time:{Minutes:15}} must still be accepted, and the refused call must leave GetBucketReplication answering ReplicationConfigurationNotFoundError.)
