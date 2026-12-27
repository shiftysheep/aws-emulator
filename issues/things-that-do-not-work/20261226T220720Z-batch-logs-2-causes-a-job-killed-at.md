Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-attempt-timeout-kills-container-before-completion-marker batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Key: batch__logs.batch-attempt-timeout-kills-container-before-completion-marker|run#24|AssertionError|assert not any("DONE" in m for m in victim_msgs), (
Issue-Key: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order|_await_group_settled#6|Timeout|return view
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 2f9fd113f0d630b817f00d042b0b889eba7a1a96

# batch__logs: 2 causes — a job killed at its attemptDurationSeconds still has its container's completion marker in its awslogs stream, and a SEQUENTIAL array job's children are never dispatched

> _Note: this issue was identified against the code base at commit `2f9fd113f0d630b817f00d042b0b889eba7a1a96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Two net-new root causes in the Batch attempt-execution / awslogs delivery path. Neither failing check is marked ALREADY FILED or OWNED in the replay report.

Cause 1 of 2: the awslogs stream of an attempt that was killed at its attempt timeout contains output the container could not have produced.
Failing check: batch__logs.batch-attempt-timeout-kills-container-before-completion-marker.
AWS: Smithy (com.amazonaws.batch) JobTimeout.attemptDurationSeconds — "The job timeout time (in seconds) that's measured from the job attempt's startedAt timestamp. After this time passes, Batch terminates your jobs if they aren't finished. The minimum value for the timeout is 60 seconds." Terminating the attempt signals the container; the container's log stream therefore holds only what the process actually wrote before it was killed. With the command `sh -c 'echo START; sleep <long> && echo DONE'`, the `&&` means DONE is written ONLY if the sleep RETURNED, so a job terminated while inside that sleep writes START and never DONE, while an identical job with a long timeout and a short sleep writes both. Recorded behavior only for the absolute durations; the requirement is that log content is what the process emitted, bounded by the kill.
Emulator: the victim job (attemptDurationSeconds=60 over a 300 s sleep) does end FAILED with a timeout-attributed reason — those assertions pass — but its own log stream reads ['START', 'DONE']. AssertionError: "DONE is written only when the 300 s sleep returns, so a job killed at 60 s must never write it: ['START', 'DONE']". The emulator publishes the command's full expected output regardless of the attempt having been terminated part-way, i.e. the log stream is synthesized from the job definition rather than from what ran.
Why: a client reads an attempt's log stream to find out how far the work got before the timeout cut it off. If the stream shows the completion marker, every conclusion drawn from logs inverts: a timed-out job looks like it finished its work, idempotency/retry decisions based on "did the last line get written" are made wrongly, and no test of partial execution, checkpointing or cleanup-on-kill can be written against the emulator.
Fix: the Batch attempt-execution component that produces the container's awslogs events — it must emit only the output the (simulated) process actually produced up to the point the attempt was terminated, rather than the command's full output, and must stop appending to the stream once the attempt is killed.

Cause 2 of 2: a SEQUENTIAL array job never expands/dispatches its children, so the one-at-a-time ascending-index execution reaches no verdict.
Failing check: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order (verdict mismatch, "Check timed out after 60.0s").
AWS: SubmitJob with arrayProperties{size: N} and dependsOn=[{"type": "SEQUENTIAL"}] (a type with no jobId — the documented sequential-array form, the dependency being between the children of that same submission) makes child i run only after child i-1 reaches a terminal status, in ascending index order, EVEN when the compute environment has capacity for all of them (here 4 vCPUs against 3 × 0.25 vCPU children, so capacity is not what serialises them). ArrayPropertiesDetail.statusSummary on the parent counts the children per status and the parent ends SUCCEEDED when all children exit 0; each child reports its own arrayProperties.index and its own awslogs stream, and child i's first line (BEGIN=i) is timestamped after child i-1's last line (END=i-1). Recorded behavior only for the absolute timings; the requirement is the expansion, the ordering and the parent's terminal state.
Emulator: no verdict at all. The replay reports only `Error: Check timed out after 60.0s` — the array is never expanded into children that run, so the parent never settles and neither the per-child indices, the per-child log streams nor the strict non-overlap can be observed. Open issues describe the same scenario (most recently 20261226T152814Z-batch-logs-a-sequential-array-job-never-expands-da458e.md); the replay report does not mark this check as owned by any of them, so it is filed here and those issues are named rather than relied upon.
Why: a client that uses a SEQUENTIAL array job to fan work out in strict order (migrations, staged rollouts, per-shard steps that must not overlap) gets no execution at all: no child runs, the parent never reaches a terminal status, and nothing can confirm that children do not run concurrently.
Fix: the Batch array-job expansion and dependency component behind SubmitJob — expanding arrayProperties.size into child jobs, applying a SEQUENTIAL dependsOn entry with no jobId as an intra-submission ordering constraint, dispatching child i only once child i-1 is terminal, and maintaining the parent's arrayProperties.statusSummary and terminal status — must advance the whole sequence, together with each child's awslogs stream.

Traces: batch__logs.batch-attempt-timeout-kills-container-before-completion-marker (mismatch, DONE present in the killed attempt's stream); batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order (mismatch, "Check timed out after 60.0s").

## Evidence
Cause 1 — Expected: for job definition command `sh -c 'echo START; sleep 300 && echo DONE'`, a job submitted with timeout{attemptDurationSeconds: 60} ends FAILED with the timeout attributed in statusReason/container.reason, reports its own distinct container.logStreamName, and that stream contains START and NEVER DONE (also on a settled re-read); stoppedAt - startedAt is far below 300 s. The control job (same definition, containerOverrides command `sh -c 'echo START; sleep 5 && echo DONE'`, timeout 3600) SUCCEEDS and its stream contains both markers, proving the log-read path works.
Actual: the control passes, the victim is FAILED with a timeout reason, but the victim's own stream reads ['START', 'DONE'] — `AssertionError: DONE is written only when the 300 s sleep returns, so a job killed at 60 s must never write it: ['START', 'DONE']`.

Cause 2 — Expected: SubmitJob(arrayProperties={size:3}, dependsOn=[{type:'SEQUENTIAL'}]) on a 4-vCPU Fargate queue with 0.25-vCPU children yields a parent that ends SUCCEEDED with arrayProperties.statusSummary SUCCEEDED=3/FAILED=0, three children with arrayProperties.index 0,1,2, each with its own awslogs stream holding BEGIN=<i> then END=<i>, and BEGIN=<i> timestamped no earlier than END=<i-1>.
Actual: no verdict — `Error: Check timed out after 60.0s`; no child is dispatched, the parent never settles, no per-child stream exists. (The 60.0s figure is the runner's per-check budget, not a requirement.)

## Steps to Reproduce
Cause 1:
1. CreateLogGroup for awslogs; create an ECS task execution role; CreateComputeEnvironment MANAGED/FARGATE (maxvCpus=4) and a job queue over it, both VALID.
2. RegisterJobDefinition with command ["sh","-c","echo START; sleep 300 && echo DONE"] and logConfiguration awslogs to that group.
3. SubmitJob (control) with containerOverrides.command ["sh","-c","echo START; sleep 5 && echo DONE"] and timeout{attemptDurationSeconds:3600}; SubmitJob (victim) with timeout{attemptDurationSeconds:60}.
4. Wait for both to be terminal; read each job's container.logStreamName with GetLogEvents.
5. Observe: the victim is FAILED with a timeout reason, but its stream contains DONE as well as START.

Cause 2:
1. CreateLogGroup; create an execution role; CreateComputeEnvironment MANAGED/FARGATE with computeResources.maxvCpus=4; CreateJobQueue over it; wait for both VALID.
2. RegisterJobDefinition: command ["sh","-c","echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; echo END=$AWS_BATCH_JOB_ARRAY_INDEX"], 0.25 vCPU, awslogs to that group.
3. SubmitJob with arrayProperties={"size":3} and dependsOn=[{"type":"SEQUENTIAL"}].
4. Poll DescribeJobs on the parent for a terminal status and ListJobs for the children.
5. Observe: the array never expands/dispatches, the parent never settles, and the check is cut off with no verdict.
