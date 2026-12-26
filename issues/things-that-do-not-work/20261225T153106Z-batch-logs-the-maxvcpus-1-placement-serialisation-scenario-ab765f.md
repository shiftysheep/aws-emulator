Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: d84d26780f19fe3d9119c1a7648116224380adea

# batch__logs: the maxvCpus=1 placement-serialisation scenario reaches no verdict — no RUNNING occupancy, no RUNNABLE hold, no ListJobs backlog and no released-job log stream are ever graded

> _Note: this issue was identified against the code base at commit `d84d26780f19fe3d9119c1a7648116224380adea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: with a Fargate compute environment capped at computeResources.maxvCpus=1 and two 1-vCPU jobs on its queue, the emulator never produces the observable sequence AWS does — a first job occupying the environment in RUNNING, a second job parked in RUNNABLE while that occupancy lasts, and the second job placed and run to SUCCEEDED once the first SUCCEEDS, with its own awslogs stream. The whole scenario reaches no verdict: the check's process outlives its 60s budget and is killed with no assertion result. Failing check: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

AWS: Smithy (com-amazonaws-batch-awsbatchv20160810) — SubmitJob POST /v1/submitjob (required jobName/jobQueue/jobDefinition; errors ClientException 400, ServerException 500), DescribeJobs POST /v1/describejobs, ListJobs POST /v1/listjobs paginated on nextToken/jobSummaryList with a jobStatus filter; JobStatus enum = SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED. The scheduling semantics themselves are recorded behavior only: maxvCpus is a hard capacity cap, so a second 1-vCPU job submitted while the single vCPU is held is never placed — DescribeJobs reports it only in SUBMITTED/PENDING/RUNNABLE (never STARTING/RUNNING, never FAILED) for the whole occupancy window, it must be seen in RUNNABLE rather than stalling in SUBMITTED/PENDING, and ListJobs(jobQueue, jobStatus="RUNNABLE") must list that jobId. When the first job SUCCEEDS with container.exitCode 0, the held job is placed on its own and reaches SUCCEEDED (nothing cancels or re-submits it), reports its own logStreamName under the job definition's awslogs-stream-prefix (distinct from the first job's), and that stream holds exactly the lines its command wrote, with the released container's first event timestamp no earlier than the first container's last event timestamp.

Emulator: no verdict for any of it. The replay reports the check as a mismatch whose process was killed at the 60s budget, so the RUNNING-occupancy assertion, the RUNNABLE-hold assertion, the ListJobs RUNNABLE-membership assertion, the SUCCEEDED/exitCode assertions, the per-job awslogs stream assertions and the cross-stream ordering assertion were all left ungraded. Nothing in the run shows the first job reaching RUNNING and holding it, nor the second job being observed in RUNNABLE. Hypothesis: the job state machine does not advance two queued jobs through a capacity-gated sequence in observable time, so every poll in the body runs against jobs that never change status and the body never reaches an assertion before the budget expires.

Why: a client cannot tell from this emulator whether maxvCpus is a constraint or advice. Work submitted beyond the cap either appears to run concurrently (over-committing capacity the caller sized deliberately) or sits in a status the caller's poll loop never sees change, so queue-depth dashboards, RUNNABLE-based backlog alarms and any job-ordering assumption built on "the second job starts after the first finishes" are all unverifiable, as is the per-job log stream a caller follows to read its container's output.

Fix: the Batch job scheduler and job state machine — vCPU accounting of running jobs against the compute environment's computeResources.maxvCpus, the SUBMITTED->PENDING->RUNNABLE hold while the cap is saturated, the RUNNABLE->STARTING->RUNNING->SUCCEEDED progression once capacity frees, and the job record's container.logStreamName/awslogs publication that CloudWatch Logs serves for each attempt.

Traces: behavioral check batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it (verdict mismatch, process killed at the 60s budget). Open issues that describe a similar scenario but do not carry this check's replay key: 20261225T141415Z-batch-logs-a-maxvcpus-1-fargate-compute-environment-c7edfd.md, 20261225T114950Z-batch-logs-the-maxvcpus-1-capacity-serialisation-scenario.md, 20261225T080228Z-batch-logs-the-maxvcpus-1-placement-serialisation-scenario-e06bf1.md.

## Evidence
Expected (AWS): first SubmitJob (1 vCPU, maxvCpus=1 environment) -> DescribeJobs reports RUNNING; second SubmitJob of the same definition -> over the whole window in which the first stays RUNNING, DescribeJobs reports the second only in {SUBMITTED, PENDING, RUNNABLE} and at least once in RUNNABLE, and ListJobs(jobQueue, jobStatus="RUNNABLE") includes its jobId. After the first reaches SUCCEEDED with container.exitCode == 0 and a logStreamName under the awslogs-stream-prefix, the second reaches SUCCEEDED on its own, with a DIFFERENT logStreamName whose events are exactly the two lines its command echoed, and whose first event timestamp (ms) is >= the first container's last event timestamp.

Actual (emulator): no verdict at all. Replay reports `[mismatch] batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it` with `Error: the check timed out: its process outlived its 60s budget and was killed` — the process was killed before the RUNNING-occupancy, RUNNABLE-hold, ListJobs-backlog, SUCCEEDED, log-stream and ordering assertions executed. The statuses, exit codes and log streams the emulator would report for the two capacity-gated jobs are therefore unobserved.

## Steps to Reproduce
1. CreateLogGroup for the job definition's awslogs configuration; create a Fargate task execution role allowing ecr pull plus logs:CreateLogStream/logs:PutLogEvents.
2. CreateComputeEnvironment: type=MANAGED, state=ENABLED, computeResources={type: "FARGATE", maxvCpus: 1, subnets, securityGroupIds}; wait until status VALID. CreateJobQueue over it; wait VALID.
3. RegisterJobDefinition type=container, platformCapabilities=["FARGATE"], resourceRequirements VCPU=1 / MEMORY=2048, command ["sh","-c","echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER"], logConfiguration awslogs with a stream prefix.
4. SubmitJob #1 with containerOverrides.environment MARKER=FIRST, HOLD=<hold seconds>; poll DescribeJobs until it reads RUNNING.
5. SubmitJob #2 with MARKER=SECOND, HOLD=1. While job #1 stays RUNNING, poll DescribeJobs on both: job #2 must only ever read SUBMITTED/PENDING/RUNNABLE and must be seen in RUNNABLE.
6. ListJobs(jobQueue=<queue>, jobStatus="RUNNABLE") must include job #2's jobId.
7. Wait for job #1 to reach SUCCEEDED with container.exitCode == 0 and a container.logStreamName starting with the stream prefix; read its stream and find "DONE=FIRST".
8. Wait for job #2 to reach SUCCEEDED; its container.logStreamName must differ from job #1's and its stream must hold exactly ["BEGIN=SECOND", "DONE=SECOND"].
9. Compare timestamps: the "BEGIN=SECOND" event must not predate the "DONE=FIRST" event.
Today the replay never reaches step 5's assertions: the process is killed at the 60s budget.
