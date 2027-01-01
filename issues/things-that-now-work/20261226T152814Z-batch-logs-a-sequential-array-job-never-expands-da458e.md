Issue-Resolution: PARTIAL
Issue-Resolution-Note: The reported cause — "an array job submitted with dependsOn=[{type:
 SEQUENTIAL}] is never expanded into children and no child is ever dispatched, so the array parent
 never reaches a terminal status" — does NOT reproduce. Measured in process against the services
 that own the facts (Batch, Amazon ECS, Amazon EC2, CloudWatch Logs, IAM on one engine), on a
 MANAGED/FARGATE environment publishing 4 vCPUs against 0.25-vCPU children, for exactly the
 recorded submit (arrayProperties={size:3}, dependsOn=[{"type":"SEQUENTIAL"}], children running
 `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`
 with awslogs delivery): the submit expands into `<arrayJobId>:0..2`, the children run strictly one
 at a time in ascending index order (startedAt 3.0 s, 11.0 s and 19.1 s after the submit, each
 child starting only after the one before it stopped), the parent reports SUCCEEDED 25.2 s after
 the submit with arrayProperties.statusSummary.SUCCEEDED == 3 and every live status counting none,
 each child reports arrayProperties.index == i, container.exitCode == 0 and a log stream of its
 own, and the array's log group already holds exactly one stream per child with exactly that
 child's own BEGIN=i / END=i lines at the instant the parent reports terminal.
 What this change adds is the one face of that no suite pinned: tests/all/
 array_output_is_whole_when_its_parent_settles.rs asserts, over a table of array sizes, program
 shapes and both array forms (SEQUENTIAL and no dependency at all), that a client which polls the
 PARENT for a terminal status and then reads once finds the whole array already there — every
 child's index, exit status and stream, the parent's summary counting them, and the group holding
 every line the children printed. It passes. The same change closes the equally-not-reproducing
 cause of 20261211T183025Z, 20261225T205038Z, 20261226T081000Z, 20261226T092008Z,
 20261226T220720Z (cause 2) and 20261227T130357Z, which report this same scenario class.
 What is still OPEN is the replay verdict, and it is NOT the expansion, the dispatch, the ordering
 or any fact the check grades: the check is killed at the harness's 60 s budget. Measured here by
 driving the array's own wall clock down and replaying: with the chain at 25.2 s the kill lands in
 the check's own log-group convergence gate (`_await_group_settled`, which reads the group
 repeatedly and goes on once the view stops changing); with the chain cut to 16.2 s it still dies
 with no frame; and with every span of this chain collapsed (the job phase span to 100 ms and the
 reading of a named wait to a sixtieth), so that the array settles SUCCEEDED with all six lines
 delivered 3.8 s after the submit, the check is STILL killed — now inside a later poll loop of its
 own. So the budget is spent on the check's own client-side waits (its setup polling, that
 convergence gate and its estate teardown), which no emulator-side change reaches. No further
 array-side speed-up is available that is faithful: the chain's remaining cost is one observable
 transition per status per child (JOB_PHASE_MILLIS) plus this emulator's bounded reading of the
 wait each child's program names, and cutting either makes a running job unobservable to a client
 polling at AWS's own cadence — which `the_status_ladder_is_observable_to_a_polling_client.rs` and
 `capacity_hold_outlasts_a_polling_clients_discovery.rs` hold this project to — for a saving that
 was measured NOT to change the verdict.
Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f2daa9206387f5d1426ee3fe21060bbb4a3d6432

# batch__logs: a SEQUENTIAL array job never expands or dispatches its children — the parent never settles, so the one-at-a-time ascending-index ordering, the per-child indexes/exit codes and the per-child awslogs streams are never produced (1 cause)

> _Note: this issue was identified against the code base at commit `f2daa9206387f5d1426ee3fe21060bbb4a3d6432`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array job submitted with `dependsOn=[{type: SEQUENTIAL}]` is never expanded into children and no child is ever dispatched, so the array parent never reaches a terminal status.
Failing check: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

  AWS: Smithy (com.amazonaws.batch, services/service-com-amazonaws-batch-awsbatchv20160810) — SubmitJob accepts `arrayProperties` (ArrayProperties.size, "The size of the array job") and `dependsOn` (JobDependencyList of JobDependency{jobId, type}, where `type` is the ArrayJobDependency enum [N_TO_N, SEQUENTIAL]); a JobDependency carrying a `type` and NO `jobId` is the sequential-array form, i.e. the dependency holds between the children of this very submission. DescribeJobs returns ArrayPropertiesDetail, whose `statusSummary` is "A summary of the number of array job children in each available job status" (returned for parent array jobs) and whose `index` is "The job index within the array that's associated with this job" (returned for array job children). Beyond the model this is recorded behavior: a size-N array job with dependsOn=[{type: SEQUENTIAL}], submitted onto a compute environment whose maxvCpus could hold every child at once (so capacity is demonstrably not what serialises them), expands into N children addressable as `<arrayJobId>:<index>`, runs them strictly one after another in ascending index order, and settles the parent to SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == N once every child exits 0. Each child is its own container execution: DescribeJobs reports arrayProperties.index == i and container.exitCode == 0, and each child writes to its OWN awslogs stream, so child i's first logged line follows child i-1's last.

  Emulator: nothing in the array ever runs. The check is killed at its time budget while polling DescribeJobs on the array parent for a terminal status ("the check timed out: its process outlived its 60s budget and was killed"). The parent never becomes terminal, arrayProperties.statusSummary never accounts for any child, ListJobs across every status never enumerates `<arrayJobId>:0..N-1`, no child reports arrayProperties.index, container.exitCode or an awslogs stream, and so the one-at-a-time ascending-index ordering has no observable form at all. This is not one slow container: each child's dwell is a fixed short sleep and the whole N-child sequence fits inside the budget on real AWS.

  Why: a client that expresses an ordered pipeline as a single SEQUENTIAL array job gets no pipeline. SubmitJob succeeds and returns a jobId, but the work never executes, the parent never terminates, no child is addressable, no index or exit code is reported and nothing is logged — so any orchestration that waits on the array parent (a poller, a Step Functions batch:submitJob.sync task, a CI gate) hangs forever instead of completing, and every downstream effect the children were supposed to produce is simply absent.

  Fix: the array-job expansion and child-scheduling path behind SubmitJob, together with the job-attempt state DescribeJobs/ListJobs read — expand arrayProperties.size into N child jobs with arrayProperties.index set, gate each index on the termination of its predecessor when dependsOn carries type=SEQUENTIAL with no jobId, run each child as its own container with its own awslogs stream, and roll the children's terminal statuses up into the parent's arrayProperties.statusSummary and final status.

  Related open issues that look similar but do NOT carry this check's replay key (the suite marked this check neither ALREADY FILED nor OWNED, because a check killed at its time budget leaves no stack frame to key on): 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md, 20261211T183025Z-batch-logs-a-sequential-array-job-never-expands.md, 20261225T205038Z-batch-logs-a-sequential-array-job-never-dispatches.md, 20261226T040956Z-batch-logs-a-sequential-array-job-never-dispatches-658c23.md, 20261226T081000Z-batch-logs-a-sequential-array-job-s-children--r2.md and 20261226T092008Z-batch-logs-a-sequential-array-job-never-dispatches-2f7082.md. If a fixer closes this cause with the same change that closes any of those, say so explicitly rather than closing it unrun.

  Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Suite: 1484/1613 passed (92.0%); service `batch__logs` 6/10 (60%), 4 failed — three OWNED by existing issues, this one marked neither ALREADY FILED nor OWNED.

[mismatch] batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), from the check body:
  - the array parent reaches SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == <array size>;
  - ListJobs enumerated across every status lists exactly <array size> children named `<arrayJobId>:<i>`;
  - DescribeJobs on each child returns status SUCCEEDED, container.exitCode == 0 and arrayProperties.index == i;
  - each child reports its own awslogs stream (all stream names distinct), and child i's first logged line follows child i-1's last, on a compute environment sized to run them all at once (4 vCPUs against 3 x 0.25-vCPU children, so capacity is not the serialiser).
Actual: the parent never reaches a terminal JobStatus, so none of the above exists — no statusSummary roll-up, no enumerable children, no per-child index/exitCode/stream and therefore no observable ordering.

The 60s figure is this run's harness budget and the array size (3), the per-child dwell (15s) and the vCPU numbers are the check's inputs; the requirement is that a SEQUENTIAL array job expands and dispatches its children at all, one at a time in ascending index order, and settles its parent.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Create a CloudWatch log group and an IAM Fargate task-execution role.
3. CreateComputeEnvironment MANAGED/FARGATE with computeResources.maxvCpus large enough to run every child at once (e.g. 4 vCPUs against 0.25-vCPU children) and poll to VALID; CreateJobQueue ENABLED on it and poll to VALID.
4. RegisterJobDefinition with awslogs logging to that log group and command `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep <dwell>; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`.
5. SubmitJob with arrayProperties={size: 3} and dependsOn=[{type: 'SEQUENTIAL'}] (a type with no jobId).
6. Poll DescribeJobs on the returned array jobId for a terminal status, then ListJobs (arrayJobId filter, every status) and DescribeJobs on `<arrayJobId>:0`, `:1`, `:2`.
7. Observe: the parent never becomes terminal and no child is ever produced or dispatched. In AWS the parent reaches SUCCEEDED with statusSummary.SUCCEEDED == 3, each child reports its index and exitCode 0, and the three children's awslogs streams show strictly non-overlapping, index-ordered execution.
