Issue-Source: trace-sweep-divergence
Issue-Trace: textract-document-insights-job-start-and-status
Issue-Step: teardown#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-document-insights-job-start-and-status
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: s3|DeleteBucket|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 67941e54df6a6630ca99d5469cdf29ea4da40485

# s3 DeleteBucket answers 409 BucketNotEmpty for a bucket the client has already emptied

> _Note: this issue was identified against the code base at commit `67941e54df6a6630ca99d5469cdf29ea4da40485`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucket

## Description
Cause 1 of 1: DeleteBucket of a bucket whose objects the client deleted during teardown is refused with HTTP 409 instead of succeeding.

AWS: Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json): DeleteBucket http {method DELETE, uri /{Bucket}, code 204}, input {Bucket @httpLabel required, ExpectedBucketOwner @httpHeader x-amz-expected-bucket-owner}, output Unit, errors []. The operation's documentation: "All objects (including all object versions and delete markers) in the bucket must be deleted before the bucket itself can be deleted." A delete of a bucket that holds nothing is answered 204 No Content with an empty body — which is exactly what the recorded response for this step is (expected_status 204). BucketNotEmpty/409 is the refusal AWS reserves for a bucket that still holds an object version or a delete marker; its fixed text is "The bucket you tried to delete is not empty" (the versioned variant adds that all versions must be deleted first), and it must not be raised for a bucket the caller has emptied.

Emulator: the same request answers 409. The handler's only 409 path is the emptiness guard in services/service-com-amazonaws-s3-amazons3/src/ops/delete_bucket.rs:346 (`if !bucket.holds_no_versions()`), which returns code BucketNotEmpty with status 409 and the BUCKET_NOT_EMPTY(_VERSIONED)_MESSAGE text — so at the moment of the teardown delete the emulator still accounts the bucket as holding at least one object version, while the recording shows the bucket was empty for AWS. The bucket is left in place (the guard returns before `remove_bucket`), so the teardown cannot finish and the name stays allocated.

Why: a client that follows AWS's documented teardown order (delete every object, then the bucket) is told its own bucket is not empty and can never delete it. Harness/CDK/Terraform-style cleanup loops that delete the keys they created and then the bucket fail permanently, so every subsequent run collides on a bucket name the account still holds, and the leaked objects keep accumulating.

Hypothesis (neither the model nor the recording states this; it is inferred from the checkout): this fixture's bucket is the OutputConfiguration target of StartDocumentInsights, and the textract handler runs the whole job inline at submit time — services/service-com-amazonaws-textract-textract/src/ops/start_document_insights.rs calls `insights::run_job(..., &destination, ...)` and records `output_s3_uri` under the destination place (lines 282-387). The emulator therefore materialises job-result objects under a prefix the client never created and never lists in its teardown, so after the client deletes the keys it did create the bucket is still non-empty for the emulator but was empty for AWS, whose asynchronous job had written nothing to that location at the point the teardown ran. Either the residual-object writer or the emptiness accounting is wrong; the status/code served for an emptied bucket is the defect regardless of which.

Fix: s3's DeleteBucket handler and the bucket version accounting it reads (the emptiness guard and `holds_no_versions` in the s3 service state), together with whatever leaves objects in a caller's bucket that AWS would not have there at that instant (the textract document-insights job's inline output write). A delete of a bucket the client has emptied must remove the bucket and answer 204 with an empty body.

Traces: textract-document-insights-job-start-and-status#teardown#12 (DeleteBucket, expected 204, got 409).

## Evidence
Replay of fixture textract-document-insights-job-start-and-status, step teardown#12, operation DeleteBucket (service s3):
  divergence_key: service=s3|DeleteBucket|status=204->409|keys=status
  verdict: mismatch
  expected_status: 204 (recorded AWS response: 204 No Content, empty body)
  actual_status: 409
  detail: "status: expected 204, got 409"
  affected: ["textract-document-insights-job-start-and-status#teardown#12"] (affected_count 1)
The 409 corresponds to the emulator's only 409 branch for this operation: BucketNotEmpty, raised by services/service-com-amazonaws-s3-amazons3/src/ops/delete_bucket.rs:346-362. Expected for an emptied bucket: 204, no body, bucket removed. Actual: 409 BucketNotEmpty, bucket retained.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture textract-document-insights-job-start-and-status runs its setup/task phases (create bucket, upload the input document, StartDocumentInsights with an OutputConfiguration pointing into that bucket, GetDocumentInsights), then its teardown deletes the objects it created and finally issues DELETE /<bucket>.
3. Observe step teardown#12: DELETE /<bucket> answers 409 (BucketNotEmpty) where the recording has 204 No Content, and the bucket is not removed.
