Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-automl-job-stop-lifecycle
Issue-Step: teardown#15
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-automl-job-stop-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: s3|DeleteBucket|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# s3: DeleteBucket refuses 409 for a bucket whose objects have all been deleted

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucket

## Description
Cause 1 of 1: DeleteBucket answers HTTP 409 instead of 204 for a bucket the client has already emptied, so a teardown that removed every object it created can never delete its bucket.
AWS: Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json): DeleteBucket binds DELETE /{Bucket} with success code 204 and declares no modeled errors; the only input members are the Bucket label and the x-amz-expected-bucket-owner header. S3 answers 204 No Content with an empty body when the bucket exists, is owned by the caller and holds no objects; the 409 Conflict class (BucketNotEmpty) is reserved for a bucket that still holds objects — including noncurrent versions, delete markers or in-progress multipart uploads. Recorded behavior: after this flow's teardown has deleted the objects it wrote (and the objects the SageMaker AutoML job wrote under the job's output prefix), DeleteBucket on that bucket returns 204.
Emulator: the same DeleteBucket returns HTTP 409, i.e. it still considers the bucket non-empty after the client's delete sweep succeeded.
Why: the client has no way forward — it has deleted everything ListObjectsV2/ListObjectVersions reports, so re-running the sweep changes nothing and the bucket can never be removed. Buckets leak in every run, and a later run that tries to create the same bucket name hits a name conflict instead of a clean slate; a teardown that treats a non-2xx DeleteBucket as fatal fails the whole scenario on cleanup rather than on the behavior it was testing.
Hypothesis: the emulator's emptiness predicate counts residue the client cannot observe or delete through the API — objects the SageMaker AutoML job wrote into the bucket that are not enumerated by the object listing the teardown drives, or retained delete markers / incomplete multipart uploads that AWS would not count for a non-versioned bucket — so a bucket AWS regards as empty is refused. The replay reports only the status divergence (expected 204, got 409), not an error code, so the specific residue is not named by the recording.
Fix: the DeleteBucket handler's emptiness check in the s3 crate and the bucket/object state it consults — the predicate must agree with what the listing operations expose (so anything a client can delete, it can delete to empty), and job-written objects must land in the same object index that listing and deletion traverse.
Traces: sagemaker-automl-job-stop-lifecycle#teardown#15.

This cluster carries no stub_path and is not owned by an open issue (owned_by empty). The open bundle 20261224T182622Z-s3-refusals-answer-the-wrong-error-code-and.md covers S3 refusal codes/messages on other operations but not a DeleteBucket that refuses an emptied bucket, and no open issue covers bucket-emptiness accounting.

## Evidence
Fixture sagemaker-automl-job-stop-lifecycle, step teardown#15, operation DeleteBucket (service s3):
  status: expected 204, got 409
  divergence_key: service=s3|DeleteBucket|status=204->409|keys=status

The step runs in the fixture's teardown, after the flow's object cleanup; AWS answered 204 No Content there. The bucket name and the AutoML job name are per-run values and are not part of the requirement — the requirement is that DeleteBucket succeed with 204 once the bucket holds nothing the client can still see or delete, and reserve 409 for a bucket that genuinely still holds objects.

## Steps to Reproduce
1. Replay fixture sagemaker-automl-job-stop-lifecycle against the emulator: it creates an S3 bucket, runs (and stops) an AutoML job writing into it, then tears the estate down.
2. Let the teardown delete the bucket's objects and reach step teardown#15: DELETE /<bucket>.
3. The emulator answers HTTP 409 instead of the recorded 204 No Content; re-listing the bucket shows nothing left for the client to delete, so repeating the sweep and the delete gives the same 409 and the bucket can never be removed.
