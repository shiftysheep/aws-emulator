Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-put-record-response-envelope
Issue-Step: teardown#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-put-record-response-envelope
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: s3|DeleteBucket|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: 7df593c5322a6d0f55672174b42a18872c428a81

# S3 DeleteBucket refuses a Firehose destination bucket with 409 after a delivery leaves an object behind

> _Note: this issue was identified against the code base at commit `7df593c5322a6d0f55672174b42a18872c428a81`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucket

## Description
Cause 1 of 1: DeleteBucket answers 409 instead of the modelled 204 when tearing down the Amazon S3 bucket a Firehose stream was pointed at, because the emulator's store still holds an object in that bucket at a point in the session where AWS's does not.

AWS: Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json): DeleteBucket http {method: DELETE, uri: "/{Bucket}", code: 204}, output Unit, errors []. A successful DeleteBucket is 204 No Content with an empty body and NO error code or message. The operation documents the precondition - "All objects (including all object versions and delete markers) in the bucket must be deleted before the bucket itself can be deleted" - and the recorded response for this step is the 204, i.e. in the recorded run the bucket held nothing when it was deleted. Relevant to WHY it held nothing: Firehose PutRecord documents that "Firehose buffers records before delivering them to the destination", CreateDeliveryStream documents the default buffering as "up to 5 MB or for 5 minutes, whichever condition is satisfied first", and DeleteDeliveryStream is documented as "Deletes a Firehose stream and its data". A single small record put and a stream deleted inside one short session therefore never reaches the destination bucket on AWS, which is why the bucket is empty and the delete is a 204.

Emulator: the replayed step answers HTTP 409 (replay detail: "status: expected 204, got 409"). The step asserts the status only, so no body key is compared, but 409 has exactly one source in this handler: the non-empty refusal in services/service-com-amazonaws-s3-amazons3/src/ops/delete_bucket.rs, the `if !bucket.holds_no_versions()` branch, which returns the unmodelled `BucketNotEmpty` code with status 409 and the fixed sentence S3 publishes for that code (the message is fixed text for this error class; it carries no value from the request). The other refusals that handler can raise are 403 AccessDenied, 400 BucketHasAccessPointsAttached and 404 NoSuchBucket, none of which is a 409. So at the instant of the recorded teardown the emulator's bucket still holds at least one object version that the recorded run's bucket did not.

Hypothesis: the Firehose delivery pump (services/service-com-amazonaws-firehose-firehose-20150804/src/state/delivery.rs - `deliver_due` / `drive_delivery_clock`, driven from PutRecord, see src/ops/put_record.rs around the `deliver_due(...).await` call) flushed the buffered record into the destination bucket during the session and wrote a delivered object under a key it generates itself (the automatic YYYY/MM/DD/HH prefix plus a minted object name). The recorded teardown addresses the keys the RECORDED run produced, and a key-addressed DeleteObject is idempotent - it answers 204 whether or not the key exists - so every teardown delete before this one still matched and only the bucket delete exposes the survivor. Either that flush must not happen for a buffer whose destination's own buffering window has not elapsed, or DeleteDeliveryStream ("and its data") must discard the marked-for-deletion stream's buffer before the pump can write it; src/ops/delete_delivery_stream.rs currently only moves the stream to DELETING and schedules its removal, and drops nothing.

Why: a client that creates a bucket, points a Firehose stream at it, puts a record, deletes the stream and then tears the bucket down is answered 204 by AWS and 409 BucketNotEmpty here. Its teardown fails, the bucket and the object are leaked, and the globally unique bucket name stays taken for the rest of the session - so a re-run of the same scenario then collides on CreateBucket. Any harness, CDK/CloudFormation-style stack delete, or cleanup script that treats a failed DeleteBucket as fatal stops at this call, and a caller cannot reach a state where the delete succeeds, because the object blocking it was never produced by a call the client made and has a key the client does not know.

Fix: the Firehose S3 delivery pump's due/flush decision and the disposal of a deleted stream's buffer (the firehose crate's delivery state and its DeleteDeliveryStream handler); if the bucket is instead non-empty for a reason on the S3 side, the emptiness accounting behind DeleteBucket's `holds_no_versions` branch and whatever writes the delivered object into the bucket's version chain.

Traces: firehose-put-record-response-envelope#teardown#10 (the only member of this cluster).

## Evidence
Replay cluster (divergence_key `service=s3|DeleteBucket|status=204->409|keys=status`), fixture `firehose-put-record-response-envelope`, step `teardown#10`, verdict `mismatch`, affected_count 1 (`firehose-put-record-response-envelope#teardown#10`):

  expected_status: 204
  actual_status:   409
  detail:          "status: expected 204, got 409"

Expected (AWS, and the Smithy model): 204 No Content, empty body, no error code, no message - DeleteBucket's modelled success status for `DELETE /{Bucket}`.

Actual (emulator): 409. The only 409 path in services/service-com-amazonaws-s3-amazons3/src/ops/delete_bucket.rs is the `!bucket.holds_no_versions()` refusal, which answers the `BucketNotEmpty` code with status 409 and S3's fixed message for that code; its text is wholly fixed for this error class and interpolates nothing from the request. The step compares the status only, so the code and message above are read off the handler's single 409 branch rather than off an asserted body.

Every other step of this fixture passed, including the teardown's key-addressed object deletes (which answer 204 for an absent key as well as a present one, so they do not reveal a surviving object). 724 of 734 corpus steps passed overall; this is the only cluster in the corpus that is neither blocked by an unimplemented operation nor owned by an already-open issue.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. replay_wire_corpus() and read the cluster whose divergence_key is `service=s3|DeleteBucket|status=204->409|keys=status`.
3. Replay fixture `firehose-put-record-response-envelope` and watch step `teardown#10` (the S3 `DELETE /{Bucket}` of the Firehose destination bucket): it answers 409 where the recording has 204.
4. By hand, against the emulator: CreateBucket; CreateDeliveryStream with an S3/ExtendedS3 destination pointing at that bucket and default BufferingHints; PutRecord one small record; DeleteDeliveryStream; then ListObjectsV2 on the bucket - a delivered object is present under a generated `YYYY/MM/DD/HH` prefix that no client call created.
5. DeleteBucket on that bucket -> 409 BucketNotEmpty. On AWS the same sequence leaves the bucket empty (the record never leaves the buffer inside the session, and deleting the stream deletes its data) and DeleteBucket answers 204.
