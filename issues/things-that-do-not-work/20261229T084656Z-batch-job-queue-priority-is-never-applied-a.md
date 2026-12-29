Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.job-queue-priority-scheduling-order-enforced
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.job-queue-priority-scheduling-order-enforced|run#18|AssertionError|assert winner["b"] is False, "the low-priority queue's job should still be waiting when the high-priority job advances"
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 3bb4668bdb4e2ee11dcc59a008412bf742288be9

# batch: job-queue priority is never applied — a maxvCpus=1 Fargate compute environment places both the low-priority and high-priority queue's jobs at once

> _Note: this issue was identified against the code base at commit `3bb4668bdb4e2ee11dcc59a008412bf742288be9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: the Batch scheduler does not serialise placement against a compute environment's maxvCpus, so the relative priority of two job queues sharing that environment is never observable. Failing check: batch.job-queue-priority-scheduling-order-enforced.

AWS: Smithy — CreateJobQueue.priority: "Job queues with a higher priority (or a higher integer value for the priority parameter) are evaluated first when associated with the same compute environment. Priority is determined in descending order. For example, a job queue with a priority value of 10 is given scheduling preference over a job queue with a priority value of 1." Smithy — ComputeResource.maxvCpus: "The maximum number of vCPUs that a compute environment can support" (for FARGATE there is no BEST_FIT/On-Demand overshoot allowance, so the cap is hard). With one 1-vCPU slot occupied by a running job, two equally eligible 1-vCPU jobs — one on the priority=1 queue submitted first, one on the priority=100 queue submitted second — must both sit in RUNNABLE; when the slot frees, the job on the higher-priority queue is the one that leaves RUNNABLE, and the lower-priority queue's job stays RUNNABLE until capacity frees again. Both then reach SUCCEEDED as capacity cycles.

Emulator: once the filler job left the single slot, BOTH waiting jobs left RUNNABLE in the same observation. The check's first assertion (the high-priority job advanced) held, but the second failed: `AssertionError: the low-priority queue's job should still be waiting when the high-priority job advances` — i.e. the emulator released the priority=1 queue's job at the same instant as the priority=100 queue's job, dispatching 2 vCPUs of work into a maxvCpus=1 FARGATE environment. Placement is effectively unbounded, so queue priority is inert: nothing is ever withheld for a higher-priority queue to win.

Why: a client that models capacity-constrained scheduling — fan-in from a bulk/low-priority queue plus an expedited/high-priority queue onto one compute environment — gets the opposite of AWS's contract. Against the emulator, work submitted to the low-priority queue is never deferred, so the expedited queue buys nothing, maxvCpus does not bound concurrency, and any test asserting that a job is held in RUNNABLE behind capacity (backpressure, cost ceilings, ordered drain) passes against AWS and is meaningless here. DescribeJobs status sequences observed from the emulator cannot be used to validate a scheduler.

Fix: the Batch job scheduler/placement component — the state that tracks a compute environment's committed vCPUs against its computeResources.maxvCpus, and the queue-selection step that must order candidate queues by descending `priority` before admitting a job from the next queue. Placement must consume capacity when a job enters STARTING/RUNNING and release it on terminal status, and must admit at most floor(maxvCpus / job vCPUs) concurrent jobs across ALL queues attached to that environment, evaluating queues in descending priority order (ties by submission order).

Related but NOT the same, and not covering this check: the open batch__logs maxvCpus issues (e.g. 20261225T171538Z-batch-logs-a-maxvcpus-1-fargate-compute-environment-a04530.md) describe the single-queue serialisation scenario reaching no verdict at all; this check DOES reach a verdict and the verdict shows two queues of different priority treated identically.

Traces: batch.job-queue-priority-scheduling-order-enforced.

## Evidence
Expected (AWS): with CE maxvCpus=1 (FARGATE) and one 1-vCPU job RUNNING, job B (queue priority=1, submitted first) and job C (queue priority=100, submitted second) are both RUNNABLE; when the filler job SUCCEEDs, the next DescribeJobs snapshot shows C out of RUNNABLE and B still RUNNABLE; B advances only after C's slot frees; both end SUCCEEDED.

Actual (emulator): the snapshot in which C leaves RUNNABLE also shows B out of RUNNABLE — {'b': True, 'c': True}. Replay failure:
  File "check_batch_job_queue_priority_scheduling_order_enforced.py", line 73, in run
    assert winner["b"] is False, "the low-priority queue's job should still be waiting when the high-priority job advances"
  AssertionError: the low-priority queue's job should still be waiting when the high-priority job advances

No HTTP status or error code diverges here — every call succeeds; the divergence is in the placement decisions DescribeJobs reports.

## Steps to Reproduce
1. Create a VPC with one public subnet and a security group.
2. CreateComputeEnvironment: type=MANAGED, computeResources.type=FARGATE, maxvCpus=1, the subnet and SG above; wait for VALID.
3. CreateJobQueue 'low' with priority=1 and CreateJobQueue 'high' with priority=100, both with computeEnvironmentOrder [{order:1, computeEnvironment: <that CE>}]; wait for VALID.
4. RegisterJobDefinition twice (FARGATE, resourceRequirements VCPU=1, MEMORY=2048): a filler with command ["sleep","30"] and a probe with command ["echo","probe"].
5. SubmitJob the filler to the 'low' queue; poll DescribeJobs until it is RUNNING (the single slot is now full).
6. SubmitJob probe job B to the 'low' queue, then probe job C to the 'high' queue; poll until both are RUNNABLE.
7. Poll DescribeJobs until the filler is SUCCEEDED, then poll both B and C until either leaves RUNNABLE.
Observe: the emulator reports BOTH B and C out of RUNNABLE in the same snapshot. AWS reports only C out of RUNNABLE, with B still RUNNABLE.
