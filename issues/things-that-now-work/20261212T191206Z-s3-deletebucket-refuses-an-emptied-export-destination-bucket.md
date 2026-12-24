Issue-Source: trace-sweep-divergence
Issue-Trace: rds-db-snapshot-export-start-and-cancel
Issue-Step: teardown#21
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-db-snapshot-export-start-and-cancel
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: s3|DeleteBucket|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 557a797f1d8a506da122dc34bb45cde56ec58584

# s3 DeleteBucket refuses an emptied export-destination bucket with 409 instead of 204

> _Note: this issue was identified against the code base at commit `557a797f1d8a506da122dc34bb45cde56ec58584`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucket

## Description
One cause on s3, found while replaying the RDS snapshot-export fixture whose teardown deletes the export destination bucket.

Cause 1 of 1: DeleteBucket of the export destination bucket is refused where AWS deletes it.
AWS: Smithy: DeleteBucket has an empty output and an HTTP response code of 204, i.e. AWS answers 204 No Content when the bucket exists, is owned by the caller and holds no objects; a 409 Conflict (BucketNotEmpty class) is AWS's answer only while the bucket still holds objects or uncompleted uploads. In the recording the same sequence — create the destination bucket, start the snapshot export task, cancel it, remove the bucket's contents, delete the bucket — ends with 204.
Emulator: answers HTTP 409 to that DeleteBucket. Every earlier step of the fixture replays clean, so the divergence is confined to the emptiness verdict at delete time.
Hypothesis: the emulator's snapshot-export path materialises objects under the destination bucket that AWS's cancelled export never writes, or it leaves a residual object record after the recorded deletes, so DeleteBucket's emptiness check still sees content.
Why: a client cannot delete a bucket AWS lets it delete. Teardown leaks the bucket (and anything the emulator left in it), repeated runs collide on the bucket name, and any CI step that asserts cleanup fails.
Fix: whichever side leaves the bucket non-empty — the RDS export-task handler's writes into the destination bucket, or the s3 DeleteBucket handler's emptiness check over the bucket's object state.
Traces: rds-db-snapshot-export-start-and-cancel#teardown#21.

## Evidence
rds-db-snapshot-export-start-and-cancel#teardown#21 DeleteBucket (service s3): status expected 204, got 409. No other step of this fixture diverges, so the export/cancel steps and the object cleanup all replayed as recorded; only the bucket deletion is refused. Smithy for s3 DeleteBucket: http {method: DELETE, uri: /{Bucket}, code: 204}, output Unit.

## Steps to Reproduce
Replay fixture rds-db-snapshot-export-start-and-cancel to completion and watch teardown#21: after the export task is started and cancelled and the destination bucket's contents are removed, DELETE /{Bucket} must answer 204 No Content, not 409. Listing the bucket's objects just before the delete shows whatever the emulator still counts as content.
