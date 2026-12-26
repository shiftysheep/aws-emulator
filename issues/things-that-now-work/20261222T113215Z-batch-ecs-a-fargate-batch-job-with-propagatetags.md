Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__ecs.batch-propagate-tags-copies-definition-and-job-tags-to-ecs-task-job-tag-wins
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f77849ea209804cc5b2a37ef2dfa353a8fa1b725

# batch__ecs: a Fargate Batch job with propagateTags never reaches a terminal state, so the definition-tag/job-tag precedence on the backing ECS task is never observable

> _Note: this issue was identified against the code base at commit `f77849ea209804cc5b2a37ef2dfa353a8fa1b725`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: the Batch -> ECS tag-propagation scenario reaches no verdict — the MANAGED/FARGATE compute-environment -> queue -> job sequence never settles, so the tags that Batch is supposed to copy onto the backing ECS task are never readable.
  AWS: recorded behavior only for the settling timings (the check allows 300s for the compute environment to reach VALID, 300s for the job queue to reach VALID, and 900s for the job to reach a terminal status). The contract is that a MANAGED/FARGATE compute environment provisions a backing ECS cluster and goes VALID, a job queue associated with it goes VALID, and a job submitted with propagateTags runs to a terminal status on an ECS task whose tags are the union of the job-definition tags and the job's own tags, with the JOB's tag value winning any key present in both.
  Emulator: the check is killed at the harness's 60s budget — "the check timed out: its process outlived its 60s budget and was killed" — while still polling one of those waits. Nothing downstream is graded: neither the propagated tag set on the ECS task nor the job-tag-wins precedence on a shared key is ever observed.
  Why: a client that submits a Batch job with propagateTags and then reads the backing ECS task's tags (the documented way to carry cost-allocation tags from Batch into ECS) never gets a terminal job, so it cannot read the task, cannot verify the tags, and cannot distinguish a still-running job from one that will never run.
  Fix: the Batch job lifecycle over a MANAGED/FARGATE compute environment — the compute-environment/queue status transition to VALID and the job's advance to a terminal status — plus the tag-propagation step that writes the merged definition+job tag set (job tag winning a shared key) onto the ECS task it creates.
  Note: the other two failing batch__ecs checks in this run are owned by open issue 20261217T054511Z-batch-ecs-a-batch-managed-compute-environment-registers.md, which covers a MANAGED EC2 compute environment registering no ECS container instance; that issue does not carry this check's replay key and this scenario is FARGATE, so it is filed separately. Open issue 20261217T054511Z-batch-6-causes-canceljob-stops-a-running-job.md is also adjacent but does not cover propagateTags.
  Traces: failing check batch__ecs.batch-propagate-tags-copies-definition-and-job-tags-to-ecs-task-job-tag-wins.

## Evidence
Behavioral suite, service heading '### batch__ecs':

[mismatch] batch__ecs.batch-propagate-tags-copies-definition-and-job-tags-to-ecs-task-job-tag-wins
  Error: the check timed out: its process outlived its 60s budget and was killed
  Check budgets: _CE_VALID_S = 300 (a MANAGED/FARGATE CE provisions a backing ECS cluster), _JQ_VALID_S = 300 (queue VALID follows CE association), _JOB_TERMINAL_S = 900 (one attempt, Fargate cold start + public.ecr.aws image pull + run).
  Expected (AWS): CE reaches VALID, queue reaches VALID, the submitted job reaches a terminal status, and the ECS task behind it carries the job-definition tags merged with the job's own tags, with the job's value winning any key present in both.
  Actual (emulator): the sequence never settles inside the budget; the process is killed and no tag set on the backing ECS task is ever read, so neither the propagation nor the job-tag-wins precedence is graded.

## Steps to Reproduce
1. Create an IAM execution role trusted by ecs-tasks.amazonaws.com with AmazonECSTaskExecutionRolePolicy attached.
2. CreateComputeEnvironment type=MANAGED, computeResources.type=FARGATE; poll DescribeComputeEnvironments until status == VALID (allow 300s).
3. CreateJobQueue associated with that compute environment; poll DescribeJobQueues until status == VALID (allow 300s).
4. RegisterJobDefinition (Fargate container, public.ecr.aws image) carrying definition-level tags, including one key also used by the job.
5. SubmitJob with propagateTags=true and job-level tags, one of them reusing a definition tag key with a different value.
6. Poll DescribeJobs until the job reaches a terminal status (allow 900s), then read the backing ECS task's tags via ecs:ListTagsForResource / DescribeTasks(include=['TAGS']).
7. Expect the union of definition and job tags with the job's value for the shared key. In the emulator the run never gets that far — the check is killed at the 60s harness budget.
