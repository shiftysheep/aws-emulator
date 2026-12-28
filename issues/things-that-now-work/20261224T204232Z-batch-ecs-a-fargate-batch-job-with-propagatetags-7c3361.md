Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__ecs.batch-propagate-tags-copies-definition-and-job-tags-to-ecs-task-job-tag-wins
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# batch__ecs: a Fargate Batch job with propagateTags never reaches a terminal state, so the definition-tag vs job-tag precedence on the backing ECS task is never observable

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch job submitted with propagateTags never settles, so the tags it is supposed to copy onto its backing ECS task can never be read back.

AWS: recorded behavior only for the tag-precedence rule (the Smithy model types Batch SubmitJob.propagateTags as a boolean and ECS RunTask.propagateTags as the PropagateTags enum, but neither states the merge order). Against real AWS the submitted job leaves RUNNABLE/STARTING, reaches RUNNING and then a terminal state (SUCCEEDED/FAILED) within the check's budget, DescribeJobs reports that terminal status, and the ECS task Batch created on its behalf carries the union of the job-definition tags and the job tags, with the job tag winning any key present in both.

Emulator: the check never reaches any of its assertions — it polls for the job's terminal state and its process is killed at the 60s suite budget ("the check timed out: its process outlived its 60s budget and was killed"). The job is accepted but its state machine does not advance to a terminal state, so neither the terminal status nor the backing ECS task's tag set is ever produced. No error code or non-2xx is involved: the refusal is a non-convergence, not a rejection.

Why: a client that submits a Batch job and waits on DescribeJobs for SUCCEEDED/FAILED waits forever, and any consumer that reads the propagated tags off the backing ECS task (cost allocation, tag-based IAM conditions, resource groups) sees a task that never exists in a settled form.

Fix: the Batch job state machine that drives a submitted job through RUNNABLE -> STARTING -> RUNNING -> terminal and the ECS task it creates on the job's behalf, plus the tag-merge step that composes job-definition tags with job tags when propagateTags is set.

Note: the open issue 20261222T113215Z-batch-ecs-a-fargate-batch-job-with-propagatetags.md describes a similar non-convergence for this surface but does not carry this check's replay key, so this failure is filed rather than assumed covered.

Traces: batch__ecs.batch-propagate-tags-copies-definition-and-job-tags-to-ecs-task-job-tag-wins.

## Evidence
Suite report, ### batch__ecs:
  [mismatch] batch__ecs.batch-propagate-tags-copies-definition-and-job-tags-to-ecs-task-job-tag-wins
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected: the submitted job reaches a terminal status and the ECS task backing it carries the merged tag set with the job tag winning a shared key.
Actual: the job never reaches a terminal status; the check is killed while still polling, so no tag set is ever produced.

## Steps to Reproduce
1. Register a Batch job definition carrying tags and a Fargate compute environment/queue.
2. SubmitJob with propagateTags enabled and a job tag that re-uses one of the definition's tag keys.
3. Poll DescribeJobs for the job's status: it never leaves its pre-terminal state.
4. Because the job never settles, ListTagsForResource / DescribeTasks on the backing ECS task never yields the merged tag set.
