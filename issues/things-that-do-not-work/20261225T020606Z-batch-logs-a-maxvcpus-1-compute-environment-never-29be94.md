Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 9f4367b367b4d8809ae584763be906c4102ad9b1

# batch__logs: a maxVcpus=1 compute environment never holds a second 1-vCPU job in RUNNABLE and then runs it — the capacity-gated job sequence reaches no verdict

> _Note: this issue was identified against the code base at commit `9f4367b367b4d8809ae584763be906c4102ad9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: with a Fargate compute environment capped at maxVcpus=1 and a 1-vCPU job definition, the two-job capacity sequence never progresses to an observable state, and the check is killed at its budget.

AWS: AWS Batch places jobs only within the compute environment's maxVcpus. A first 1-vCPU job submitted to a queue backed by a maxVcpus=1 environment reaches RUNNING and occupies the whole environment; a second identical job submitted while the first runs stays in RUNNABLE — it is reported by ListJobs(jobStatus='RUNNABLE') and never placed, so it has no startedAt and writes nothing to its log stream. When the first job SUCCEEDS, the capacity is released and the second job is placed, runs and reaches SUCCEEDED, writing exactly its own BEGIN=/DONE= markers to its own awslogs stream, with its first event no earlier than the first container's last. (Recorded behavior for the ordering; the RUNNABLE-until-capacity-frees state machine is AWS Batch's documented placement rule.)

Emulator: the sequence never reaches an assertable state within the check's budget — the whole budget is consumed in the state waits, so the emulator does not drive the submitted jobs through RUNNING -> SUCCEEDED (or does not release capacity so the second job can move off RUNNABLE) in bounded time. The setup calls (CreateComputeEnvironment with maxVcpus=1, CreateJobQueue, RegisterJobDefinition with vcpu=1/memory=2048 and the awslogs log configuration, and both SubmitJob calls) are accepted.

Why: a client that relies on Batch's vCPU admission control — queue depth monitoring, cost caps, serialising jobs that share an external resource — gets no usable signal: it cannot observe a job waiting in RUNNABLE for capacity, cannot observe the hand-off when capacity frees, and sees no per-job log stream content. Orchestration that waits on job status transitions hangs instead of completing.

Fix: the batch service's job scheduler/state machine and its awslogs delivery — placement must account the job definition's vCPU against the compute environment's maxVcpus, keep an unplaceable job in RUNNABLE (and list it there), advance a placed job through RUNNING to SUCCEEDED, and release its capacity on completion so the queued job is then placed.

Traces: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it. (The other batch__logs failures in this run are OWNED by 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md and 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md and are not part of this cause.)

## Evidence
Check batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it: 'the check timed out: its process outlived its 60s budget and was killed' (suite verdict: mismatch). The check submits the first job and waits for status in {'RUNNING'} | TERMINAL, asserting first['status'] == 'RUNNING' before submitting the second; it then observes the second job for a placement it must not get and finally waits for both to SUCCEED. No status assertion was reached, so the emulator did not produce RUNNING (or any terminal status that would have failed the assertion fast) for the first job within the budget.

## Steps to Reproduce
1. batch.create_compute_environment (Fargate) with maxvCpus=1, batch.create_job_queue on it.
2. batch.register_job_definition with resourceRequirements VCPU='1', MEMORY='2048', command ['sh','-c','echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER'] and an awslogs logConfiguration pointing at a created log group.
3. batch.submit_job with containerOverrides environment MARKER=FIRST, HOLD=150; poll describe_jobs until status is RUNNING or terminal.
4. While the first runs, batch.submit_job the same definition with MARKER=SECOND; poll describe_jobs and list_jobs(jobStatus='RUNNABLE').
5. AWS: first RUNNING, second listed RUNNABLE and unplaced, then SUCCEEDED after the first. Emulator: no status transition is observed before the budget expires.
