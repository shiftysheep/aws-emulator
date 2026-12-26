Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 2ae31ff15afc8bf00f137159c954764115e45082

# batch__logs: the maxvCpus=1 capacity-serialisation scenario reaches no verdict — the first job's RUNNING occupancy, the second job's RUNNABLE hold and its release are never observable inside the check budget

> _Note: this issue was identified against the code base at commit `2ae31ff15afc8bf00f137159c954764115e45082`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a MANAGED/FARGATE compute environment with maxvCpus=1 does not drive two 1-vCPU jobs through an observable, serialised lifecycle. The check `batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it` never reaches any of its assertions: its process consumes the whole 60s budget and is killed, so neither the RUNNING occupancy, the RUNNABLE backlog, the ListJobs listing of the held job, nor the released job's log stream is ever graded. Failing check id: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

AWS: Smithy (com.amazonaws.batch) models JobStatus as the enum SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED, and ListJobs takes jobQueue + jobStatus so a queue's backlog is enumerable per status. AWS Batch places a submitted job against the compute environment's maxvCpus: with maxvCpus=1 and a 1-vCPU job definition, the first job is placed and reads RUNNING, a second identical job WAITS in RUNNABLE (and is returned by ListJobs with jobStatus=RUNNABLE on that queue) while the first holds the only vCPU, and is placed and run to SUCCEEDED only after the first goes terminal. Each container writes its own awslogs stream named from the job definition's awslogs-stream-prefix, reported as container.logStreamName. Beyond those model facts this is recorded behavior only: the recording shows each job reaching RUNNING and then SUCCEEDED with container.exitCode 0, each with a distinct `batch/...` log stream, and the second container's first event timestamp not preceding the first container's last one.

Emulator: the check is killed at its 60s budget with no assertion having been evaluated — 'the check timed out: its process outlived its 60s budget and was killed'. The replay therefore shows the emulator never presents the observable sequence this scenario is made of: within the budget the Batch estate (compute environment VALID → queue VALID → job placed → RUNNING → terminal) does not advance to a point the check can read, so no status, no ListJobs backlog and no log stream is ever produced for grading.

Why: a client that submits more work than a compute environment's maxvCpus can hold relies on Batch to queue the excess in RUNNABLE and release it as capacity frees. Against this emulator such a client sees a job estate that never advances to a readable placement outcome inside any reasonable client timeout, so capacity-gated pipelines (fan-out with a concurrency cap, workers that poll DescribeJobs/ListJobs for RUNNABLE backlog, log consumers keyed on container.logStreamName) hang rather than progress, and no capacity behaviour can be exercised at all.

Fix: the Batch job lifecycle/scheduler in the batch service crate — the SubmitJob handler and the state that advances a job through SUBMITTED → PENDING → RUNNABLE → STARTING → RUNNING → terminal against the compute environment's maxvCpus accounting, plus the DescribeJobs/ListJobs read paths that must expose RUNNING occupancy and the RUNNABLE backlog, and the container/awslogs stream the job reports. The lifecycle must reach each observable state promptly enough that a client polling it can read the transitions.

Similar open issues exist for this family (for example 20261225T080228Z-batch-logs-the-maxvcpus-1-placement-serialisation-scenario-e06bf1.md, 20261225T100900Z-batch-logs-a-maxvcpus-1-fargate-compute-environment-fadb8b.md and 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md); none of them carries this check's replay key, so this failure is filed on its own and those issues are named here for context.

Traces: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

## Evidence
Expected (AWS): first SubmitJob → DescribeJobs reports status RUNNING while it holds the single vCPU; second SubmitJob → DescribeJobs reports only SUBMITTED/PENDING/RUNNABLE for the whole observation window, with RUNNABLE seen at least once, and ListJobs(jobQueue=<queue>, jobStatus=RUNNABLE) includes that jobId; when the first job reaches SUCCEEDED with container.exitCode 0 the held job is placed and also reaches SUCCEEDED with its own distinct container.logStreamName starting 'batch/'; the released container's first log event timestamp >= the first container's last.

Actual (emulator): no assertion is ever reached — the suite reports for check batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it: 'the check timed out: its process outlived its 60s budget and was killed'. No RUNNING status, no RUNNABLE backlog, no ListJobs membership and no log stream were produced for grading inside the budget.

## Steps to Reproduce
1. Create an IAM execution role and a network (VPC + public subnet + IGW + default security group).
2. CreateComputeEnvironment: type=MANAGED, state=ENABLED, computeResources.type=FARGATE, maxvCpus=1, with that subnet/security group; poll DescribeComputeEnvironments until status=VALID.
3. CreateJobQueue (state=ENABLED) referencing the compute environment; poll DescribeJobQueues until status=VALID.
4. RegisterJobDefinition with containerProperties resourceRequirements VCPU=1, MEMORY=2048 and command ['sh','-c','echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER'], awslogs driver with a stream prefix.
5. SubmitJob with containerOverrides MARKER=FIRST, HOLD=150; poll DescribeJobs until status=RUNNING.
6. SubmitJob a second job with MARKER=SECOND, HOLD=1 and poll DescribeJobs on both jobs: the first must stay RUNNING and the second must only be seen in SUBMITTED/PENDING/RUNNABLE, with RUNNABLE seen at least once, and must appear in ListJobs(jobQueue, jobStatus='RUNNABLE').
7. Wait for the first job to reach SUCCEEDED, then for the second to be placed and reach SUCCEEDED, and read each job's container.logStreamName from CloudWatch Logs.
Observed: the sequence never becomes observable — the check process is killed at its 60s budget before any of these reads yields the expected state.
