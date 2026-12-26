Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-kp-detection-job-start-stop-describe
Issue-Step: teardown#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-kp-detection-job-start-stop-describe comprehend-pii-detection-job-start-stop-describe comprehend-targeted-sentiment-job-stopped-before-completion
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: s3|DeleteBucket|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 861709e36fcc07234f69a48cae2cfae2f4f0482a

# s3 DeleteBucket refuses an emptied comprehend output bucket with BucketNotEmpty instead of 204

> _Note: this issue was identified against the code base at commit `861709e36fcc07234f69a48cae2cfae2f4f0482a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucket

## Description
One net-new cause, reported by replay as a single cluster on service s3 (divergence_key service=s3|DeleteBucket|status=204->409|keys=status), representative fixture comprehend-kp-detection-job-start-stop-describe step teardown#12, with two further cluster members listed under Traces. stub_path and owned_by are both empty for this cluster, so no open issue carries its replay key.

=== Cause 1 of 1: DeleteBucket answers 409 BucketNotEmpty for a bucket the recorded teardown has already emptied ===
Fixture comprehend-kp-detection-job-start-stop-describe, step teardown#12 (operation DeleteBucket).

AWS: Smithy: DeleteBucket input {Bucket @httpLabel required, ExpectedBucketOwner @httpHeader x-amz-expected-bucket-owner}, output Unit, http {method DELETE, uri /{Bucket}, code 204}; the model declares NO error shapes for this operation. The operation's own documentation states the rule the status turns on: "All objects (including all object versions and delete markers) in the bucket must be deleted before the bucket itself can be deleted." A bucket that satisfies that rule is deleted and answered 204 No Content with an empty body; S3 answers BucketNotEmpty with HTTP 409 Conflict (message text "The bucket you tried to delete is not empty", a fixed sentence with no variable part) only while the bucket still holds an object version or a delete marker. In these recordings the teardown performs its object deletions first and AWS then answers the DeleteBucket 204, i.e. after the recorded teardown sequence the bucket holds nothing on AWS. Whether a key layout written by an asynchronous Comprehend analysis job survives that teardown is recorded behavior only: the recording shows AWS treating the bucket as empty at this point.

Emulator: the same DeleteBucket, issued at the same point of the same recorded step sequence, is refused. Replay reports verdict=mismatch, "status: expected 204, got 409" for all three members of the cluster. The 409 is raised by the emptiness guard in the DeleteBucket handler, which refuses with code BucketNotEmpty and status 409 whenever `!bucket.holds_no_versions()` (services/service-com-amazonaws-s3-amazons3/src/ops/delete_bucket.rs:346-362, message BUCKET_NOT_EMPTY_MESSAGE / BUCKET_NOT_EMPTY_VERSIONED_MESSAGE) — so the emulator still sees at least one object version or delete marker in a bucket the recorded teardown emptied. The three fixtures that diverge are exactly the three in which a Comprehend analysis job runs against that bucket and is STOPPED, and the emulator's StartKeyPhrasesDetectionJob/StartPiiEntitiesDetectionJob/StartTargetedSentimentDetectionJob handlers do a real run that "reads every input document ... and the output.tar.gz goes back to the location OutputDataConfig names" (services/service-com-amazonaws-comprehend-comprehend-20171127/src/ops/start_key_phrases_detection_job.rs:9-15, crate::state::run_analysis_job). Hypothesis: the residue is that job-written output object — either written under a key the recorded teardown's deletes do not address, or written (and so left behind) for a job that was stopped before completion, for which AWS produced no output — or, alternatively, a superseded version/delete marker the emulator retains after the teardown's deletes. Replay only records the status, so the precise residual key is not asserted here; what is asserted is that after the recorded teardown the emulator's bucket is not empty and AWS's was.

Why: a client that follows AWS's documented teardown order — delete the objects it put in the bucket, then delete the bucket — cannot delete the bucket at all against the emulator. The caller gets 409 BucketNotEmpty where AWS gives 204 No Content, so scripted or CloudFormation-style cleanups fail at the last step, the bucket (and the name it holds) leaks for the rest of the session, and any retry loop that re-lists and re-deletes the keys it knows about never clears the condition because the object it would have to delete is not one the client ever created.

Fix: the DeleteBucket emptiness decision and whatever writes into the bucket behind the caller's back — i.e. the handler's emptiness guard (it must consider the bucket empty exactly when no caller-visible object version or delete marker remains, so a deleted object leaves nothing countable behind), and the analysis-job output writer that places objects into the OutputDataConfig bucket (it must not leave an object for a run whose job never completed, and the key it writes must be the key the output is addressable and deletable under). The HTTP 204 with an empty body is the requirement for a bucket that holds nothing; 409 with code BucketNotEmpty and S3's fixed sentence "The bucket you tried to delete is not empty" is the requirement only while something is still held.

Traces: comprehend-kp-detection-job-start-stop-describe#teardown#12 (representative), comprehend-pii-detection-job-start-stop-describe#teardown#12, comprehend-targeted-sentiment-job-stopped-before-completion#teardown#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, "/__admin/health answered 200 and the :44909 data listener accepts"; steps_total=247, steps_passed=187, steps_mismatched=60, steps_errored=0, steps_blocked=0, score_pct=75.7, divergence_count=17).

Cluster (the only one in the run with stub_path empty AND owned_by empty):
  service: s3
  operation: DeleteBucket
  verdict: mismatch
  expected_status: 204, actual_status: 409
  detail: "status: expected 204, got 409"
  divergence_key: service=s3|DeleteBucket|status=204->409|keys=status
  fixture_id: comprehend-kp-detection-job-start-stop-describe, step_key: teardown#12
  affected (3): comprehend-kp-detection-job-start-stop-describe#teardown#12, comprehend-pii-detection-job-start-stop-describe#teardown#12, comprehend-targeted-sentiment-job-stopped-before-completion#teardown#11

Model grounding (Smithy, services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json): DeleteBucket -> input DeleteBucketRequest {Bucket @httpLabel required, ExpectedBucketOwner @httpHeader}, output Unit, http {method: DELETE, uri: /{Bucket}, code: 204}, errors: [] — the 409 BucketNotEmpty code has no shape in the model and is documented behavior. Operation documentation: "All objects (including all object versions and delete markers) in the bucket must be deleted before the bucket itself can be deleted."

Code grounding: services/service-com-amazonaws-s3-amazons3/src/ops/delete_bucket.rs:339-362 (the `!bucket.holds_no_versions()` guard returning BUCKET_NOT_EMPTY_CODE with status 409); services/service-com-amazonaws-comprehend-comprehend-20171127/src/ops/start_key_phrases_detection_job.rs:9-16 (the job run writes output.tar.gz back into the OutputDataConfig S3 location via crate::state::run_analysis_job).

Related but NOT covering this cluster: 20261220T074524Z-comprehend-inference-handlers-mis-derive-analysis-output-key.md concerns the derived analysis PAYLOAD of the synchronous inference operations (key-phrase offsets, POS tags, targeted-sentiment entity order) and carries no DeleteBucket/s3 replay key; replay reports this cluster as unowned.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Replay fixture comprehend-kp-detection-job-start-stop-describe to step teardown#12: the fixture creates a bucket, uploads the job input, starts and stops a key-phrases detection job against that bucket, then in teardown deletes the objects it created and finally issues DELETE /{Bucket}.
4. Observe the final DeleteBucket: the emulator answers HTTP 409 with error code BucketNotEmpty where the recording has HTTP 204 No Content with an empty body.
5. Same divergence at comprehend-pii-detection-job-start-stop-describe#teardown#12 and comprehend-targeted-sentiment-job-stopped-before-completion#teardown#11.
6. To see what is still held, list the bucket (ListObjectsV2, and with versions) just before the DeleteBucket and compare against the keys the teardown deleted; the residual object is not one the fixture's own PUTs created.
