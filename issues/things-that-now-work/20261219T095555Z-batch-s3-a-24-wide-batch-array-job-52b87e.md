Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 9d25d24a3bf21a7ad72aaa7e730b9d1a7538d3c3

# batch__s3: a 24-wide Batch array job never reaches a terminal state, so the per-shard S3 writes and the out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `9d25d24a3bf21a7ad72aaa7e730b9d1a7538d3c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array job submitted with arrayProperties.size=24 against a MANAGED/FARGATE compute environment never reaches a terminal JobStatus, so nothing downstream of the submit is ever observable and the whole scenario is killed at the check's process budget with no assertion in the check body reached. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy com.amazonaws.batch#SubmitJob (POST /v1/submitjob, success 200; input arrayProperties: ArrayProperties with member size; output jobId/jobName/jobArn; errors ClientException 400 / ServerException 500), DescribeJobs (POST /v1/describejobs, 200, output jobs: JobDetailList) and ListJobs (POST /v1/listjobs, 200, input arrayJobId + jobStatus, paginated nextToken/jobSummaryList). JobStatus enumerates SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED, and ArrayPropertiesDetail.statusSummary is documented as "A summary of the number of array job children in each available job status. This parameter is returned for parent array jobs", alongside size (parent) and index (children). The remainder is recorded behavior only: AWS expands the parent into `size` children, each child being a DISTINCT ECS task with its own container.taskArn, exitCode and exactly one attempt plus startedAt/stoppedAt; the compute environment's maxvCpus is a hard concurrency constraint, so when size*vCPU exceeds maxvCpus at least one child starts only after another has stopped; and the parent plus every child eventually reach a terminal JobStatus. Each child's container calls S3 with the job role's credentials, so a PutObject inside the role's resource scope succeeds while a PutObject outside it is refused with HTTP 403 and S3 error code AccessDenied (fixed text: the code `AccessDenied` and status 403; the variable parts are the bucket and key taken from the request), leaving nothing written under the denied prefix.

Emulator: the check reaches no verdict at all. The replay reports exactly "the check timed out: its process outlived its 60s budget and was killed" — no assertion in the check body ran. The parent array job does not settle, arrayProperties.statusSummary never accounts for the children, no out/shard-<i> object is ever written, and the negative arm (a PUT to other/ under a jobRole scoped to out/) is never exercised, so neither the 403/AccessDenied refusal nor the empty other/ prefix is ever produced. Hypothesis: array-job expansion and the child placement/execution path never advance, so the parent's status can never settle however long a client polls.

Why: a client that submits an array job and waits on DescribeJobs for SUCCEEDED/FAILED — what every Batch poller, waiter and Step Functions .sync integration does — waits forever. statusSummary never accounts for its children, ListJobs by arrayJobId enumerates nothing, each child's taskArn/exitCode/attempts/startedAt/stoppedAt is never reported, and none of the work the children would perform (here the per-shard S3 objects and the role-scoped PUT refusal) ever happens. Any fan-out pipeline built on a Batch array job neither completes nor fails.

Fix: the Batch job-lifecycle state and scheduler behind SubmitJob/DescribeJobs/ListJobs in the batch service crate — array-job expansion into children, placement against the compute environment's maxvCpus, per-child ECS task identity and container execution under the job role, and propagation of child terminal states into the parent's status and arrayProperties.statusSummary.

Related open issues describe this same scenario but do NOT carry this check's replay key, so the failure resurfaced unowned in this sweep (the report marks it neither ALREADY FILED nor OWNED) and is filed again here: 20261219T071916Z-batch-s3-the-24-wide-batch-array-job-95fe30.md, 20261218T123239Z-batch-s3-the-24-wide-batch-array-job-82c7f8.md, 20261217T200726Z-batch-s3-a-24-wide-batch-array-job.md, 20261217T120127Z-batch-s3-the-24-wide-batch-array-job-0ec65c.md, 20261217T061836Z-batch-s3-the-24-wide-batch-array-job.md, 20261217T054511Z-batch-s3-the-24-shard-array-job-still.md, 20261217T035410Z-batch-s3-batch-a-24-shard-array-job-never-finishes.md, 20261216T180822Z-batch-s3-the-24-wide-array-job-never.md and 20261216T173305Z-batch-s3-the-24-wide-array-job-s3.md. None of them owns this failure as filed; a fixer should close them together with this one.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (killed at its 60 s process budget, no assertion reached).

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) of this checkout: 312/357 passed (87.4%); service heading `batch__s3` 2/3 (1 failed). Failing check `[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied` — "Error: the check timed out: its process outlived its 60s budget and was killed". The report marks this check neither ALREADY FILED nor OWNED by an open issue; every other failure in this sweep was marked OWNED.

Expected (AWS): DescribeJobs on the parent array job reaches SUCCEEDED (or FAILED) with arrayProperties.statusSummary accounting for all 24 children (SUCCEEDED=24, FAILED=0); ListJobs by arrayJobId across every status enumerates exactly 24 children with indexes 0..23, 24 distinct container.taskArn values, exitCode 0 and exactly one attempt each, and startedAt/stoppedAt showing at least one child starting only after another stopped (maxvCpus is a constraint, not advice); the bucket then holds exactly in/shard-0..23, out/shard-0..23 (each body's first line equal to the SHA-256 of the matching input shard, second line carrying that child's own array index and container hostname, with at least two distinct hostnames across children) and out/probe-report; the probe job's report carries DENIED_STATUS=403 DENIED_CODE=AccessDenied REPORT=ok, and ListObjectsV2 under other/ returns KeyCount 0.

Actual (emulator): no verdict — the check process is killed at its budget while still polling the array job. No child was enumerable, statusSummary never progressed, no out/ object was written, and no 403/AccessDenied refusal was observed.

Model evidence: smithy_query(query="operation", operation="SubmitJob,DescribeJobs,ListJobs", model_path="services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json") — SubmitJob POST /v1/submitjob code 200 with input member arrayProperties and output jobId/jobArn; DescribeJobs POST /v1/describejobs code 200; ListJobs POST /v1/listjobs code 200 with arrayJobId and jobStatus filters. smithy_query(query="shape", shape="ArrayPropertiesDetail,JobStatus,ArrayProperties") — ArrayPropertiesDetail{statusSummary, statusSummaryLastUpdatedAt, size, index}; JobStatus values SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED.

## Steps to Reproduce
1. Boot the emulator from this checkout; create a bucket and seed 24 objects in/shard-<i> with check-authored bytes.
2. Create a job role granting only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus an ECS task execution role and a CloudWatch log group.
3. Create a MANAGED/FARGATE compute environment with a small maxvCpus and an ENABLED job queue over it; poll both to VALID.
4. RegisterJobDefinition for a container that reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and PUTs its SHA-256 to out/shard-$AWS_BATCH_JOB_ARRAY_INDEX at a fractional vCPU; register a second definition whose container PUTs to other/ (outside the job role's scope) and then reports the outcome to out/probe-report.
5. SubmitJob with arrayProperties={"size": 24}; SubmitJob the probe definition on the same queue.
6. Poll DescribeJobs on the array job id for status in {SUCCEEDED, FAILED} and read arrayProperties.statusSummary; call ListJobs with arrayJobId to enumerate children.
Observed: the parent never leaves its non-terminal status, no child is enumerable, nothing is written under out/, and the poll runs until the check's process budget expires and the process is killed. Expected: a terminal status with statusSummary.SUCCEEDED=24, 24 distinct child ECS tasks with exitCode 0 and one attempt each, the 24 correct out/shard-<i> objects plus out/probe-report, and HTTP 403 with error code AccessDenied for the out-of-scope PUT with nothing left under other/.
7. Re-replay batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied and confirm it reaches a verdict.
