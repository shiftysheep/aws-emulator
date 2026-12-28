Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.job-runs-to-succeeded-with-exit-code-and-status-sequence
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.job-runs-to-succeeded-with-exit-code-and-status-sequence|run#10|AssertionError|assert set(trace) & {"RUNNABLE", "STARTING", "RUNNING"}, (
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: e5358f9cf159a87648ff8b3770194622d629bd9b

# batch: a Fargate job teleports from SUBMITTED straight to SUCCEEDED — it is never observable in RUNNABLE/STARTING/RUNNING

> _Note: this issue was identified against the code base at commit `e5358f9cf159a87648ff8b3770194622d629bd9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJobs

## Description
Cause 1 of 1: a submitted Batch job is marked terminal without ever passing through the queued/placement states, so DescribeJobs polling only ever observes SUBMITTED and then SUCCEEDED.

AWS: Smithy: JobStatus is an enum of SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED, and JobDetail$status is documented as "The current status for the job", with the note pointing at "Jobs stuck in RUNNABLE status" — i.e. a job is scheduled through the queue (SUBMITTED -> PENDING/RUNNABLE), placed (STARTING), executed (RUNNING) and only then becomes SUCCEEDED/FAILED. A client polling DescribeJobs at a few-second interval while a Fargate container is pulled and run therefore observes at least one of RUNNABLE, STARTING or RUNNING before the terminal status, and the sequence never moves backwards through that ranking. The non-terminal states are observable because real placement and container execution take wall-clock time; the terminal state is reached only after the attempt actually ran (container.taskArn, container.exitCode, attempts[0], startedAt/stoppedAt all follow from it).

Emulator: the job's status goes directly from SUBMITTED to SUCCEEDED. The check polls DescribeJobs every 5 s and records the ordered sequence of distinct statuses; the recorded trace is exactly ['SUBMITTED', 'SUCCEEDED']. The assertion that fails is `set(trace) & {"RUNNABLE", "STARTING", "RUNNING"}` with "job reached SUCCEEDED without ever being observed queued or running: ['SUBMITTED', 'SUCCEEDED']". No non-terminal placement state is ever published, so the job is completed by fiat rather than scheduled, placed and run.

Why: a client that waits on Batch job progress — the Batch job-state waiters, any poller that distinguishes "still queued" (RUNNABLE, which indicates capacity/placement pressure) from "running" (RUNNING, which indicates the container started), dashboards and state-change consumers, and every test that asserts a job was actually placed — gets a job that appears to have executed while no placement ever happened. Capacity, queue depth and placement defects are invisible behind the teleport, and consumers keyed on the intermediate states (e.g. starting log tailing at RUNNING) never fire.

Fix: the Batch job scheduler/state machine in the batch service crate — the component that advances a submitted job through PENDING/RUNNABLE/STARTING/RUNNING before marking it terminal, and the DescribeJobs handler that publishes JobDetail$status from it. The job must be published in a queued state after SubmitJob, advanced to STARTING/RUNNING when its attempt is placed against the compute environment, and only moved to SUCCEEDED when the attempt finishes — with status monotonic through the enum's ranking.

Traces: behavioral check batch.job-runs-to-succeeded-with-exit-code-and-status-sequence (mismatch; assertion at line 491 of check_batch_job_runs_to_succeeded_with_exit_code_and_status_sequence.py). Related but distinct open issue 20261109T161717Z-batch-3-net-new-causes-tag-untag-204.md covers a Fargate job that never reaches SUCCEEDED at all; this is the opposite shortcut — it reaches SUCCEEDED without ever being scheduled.

## Evidence
Expected (AWS): DescribeJobs status sequence for a Fargate job running `/bin/sh -c 'exit 0'` passes through at least one of RUNNABLE/STARTING/RUNNING before SUCCEEDED, monotonic through JobStatus = SUBMITTED|PENDING|RUNNABLE|STARTING|RUNNING|SUCCEEDED|FAILED.
Actual (emulator): observed trace is ['SUBMITTED', 'SUCCEEDED'] — no queued or running state is ever published.
Failure: AssertionError: job reached SUCCEEDED without ever being observed queued or running: ['SUBMITTED', 'SUCCEEDED']

## Steps to Reproduce
1. Create an IAM ECS task execution role and a MANAGED FARGATE compute environment plus a job queue associated with it (wait for VALID).
2. RegisterJobDefinition of a FARGATE container job with command ["/bin/sh", "-c", "exit 0"].
3. SubmitJob against that queue.
4. Poll DescribeJobs every ~2-5 s and record the ordered sequence of distinct `status` values until SUCCEEDED/FAILED.
5. Observe the sequence is ['SUBMITTED', 'SUCCEEDED']; no RUNNABLE, STARTING or RUNNING is ever reported.
