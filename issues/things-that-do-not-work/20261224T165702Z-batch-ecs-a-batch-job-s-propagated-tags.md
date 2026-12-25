Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__ecs.batch-propagate-tags-copies-definition-and-job-tags-to-ecs-task-job-tag-wins
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: e64faf43ad29f361fe52acbaefedcf3d5c3b4045

# batch__ecs: a Batch job's propagated tags never become observable on the backing ECS task

> _Note: this issue was identified against the code base at commit `e64faf43ad29f361fe52acbaefedcf3d5c3b4045`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch job definition with propagateTags does not get its definition tags and job tags onto the ECS task it launches, and the chain never settles at all.
AWS: for a job definition with propagateTags enabled, Batch copies the job definition's tags and the SubmitJob tags onto the ECS task it creates, and for a key set on both sides the JOB's value wins; DescribeTasks with include=['TAGS'] on the compute environment's cluster shows all three keys with those values, while an otherwise identical twin definition without propagateTags produces a task carrying none of them. The propagated tags survive the task stopping (DescribeTasks still serves the stopped task inside ECS's retention window). (recorded behavior only for the precedence rule; AWS Batch RegisterJobDefinition.propagateTags.)
Emulator: the check is killed at its 60 s process budget — "the check timed out: its process outlived its 60s budget and was killed" — so neither leg is graded. Hypothesis: the Batch -> ECS chain the check waits on (a MANAGED/FARGATE compute environment reaching VALID with a backing ECS cluster, the queue reaching VALID, then each submitted job reporting an ECS taskArn) never converges in the emulator, so the tag assertions on DescribeTasks are unreachable. The two other batch__ecs checks in this run fail on ECS-side memory accounting (owned by 20261223T085259Z-batch-ecs-2-net-new-causes-a-container.md); this one never reaches any graded assertion.
Why: a client that labels Batch workloads for cost allocation or ownership and then reads those tags off the ECS tasks (or filters tasks by tag) sees nothing, and cannot distinguish "not propagated" from "not launched" — the call simply never settles instead of answering.
Fix: the Batch job -> ECS task creation path (compute environment / job queue settling to VALID and the submitted job's ECS task attachment) and the tag propagation it performs, including the job-over-definition precedence and tag persistence on the stopped task.
Traces: batch__ecs.batch-propagate-tags-copies-definition-and-job-tags-to-ecs-task-job-tag-wins.

## Evidence
Expected: DescribeTasks(cluster=<CE cluster>, tasks=[propagating, twin], include=['TAGS']) resolving both tasks with no failures; the propagating leg's task carrying the definition-only key with the definition's value, the job-only key with the job's value and the shared key with the JOB's value; the twin's task carrying none of those keys; both jobs SUCCEEDED with container exitCode 0; and the shared key still present after the task stops. Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — no assertion in the check was reached.

## Steps to Reproduce
1. Create a MANAGED/FARGATE Batch compute environment and job queue and wait for VALID. 2. RegisterJobDefinition A with tags and propagateTags enabled, and a twin definition B identical except propagateTags unset. 3. SubmitJob against both with job tags that include one key also set on the definition. 4. Wait for each job to report its ECS taskArn and call DescribeTasks(include=['TAGS']) on the compute environment's cluster — the chain never reaches a readable ECS task within the budget.
