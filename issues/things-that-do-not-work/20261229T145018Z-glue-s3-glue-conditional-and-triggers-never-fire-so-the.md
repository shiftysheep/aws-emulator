Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__s3.and-conditional-trigger-starts-its-join-job-after-both-branches-succeed glue__s3.failed-branch-withholds-the-and-join-while-any-and-failed-triggers-fire
Issue-Key: glue__s3.and-conditional-trigger-starts-its-join-job-after-both-branches-succeed|_until#38|AssertionError|raise AssertionError(f"{what} did not happen in time; last read {value!r}")
Issue-Key: glue__s3.failed-branch-withholds-the-and-join-while-any-and-failed-triggers-fire|_until#37|AssertionError|raise AssertionError(f"{what} did not happen in time; last read {value!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# Glue conditional (AND) triggers never fire, so the workflow run never completes

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartWorkflowRun

## Description
Cause 1 of 1: a CONDITIONAL trigger whose predicate is satisfied never starts its action, so the workflow run stays RUNNING forever.
AWS: a CONDITIONAL trigger with Predicate.Logical AND over job-state conditions fires once every named job run reaches the required state, starting its action's job; the workflow run then reaches COMPLETED, and an ANY/AND-failed trigger fires on the failing branch while the AND-join is withheld. Smithy: CreateTrigger Type CONDITIONAL with Predicate{Logical, Conditions[{LogicalOperator, JobName, State}]}; GetWorkflowRun reports Status and Statistics; the firing semantics are recorded behavior only.
Emulator: GetWorkflowRun stays Status 'RUNNING' until the wait expires. In the AND case the statistics show SucceededActions 2 with RunningActions 1 — the join job run is created but never finishes; in the failure case FailedActions 1 / SucceededActions 1 / RunningActions 2 and the run never settles.
Why: any client that waits for a Glue workflow to finish (or that branches on the AND-join having run) blocks indefinitely; both the positive join and the withheld-join negative case are unobservable.
Fix: the glue workflow/trigger engine — evaluate conditional predicates on job-run state transitions and settle the workflow run.
Traces: glue__s3.and-conditional-trigger-starts-its-join-job-after-both-branches-succeed, glue__s3.failed-branch-withholds-the-and-join-while-any-and-failed-triggers-fire.

## Evidence
and-conditional-trigger-starts-its-join-job-after-both-branches-succeed: AssertionError: the workflow run finishing did not happen in time; last read {... 'Status': 'RUNNING', 'Statistics': {'TotalActions': 3, 'FailedActions': 0, 'SucceededActions': 2, 'RunningActions': 1, ...}}.
failed-branch-withholds-the-and-join-while-any-and-failed-triggers-fire: AssertionError: the workflow run finishing did not happen in time; last read {... 'Status': 'RUNNING', 'Statistics': {'TotalActions': 4, 'FailedActions': 1, 'SucceededActions': 1, 'RunningActions': 2, ...}}.

## Steps to Reproduce
1. Create a Glue workflow with an ON_DEMAND trigger starting two jobs and a CONDITIONAL trigger whose AND predicate requires both to be SUCCEEDED before starting a join job.
2. StartWorkflowRun and poll GetWorkflowRun; the run stays RUNNING with the join action never completing.
3. Repeat with one branch failing and an ANY/failed trigger attached; the run still never settles.
