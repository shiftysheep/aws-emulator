Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: c447a02a2fabced19249cdfadfb3a31824b3e99e

# batch__s3: a 24-wide Batch array job never settles inside the check budget, so the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `c447a02a2fabced19249cdfadfb3a31824b3e99e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a SubmitJob array job of width 24 never expands into children that reach a terminal status, so the whole scenario stalls and is killed at the harness budget.

AWS: Smithy (batch): SubmitJob carries arrayProperties.size ('The size of the array job'); DescribeJobs answers ArrayPropertiesDetail with statusSummary ('A summary of the number of array job children in each available job status ... returned for parent array jobs'), size, and index ('The job index within the array ... returned for array job children'); JobStatus enumerates SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED. A submitted array job therefore expands into one child per index, each child runs its container image, and the parent and every child settle on a terminal status (SUCCEEDED or FAILED). Recorded behavior only for the timing: the recording drains all 24 children, with the per-child S3 writes landing, inside the check's budget, and the same jobRole gets AccessDenied on a PutObject outside its prefix while its in-scope PutObject succeeds.

Emulator: the replayed check never reached any assertion — 'Error: the check timed out: its process outlived its 60s budget and was killed'. While the check polled, no child of the array job reached a terminal status, so the 24 per-shard objects never appeared and the jobRole prefix-scope PutObject denial was never exercised.

Why: a client that submits an array job and waits on DescribeJobs for the parent's statusSummary or for the children's terminal statuses waits forever. Every workload built on Batch array fan-out (per-index shard processing writing its own S3 object) never completes and never produces output, and the IAM scoping of the jobRole on those writes is unobservable.

Fix: the Batch SubmitJob handler's array-job expansion (one child per index) and the job-state progression in Batch's state/scheduler that advances children through RUNNABLE/STARTING/RUNNING to a terminal status, plus whatever executes the child container so its PutObject lands.

Note: open issue 20261229T174915Z-batch-s3-a-24-wide-batch-array-job-943232.md (and several older siblings) describe this same scenario, but the replay did not mark this check as owned by any of them, so it is filed here and named for the fixer.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected: SubmitJob with arrayProperties.size=24 expands into 24 children; DescribeJobs reports the parent's ArrayPropertiesDetail.statusSummary filling up and every child reaching SUCCEEDED; exactly 24 objects (one per index, holding that shard's SHA-256) exist under the prefix and nothing else; a job under the same jobRole is refused AccessDenied on a PutObject outside the role's prefix while its in-scope PutObject succeeds.
Actual: 'the check timed out: its process outlived its 60s budget and was killed' — no child settled, no shard object was written, and the out-of-scope PutObject denial was never reached.

## Steps to Reproduce
Replay behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied against the emulator: create the compute environment/job queue/job definition, SubmitJob with arrayProperties={'size': 24}, then poll DescribeJobs for the parent and children. The children never reach a terminal status and the check is killed at its 60s budget.
