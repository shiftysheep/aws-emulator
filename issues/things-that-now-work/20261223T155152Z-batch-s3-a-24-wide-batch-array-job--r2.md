Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 5e5e19ef37206b4258273ca124c670336974f1f7

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-shard S3 writes and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `5e5e19ef37206b4258273ca124c670336974f1f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array job submitted with arrayProperties.size = 24 never settles, so nothing downstream of it is ever produced.

AWS: recorded behavior only for the settling itself. Smithy (services/service-com-amazonaws-batch-awsbatchv20160810): SubmitJob takes `arrayProperties` (ArrayProperties.size = "The size of the array job"), returns jobId/jobArn, and DescribeJobs reports each job's `status` over the modelled JobStatus enum SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED — the model states no timing contract, so the settling itself is recorded behavior only. The recording shows the parent array job expanding its 24 children, the children draining in waves under the compute environment's maxVcpus cap, every child reaching a terminal JobStatus and the parent reaching SUCCEEDED inside the check's budget; the run then leaves exactly one object per shard under the output prefix (each body the SHA-256 of the matching input shard) and nothing else, and the negative arm observes AccessDenied on a PUT outside the jobRole's permitted prefix while the in-scope PUT succeeds.

Emulator: the array job never reaches a terminal JobStatus. The check's process was still polling DescribeJobs when it outlived its budget and was killed — `Error: the check timed out: its process outlived its 60s budget and was killed`. Because the parent never goes terminal, none of the graded facts is ever produced: no per-shard object, no "nothing else was written" assertion, no jobRole prefix-scope AccessDenied, no in-scope PUT success.

Why: a client that submits an array job and waits on DescribeJobs waits forever. Batch's core fan-out contract — children expand, drain under the vCPU cap, and the parent advances to SUCCEEDED/FAILED — is unusable, and anything downstream of an array job's outputs, including the IAM scoping of the jobRole on the objects the children write, can never be confirmed.

Fix: the Batch job-scheduling / array-expansion component (array child expansion, dispatch under the compute environment's maxVcpus, and child + parent status advancement to a terminal JobStatus). Several open issues report the same non-settling for this same scenario — most recently 20261223T094533Z-batch-s3-batch-a-24-wide-array-job-over-an.md, and before it 20261221T021835Z-batch-s3-a-24-wide-batch-array-job-8735ad.md and 20261219T205745Z-batch-s3-batch-a-24-shard-array-job-never-completes.md — but the replay report did not mark this run's check as owned by any of them, so it is filed here and those issues are named rather than duplicated silently.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (recording): the 24-wide array job reaches a terminal JobStatus (SUCCEEDED) inside the check's budget, leaving exactly 24 objects under the output prefix whose bodies are the SHA-256 of the matching input shard and no extra object, plus AccessDenied on a PUT outside the jobRole's permitted prefix and success on the in-scope PUT.

Actual (emulator): `Error: the check timed out: its process outlived its 60s budget and was killed` — the parent array job was still in a non-terminal JobStatus when the check's process was killed, so no shard object, no extra-object assertion and no jobRole-scope denial was ever observed. Verdict: mismatch.

## Steps to Reproduce
1. Create a bucket and seed 24 input objects, one per shard index.
2. Create a jobRole granting s3:GetObject on the input prefix and s3:PutObject only on the output prefix, plus an execution role and a log group.
3. Create a compute environment with a bounded maxVcpus and a job queue attached to it.
4. RegisterJobDefinition for a container that reads the shard named by its array index and writes that shard's SHA-256 under the output prefix.
5. SubmitJob with arrayProperties.size = 24 and poll DescribeJobs for a terminal status.
6. Observe the parent array job never leaves a non-terminal JobStatus, so the per-shard objects and the out-of-scope PUT denial are never reached.
