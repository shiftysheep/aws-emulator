Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 730c162b20bf5331fb28f76b889668fda2a57fc4

# batch__s3: a 24-wide Batch array job still never reaches a terminal status, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `730c162b20bf5331fb28f76b889668fda2a57fc4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
1 net-new-to-this-replay root cause in this service, grounded in 1 failing check. Several open issues describe the same symptom from earlier replays (most recently 20261227T133756Z-batch-s3-a-24-shard-batch-array-job.md, and before it 20261227T130357Z-batch-s3-a-24-wide-batch-array-job-32a513.md, 20261226T220720Z-batch-s3-a-24-wide-batch-array-job-df6bef.md); the replay report did not mark this check as OWNED by any of them, so it is filed here and those files are named for cross-reference rather than described as new ground.

Cause 1 of 1: an AWS Batch array job of 24 children makes no observable progress against the emulator — the check's process outlives its whole 60 s budget and is killed without the parent or any child reaching a terminal status, so every assertion downstream of the array settling (the per-shard S3 object writes, the distinct per-child ECS tasks, the maxvCpus wave draining, and the jobRole prefix-scope PutObject denial) is never evaluated.
AWS: Smithy: SubmitJob (POST /v1/submitjob) takes ArrayProperties$size and answers jobId/jobArn; DescribeJobs (POST /v1/describejobs) returns JobDetail whose ArrayPropertiesDetail carries statusSummary (ArrayJobStatusSummary, a map of JobStatus -> count), statusSummaryLastUpdatedAt, size on the parent and index on each child; JobStatus is the enum SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED. On AWS, SubmitJob with ArrayProperties.size = N creates the parent plus N children; each child advances SUBMITTED -> RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED, each child runs as its own ECS task with its own container.taskArn, exactly one attempt, startedAt/stoppedAt, exitCode 0, and the parent's arrayProperties.statusSummary converges on SUCCEEDED = N with FAILED = 0. Recorded behavior only for the latency: neither the model nor the recording states a time bound, so the requirement is that the array progresses to a terminal status at all rather than within any particular number of seconds. The negative arm's requirement is AWS's own: a PutObject to a key outside the jobRole's Resource scope is refused with HTTP 403 and <Code>AccessDenied</code>, the fixed error code for that class, with the bucket/key from the request.
Emulator: the check never returns. The replay records only 'Error: the check timed out: its process outlived its 60s budget and was killed'. No array child is observed in a terminal status, no out/shard-<index> object appears, and the probe job's report object (out/probe-report, carrying DENIED_CODE/DENIED_STATUS/REPORT) is never written, so neither the happy path nor the refusal class is graded. The replay does not record which call stalls; a fixer should re-replay the check and read which request never returns or which job status never advances.
Why: a client that submits an array job and polls DescribeJobs waits forever — the job neither succeeds nor fails, statusSummary never moves off its initial counts, no output object ever appears, and the IAM scoping that the per-child container work depends on is never exercised. Any workflow or state machine gated on an array job's terminal status hangs instead of completing or failing.
Fix: the Batch job-state machine for array jobs — expansion of a parent with ArrayProperties.size into children and their transition out of SUBMITTED/RUNNABLE through STARTING/RUNNING into SUCCEEDED/FAILED, the per-child container execution that writes each shard's S3 object under the job role, and the parent's arrayProperties.statusSummary accounting — in this service's SubmitJob/DescribeJobs handlers and job state.
Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied

## Evidence
batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  expected: SubmitJob with ArrayProperties.size = 24 expands into 24 children that each reach SUCCEEDED (parent arrayProperties.statusSummary SUCCEEDED = 24, FAILED = 0), each with a distinct container.taskArn, exactly one attempt, startedAt/stoppedAt and exitCode 0; exactly the 24 out/shard-<index> objects plus out/probe-report exist; and the probe container's PutObject outside the jobRole's Resource scope is refused with HTTP 403 / error code AccessDenied, leaving nothing under other/.
  actual:   'Error: the check timed out: its process outlived its 60s budget and was killed' — no array child reached a terminal status, no shard object was written and the out-of-scope PutObject refusal was never observed.

## Steps to Reproduce
1. Create a bucket and put 24 objects under in/shard-<i>.
2. Create an IAM job role scoped to s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* only, plus an execution role and a log group.
3. Create a Fargate compute environment and job queue with a maxvCpus below 24 x the job vCPU, and register a job definition whose container reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and writes out/shard-$AWS_BATCH_JOB_ARRAY_INDEX.
4. Call SubmitJob with arrayProperties={'size': 24}, and a second SubmitJob under the same jobRole whose container attempts a PutObject to other/... and then to out/probe-report.
5. Poll DescribeJobs on the array parent for a terminal status or a non-zero FAILED count in arrayProperties.statusSummary.
Observed: the parent and its children never leave their initial status, DescribeJobs never reports a terminal state, and the polling loop runs until the check's process is killed at its budget.
