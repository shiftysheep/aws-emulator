Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: bea109884d3f2765de23754206233d1db64e35e3

# batch: a 24-wide array job over an S3 shard workload never reaches a terminal status, so the per-shard writes and the out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `bea109884d3f2765de23754206233d1db64e35e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-child Batch array job never settles, so nothing downstream of it can be observed.
AWS: recorded behavior only (the Smithy model declares SubmitJob/DescribeJobs but no timing contract). The recording shows the array job's children draining in waves under the compute environment's maxvCpus, every child reaching a terminal status, and the parent array job reaching SUCCEEDED — leaving exactly 24 correct objects under the output prefix and nothing else — inside the check's budget, after which the negative arm observes AccessDenied on a PUT outside the jobRole's prefix and success on the in-scope PUT.
Emulator: the array job never reaches a terminal status. The check's process was still polling DescribeJobs when it outlived its budget and was killed: `the check timed out: its process outlived its 60s budget and was killed`. Because the parent never settles, none of the graded facts — the 24 per-shard SHA-256 objects, the absence of any extra object, the jobRole prefix-scope AccessDenied, the in-scope PUT success — is ever produced.
Why: a client that submits an array job and waits on it waits forever. Batch's core fan-out contract (children expand, drain under maxvCpus, and the parent goes terminal) is unusable, and anything that depends on an array job's outputs — including the IAM scoping of the jobRole on the objects it writes — can never be verified.
Fix: the Batch job-scheduling/array-expansion component — expand the array's children, dispatch and drain them under the compute environment's vCPU cap, and advance each child and the parent array job to a terminal status. Several open issues report the same non-settling for this scenario (most recently 20261223T085259Z/20261221T021835Z-batch-s3-a-24-wide-batch-array-job-8735ad.md and 20261219T205745Z-batch-s3-batch-a-24-shard-array-job-never-completes.md); none of them carries this run's replay key for the check below.
Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected: the 24-wide array job reaches a terminal status (SUCCEEDED) inside the check's budget, leaving exactly 24 objects under `out/` whose bodies are the SHA-256 of the matching `in/shard-<i>` input, plus an AccessDenied on a PUT outside the jobRole's `out/*` prefix and a success on the in-scope PUT.
Actual: `Error: the check timed out: its process outlived its 60s budget and was killed` — the array job was still non-terminal, so no shard object, no extra-object assertion and no jobRole-scope denial was ever observed.

## Steps to Reproduce
Create a bucket and seed 24 objects under `in/shard-<i>`; create a jobRole scoped to s3:GetObject on `in/*` and s3:PutObject on `out/*`, an execution role and a log group; create a Fargate compute environment with a bounded maxVcpus and a job queue; RegisterJobDefinition for a program that reads its own shard and writes its SHA-256 to `out/`; SubmitJob with arrayProperties.size = 24 and poll DescribeJobs for a terminal status. The parent array job never goes terminal.
