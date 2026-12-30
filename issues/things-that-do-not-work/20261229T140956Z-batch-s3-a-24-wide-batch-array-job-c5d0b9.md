Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# batch__s3: a 24-wide Batch array job never settles, so the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-child Batch array job submitted to a Fargate queue never reaches a terminal status, so the check's process is killed at its budget before any of its data-plane assertions can run. (Similar open issues exist for this scenario — e.g. 20261229T105540Z-batch-s3-a-24-wide-batch-array-job-455d1a.md and 20261229T084656Z-batch-s3-the-24-shard-batch-array-job.md — none of which the replay reports as owning this check's replay key; it is named here rather than left unfiled.)

AWS: SubmitJob with arrayProperties.size 24 expands into 24 children that drain in waves under the compute environment's maxvCpus; DescribeJobs on the parent eventually reports status SUCCEEDED with arrayProperties.statusSummary {SUCCEEDED: 24, FAILED: 0}, ListJobs across every status enumerates exactly 24 children with indexes 0..23 and distinct container.taskArns, each child writes exactly one object under the jobRole's permitted `out/` prefix, and a sibling job under the same jobRole is answered AccessDenied by S3 for a PutObject outside that prefix while its in-scope PutObject succeeds. Recorded behavior: the Smithy model carries no status-progression trait; the recording shows the parent settling and the children enumerable.
Emulator: the parent array job never satisfies the terminal predicate (neither status in SUCCEEDED/FAILED nor a non-zero statusSummary.FAILED) and the check's process outlives its 60s budget and is killed, so no verdict is reached on the children, the S3 objects or the jobRole scoping at all.
Why: every client behavior built on array jobs — polling the parent for completion, enumerating children by index, and the IAM scoping of what a child may write — is unobservable: a submitted array job is accepted and then hangs forever.
Fix: the array-job expansion and job state machine (child creation, placement under maxvCpus, and the terminal status/statusSummary the parent publishes).
Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied

## Evidence
Error: the check timed out: its process outlived its 60s budget and was killed. The check polls DescribeJobs on the array parent for `status in (SUCCEEDED, FAILED)` or a non-zero arrayProperties.statusSummary.FAILED and never sees either; the assertions that follow (statusSummary {SUCCEEDED: 24, FAILED: 0}, 24 children with indexes 0..23, the 24 per-shard SHA-256 objects, and AccessDenied on the out-of-scope PutObject) are therefore never evaluated.

## Steps to Reproduce
Replay batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied: create a bucket with 24 `in/shard-<i>` objects, create a jobRole scoped to s3:GetObject on `in/*` and s3:PutObject on `out/*`, stand up a Fargate compute environment/queue with a small maxvCpus, register a job definition that reads its index's shard and writes its digest, SubmitJob with arrayProperties {size: 24}, then poll DescribeJobs on the parent for a terminal status.
