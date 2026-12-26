Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: f5962c0d81e6c25d3b0b738e50bc5fad32aeec3c

# batch__s3: a 24-wide Batch array job never settles, so the per-child ECS tasks, the wave draining under maxvCpus and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `f5962c0d81e6c25d3b0b738e50bc5fad32aeec3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-child Batch array job submitted to a MANAGED/FARGATE queue whose compute environment has maxvCpus=4 (children at 0.25 vCPU, so 16 concurrent and 8 queued) never reaches a terminal status, and the companion single job that probes its jobRole's prefix scope never settles either. The check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied reaches none of its assertions: its process consumes the whole 60s budget and is killed, so the array's statusSummary, the children's indexes and distinct taskArns, the startedAt/stoppedAt wave evidence, the 24 per-shard S3 objects and the AccessDenied/403 refusal of the out-of-scope PUT are never produced for grading. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) models SubmitJob.arrayProperties (ArrayProperties.size) and JobDetail.arrayProperties as ArrayPropertiesDetail with index and statusSummary (a map of JobStatus to count); JobDetail carries attempts, startedAt, stoppedAt and container (taskArn, exitCode, logStreamName), and ListJobs enumerates an array job's children by arrayJobId. A SubmitJob with arrayProperties.size=N expands into N children, each a separate ECS task with its own AWS_BATCH_JOB_ARRAY_INDEX, each attempted once, and the parent's statusSummary accumulates SUCCEEDED=N when all children exit 0. ComputeResource.maxvCpus caps concurrency, so with 24 children at 0.25 vCPU against maxvCpus=4 at least one child must start only after another has stopped. The S3 side is recorded behavior only: a container whose jobRole allows s3:PutObject only on arn:aws:s3:::<bucket>/out/* gets HTTP 403 with <Code>AccessDenied</Code> on a PUT to other/, and nothing is left under other/, while its in-scope PUT to out/ succeeds.

Emulator: the replay reports for this check 'the check timed out: its process outlived its 60s budget and was killed' — no assertion was ever evaluated. The poll for the array job's terminal status is itself budget-aware (it is capped by the runner's remaining time), so the budget being consumed means the array job never reached SUCCEEDED/FAILED and no child statusSummary was ever observable. Consequently none of the per-child identity (index, distinct taskArn, one attempt, exitCode 0), none of the startedAt/stoppedAt wave evidence, none of the 24 out/shard-<i> objects and none of the jobRole scope refusal exists in the emulator's answers.

Why: a client fanning out work as a Batch array job relies on the array to expand into children, to drain under the environment's vCPU cap, and on each child's container identity and side effects (here S3 writes made with the jobRole's credentials) being observable through DescribeJobs/ListJobs. Against this emulator such a client polls a parent job that never goes terminal, sees no per-child records or task identities, and gets no evidence that a jobRole's resource scope is enforced — so array-based pipelines hang, and an IAM-scope regression on the data plane would be invisible.

Fix: the Batch array-job expansion and job lifecycle/scheduler in the batch service crate — the SubmitJob handler's arrayProperties expansion into child jobs, the state that advances each child through to a terminal status against the compute environment's maxvCpus accounting while recording per-child index, taskArn, attempts, exitCode, startedAt and stoppedAt, the parent's arrayProperties.statusSummary aggregation, and the child container's credential/jobRole path that makes its S3 calls subject to the role's resource scope.

Similar open issues exist in this family — for example 20261225T125803Z-batch-s3-a-24-wide-batch-array-job-1e5a00.md, 20261225T114950Z-batch-s3-a-24-wide-batch-array-job-db254a.md and 20261225T100900Z-batch-s3-a-24-wide-batch-array-job-813059.md — but the replay report does not mark this check as owned by any of them, so it is filed on its own and those issues are named here for context.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS): DescribeJobs on the array parent eventually reports arrayProperties.statusSummary with SUCCEEDED=24 and FAILED=0; ListJobs across statuses enumerates exactly 24 children with indexes 0..23, 24 distinct container.taskArn values, exactly one attempt each and container.exitCode 0; every child reports startedAt and stoppedAt and at least one child's startedAt is >= the earliest stoppedAt (wave draining under maxvCpus=4 at 0.25 vCPU per child); S3 holds exactly in/shard-0..23, out/shard-0..23 and out/probe-report; the probe container's PUT to other/ is refused with HTTP 403 and <Code>AccessDenied</Code>, nothing is left under other/, and its in-scope PUT to out/ succeeds.

Actual (emulator): no assertion is ever reached. The suite reports for batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied: 'the check timed out: its process outlived its 60s budget and was killed'. The budget-capped poll for the array job's terminal status never saw SUCCEEDED/FAILED nor any FAILED child in statusSummary, so no child records, no S3 shard objects and no AccessDenied refusal were produced inside the budget.

## Steps to Reproduce
1. Create an S3 bucket and PUT 24 objects in/shard-0 .. in/shard-23 of known content.
2. Create an IAM job role allowing only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus an IAM task-execution role and a CloudWatch log group.
3. CreateComputeEnvironment: type=MANAGED, state=ENABLED, computeResources.type=FARGATE, maxvCpus=4; CreateJobQueue referencing it; poll both to status=VALID.
4. RegisterJobDefinition twice (modes 'shard' and 'probe') with containerProperties resourceRequirements VCPU=0.25, MEMORY=1024, jobRoleArn set to the scoped role, awslogs logging.
5. SubmitJob the shard definition with arrayProperties={'size': 24}; SubmitJob the probe definition once.
6. Poll DescribeJobs on the array parent until status is SUCCEEDED/FAILED or statusSummary reports a FAILED child; then ListJobs the children and read each child's arrayProperties.index, container.taskArn, attempts, exitCode, startedAt and stoppedAt.
7. List and GET the bucket's keys and the probe job's out/probe-report to read the refusal it observed.
Observed: the array parent never reaches a terminal status and no child is enumerable — the check process is killed at its 60s budget with no assertion evaluated.
