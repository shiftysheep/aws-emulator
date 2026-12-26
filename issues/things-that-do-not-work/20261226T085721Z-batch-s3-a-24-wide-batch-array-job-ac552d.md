Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: d04184312a1180e3fd0bef8acc497e331c88c61c

# batch__s3: a 24-wide Batch array job still never settles, so the per-shard S3 writes and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `d04184312a1180e3fd0bef8acc497e331c88c61c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch array job of 24 children submitted to a Fargate queue never reaches a terminal status, so the scenario it gates reaches no verdict at all. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS:      recorded behavior only for the settling itself (the Smithy model of batch 2016-08-10 declares SubmitJob/DescribeJobs and the JobStatus value set, but expresses no timing contract). The recording shows the whole scenario completing inside the check's budget: SubmitJob with arrayProperties.size=24 expands into 24 children, the children drain in waves bounded by the compute environment's maxvCpus, each child reads its own `in/shard-<index>` object with the job role and writes the SHA-256 of those bytes to `out/`, the parent reaches a terminal JobStatus, and a second job under the same jobRole is refused AccessDenied on a PUT outside the role's `out/*` prefix while its in-scope PUT succeeds.
Emulator: nothing settles. The check's process was still polling when it outlived its budget and was killed: `the check timed out: its process outlived its 60s budget and was killed`. No parent terminal status is ever read, so none of the graded facts after submission — the 24 correct per-shard objects and nothing else, the wave draining under maxvCpus, the AccessDenied on the out-of-prefix PUT and the success of the in-scope one — is observed at all.
Why:      a client that submits an array job and waits on DescribeJobs never gets an answer: `aws batch wait`, a Step Functions batch:submitJob.sync task and any CI pipeline that blocks on a job hang forever instead of seeing SUCCEEDED/FAILED, and the container side effects the job exists to produce never happen.
Fix:      the Batch scheduler/placement path in the batch crate — array-job child expansion, placement of children against the compute environment's maxvCpus, and the state machine that drives SUBMITTED -> RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED/FAILED for the parent and each child, plus the job-role credential the container uses for its S3 calls. Open issues 20261226T024045Z-batch-s3-the-24-wide-batch-array-job-951285.md and 20261226T040956Z-batch-s3-a-24-wide-batch-array-job-afd878.md report the same non-settling for this scenario and the replay report does not mark this check as owned by either, so its replay key is carried here; resolved issue 20261225T141457Z-batch-s3-a-24-wide-batch-array-job-8da94b.md claimed the same scenario fixed and the check still times out (this is a timeout, not a refusal, so it is reported as a still-open gap rather than a reopened refusal).
Traces:   batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected: SubmitJob(arrayProperties={'size': 24}) expands into 24 children that drain under maxvCpus and a parent that reaches a terminal JobStatus inside the check budget; afterwards exactly 24 `out/` objects whose bodies are the SHA-256 digests of the matching `in/shard-<index>` objects and nothing else, plus AccessDenied for a PUT outside the jobRole's granted prefix and success for an in-scope PUT.
Actual:   the check was killed while still polling for the array job to settle; no terminal status, no `out/` object and no refusal was ever observed.

## Steps to Reproduce
1. CreateBucket; put 24 objects `in/shard-<i>` with distinct bodies.
2. Create an IAM job role granting only s3:GetObject on `arn:aws:s3:::<bucket>/in/*` and s3:PutObject on `arn:aws:s3:::<bucket>/out/*`, plus an execution role and a log group.
3. Create a Fargate compute environment with a small maxvCpus and a job queue bound to it; RegisterJobDefinition with a container that reads `in/shard-$AWS_BATCH_JOB_ARRAY_INDEX` and writes its SHA-256 to `out/`.
4. SubmitJob(jobQueue=<queue>, jobDefinition=<def>, arrayProperties={'size': 24}); poll DescribeJobs for the parent's terminal status. The emulator never reports one — the caller blocks until it is killed.
5. Then list `out/` (expect 24 objects, each the digest of its own shard, and nothing outside the prefix) and submit a second job under the same jobRole that PUTs to `other/` (expect AccessDenied) and to `out/` (expect success).
