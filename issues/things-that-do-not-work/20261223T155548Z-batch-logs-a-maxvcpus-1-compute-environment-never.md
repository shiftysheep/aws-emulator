Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 7244c9911b25bbedc30763b584d34b822cd18ec9

# batch__logs: a maxvCpus=1 compute environment never serialises two 1-vCPU jobs — no RUNNING window, no RUNNABLE hold, no ListJobs backlog and no per-attempt awslogs stream

> _Note: this issue was identified against the code base at commit `7244c9911b25bbedc30763b584d34b822cd18ec9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a MANAGED/FARGATE compute environment whose computeResources.maxvCpus is 1, fed two 1-vCPU jobs registered from the same job definition, never produces any of the observable states that the vCPU cap is defined by: the first job never reaches RUNNING, the second is never held in RUNNABLE (and never appears in the queue's RUNNABLE ListJobs page), neither job reaches a terminal status, and neither attempt's awslogs stream is ever created or written. Failing check id: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

Related open issues that do NOT cover this failure (the replay does not mark this check OWNED by any of them, so their recorded replay keys differ from this run's): 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md, 20261221T203115Z-batch-logs-the-maxvcpus-capacity-cap-scenario-still.md and 20261223T031010Z-batch-logs-the-maxvcpus-capacity-cap-never-serialises.md all describe this same scenario, and 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md documents the underlying placement defect (a placed job ends FAILED with an emulator-authored reason instead of reaching RUNNING). A fixer should close them together with this one rather than treat this as a separate work item's worth of code.

AWS: Smithy com.amazonaws.batch#SubmitJob (POST /v1/submitjob, HTTP 200) returns jobId/jobName/jobArn; com.amazonaws.batch#JobStatus is the enum SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED and a job walks that sequence; com.amazonaws.batch#ListJobs (POST /v1/listjobs, paginated on nextToken over the required jobSummaryList) takes jobQueue plus jobStatus: JobStatus. A compute environment's vCPU ceiling serialises placement: with computeResources.maxvCpus=1 against a job definition requesting VCPU "1", the first job is placed and stays RUNNING for as long as its container process runs, and the second submitted job is held — only ever SUBMITTED, PENDING or RUNNABLE, at least once RUNNABLE, never STARTING/RUNNING and never FAILED — with its jobId present in ListJobs(jobQueue=<queue>, jobStatus="RUNNABLE").jobSummaryList. When the first container exits, that job becomes SUCCEEDED with container.exitCode 0 and container.logStreamName named from the job definition's awslogs-stream-prefix (a "<prefix>/..." stream); only then is the held job placed, without being cancelled or re-submitted, and it runs to SUCCEEDED in its OWN distinct stream whose events are exactly the lines its own command emitted, with its first event timestamped no earlier than the first container's last event. The vCPU serialisation, the stream-per-attempt naming and the ordering are not stated in the Smithy model — recorded behavior only; the requirement is the state sequence, the ListJobs membership, the one-stream-per-attempt rule and the ordering, never any particular number of seconds.

Emulator: the scenario reaches none of those states. The replay collects no status timeline for either job, no RUNNABLE ListJobs membership and no readable log stream, and the check is killed with no verdict at all ("the check timed out: its process outlived its 60s budget and was killed"). The runner's budget figure is environment-specific and is not itself the requirement; what diverges is that the submit → RUNNING → hold-in-RUNNABLE → terminal → release sequence never advances, so nothing about capacity-based queueing can be read from the emulator.

Why: a client that sizes a compute environment with maxvCpus and relies on Batch to queue the overflow gets no queueing behavior it can observe or depend on. Nothing confirms that an unplaceable job WAITS in RUNNABLE instead of failing, that ListJobs(jobStatus=RUNNABLE) reports the backlog a scheduler, dashboard or autoscaler reads, that the held job is later placed without re-submission, that each attempt gets its own awslogs stream named from awslogs-stream-prefix, or that two containers were never co-resident on a one-vCPU environment.

Fix: the job placement and lifecycle state machine behind SubmitJob in the batch crate, together with its awslogs delivery path — debit the compute environment's vCPU budget when a job is placed, hold unplaceable jobs in RUNNABLE and surface them through ListJobs's jobStatus filter, drive the RUNNING→terminal transition from the container actually finishing (populating container.exitCode and container.logStreamName from the definition's awslogs-stream-prefix), credit the vCPUs back so the held job is placed, and create and deliver each attempt's own log stream — and it must advance promptly enough for those states to be observable.

Traces: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout. Service heading `batch__logs`: 6/10 passed (4 failed); the other three batch__logs failures are marked OWNED by open issues and were skipped, and this one is the only batch__logs failure the report leaves unowned.

[mismatch] batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): job A (containerOverrides MARKER=FIRST) reaches RUNNING and stays RUNNING while its container runs; while A is RUNNING, job B (MARKER=SECOND) is observed only in SUBMITTED/PENDING/RUNNABLE and at least once in RUNNABLE, and B's jobId is returned by ListJobs(jobQueue=<queue>, jobStatus='RUNNABLE').jobSummaryList; A then reaches SUCCEEDED with container.exitCode 0 and a container.logStreamName under the definition's awslogs-stream-prefix containing its DONE line; B is then placed without re-submission, reaches SUCCEEDED, and its own distinct stream holds exactly its two BEGIN/DONE lines with the BEGIN event timestamped no earlier than A's DONE event.

Actual (emulator): none of those observations is reachable. No job ever reports RUNNING, no job is ever reported RUNNABLE or returned by the RUNNABLE ListJobs page, no job reaches SUCCEEDED/FAILED, and no awslogs stream exists for either attempt; the scenario produces no verdict.

## Steps to Reproduce
1. Boot the emulator from this checkout. CreateLogGroup for the job output; create an IAM role trusted by ecs-tasks.amazonaws.com allowing the ECR Public pull actions plus logs:CreateLogStream and logs:PutLogEvents.
2. Create a VPC with two subnets. CreateComputeEnvironment type MANAGED with computeResources.type FARGATE and computeResources.maxvCpus=1 over those subnets; poll DescribeComputeEnvironments until status VALID. CreateJobQueue over that compute environment; poll DescribeJobQueues until VALID.
3. RegisterJobDefinition with containerProperties.command ["sh","-c","echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER"], resourceRequirements VCPU "1" and MEMORY "2048", executionRoleArn set, and logConfiguration logDriver=awslogs naming the log group with an awslogs-stream-prefix.
4. SubmitJob #1 with containerOverrides.environment MARKER=FIRST, HOLD=150; poll DescribeJobs until its status is RUNNING.
5. SubmitJob #2 with containerOverrides.environment MARKER=SECOND, HOLD=1. While job #1 is RUNNING, poll DescribeJobs for both jobs and page ListJobs(jobQueue=<queue>, jobStatus='RUNNABLE').
6. Observe the divergence: job #1 never reports RUNNING, job #2 is never reported RUNNABLE and never appears in the RUNNABLE ListJobs page, neither job reaches SUCCEEDED, and no awslogs stream is created for either attempt — so the hold and the later release can never be observed.
7. Re-replay the check id in trace_ids to confirm the fix.
