Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__ecs.batch-ecs-reserved-memory-setting-removes-its-mib-from-registered-memory batch__ecs.batch-job-not-placed-while-running-job-holds-instance-memory
Issue-Key: batch__ecs.batch-ecs-reserved-memory-setting-removes-its-mib-from-registered-memory|run#35|AssertionError|assert job["status"] == "SUCCEEDED" and exit_code == 0, (
Issue-Key: batch__ecs.batch-job-not-placed-while-running-job-holds-instance-memory|_wait_for#33|AssertionError|raise AssertionError(f"{what} did not happen within {limit:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 0b816a176df30b6c3a6f0c4d2d329beb428a65da

# batch__ecs: 2 net-new causes — a container instance registers nominal instance-type memory instead of kernel MemTotal less ECS_RESERVED_MEMORY, and a RUNNING job's task is never accounted on the instance (runningTasksCount 0, remainingResources undiminished)

> _Note: this issue was identified against the code base at commit `0b816a176df30b6c3a6f0c4d2d329beb428a65da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeContainerInstances

## Description
Two net-new root causes under the `### batch__ecs` heading of this replay. Both failing checks under that heading carried neither an ALREADY FILED nor an OWNED by marker, so the replay placed neither on an existing issue.

Cause 1 of 2: the memory an EC2 compute resource registers with ECS is not derived from the host kernel's MemTotal less the agent's ECS_RESERVED_MEMORY — it is the instance type's nominal memory less that reserve, and the container's own /proc/meminfo does not agree with it, so the documented reserved-memory relation is not reproducible from inside a job.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models ContainerInstance.registeredResources as "the amount of each resource that was available on the container instance when the container agent registered it with Amazon ECS" and remainingResources as the part "that wasn't already allocated to tasks"; both are Resources lists whose MEMORY entry is an INTEGER in MiB. The reserve rule itself is documented, not modelled (https://docs.aws.amazon.com/batch/latest/userguide/ecs-reserved-memory.html, https://docs.aws.amazon.com/batch/latest/userguide/memory-management.html): the agent registers MEMORY equal to the instance kernel's MemTotal in MiB minus ECS_RESERVED_MEMORY. The important part of that rule is that the base is the KERNEL's MemTotal, which is strictly less than the instance type's advertised memory (an instance advertised with 4 GiB does not have 4096 MiB of MemTotal — the kernel, firmware reservations and the hypervisor take a slice), and that a job running on that instance reading /proc/meminfo sees exactly that same MemTotal. Recorded behavior: with ECS_RESERVED_MEMORY set in /etc/ecs/ecs.config via launch-template user data, the registered MEMORY equals (MemTotal MiB read in a container on that instance) - reserve, so a probe container that computes `MemTotal/1024 - reserve - registeredMiB` exits 0.
Emulator: the probe job ends FAILED with container exitCode 1 and statusReason 'Essential container in task exited'. The probe only ever exits 0 (equal), or 100+difference clamped into 1..255 — exit code 1 is its clamp for a difference of -99 MiB or worse, i.e. the MemTotal the container reads is at least 99 MiB BELOW what the registration implies. The registered MEMORY read back for the c5.large resource in this run is exactly nominal-minus-reserve (4096 - 288 = 3808), and the companion check shows the same instance type registering exactly 4096 MiB when no reserve is configured. So the emulator computes registration from the instance type's advertised memory, not from any kernel MemTotal, and the /proc/meminfo a container on it sees is unrelated to that figure. Hypothesis: container-instance registration uses a static instance-type memory table and the container runtime passes the sandbox's own /proc/meminfo through.
Why:      ECS_RESERVED_MEMORY is the documented knob for leaving headroom for the agent and the OS on a Batch compute resource; a client sizing job memory against DescribeContainerInstances.registeredResources gets a number the instance cannot actually back, so a job that fits on paper is OOM-killed on a real instance, and the inverse — capacity the emulator claims is absent — hides placement bugs. Any job that reads /proc/meminfo to size itself (the documented pattern for JVM/worker sizing) computes from a total that has no relation to what ECS scheduled against.
Fix:      the container-instance registration path in the ecs service (the RegisterContainerInstance handler and whatever computes a host's MEMORY resource) must base registered MEMORY on the host's reported kernel MemTotal in MiB minus the agent's configured ECS_RESERVED_MEMORY, and the task container runtime must present that same MemTotal to a container running on that instance.
Traces:   batch__ecs.batch-ecs-reserved-memory-setting-removes-its-mib-from-registered-memory.

Cause 2 of 2: a Batch job that DescribeJobs reports as RUNNING has no accounted task on its container instance — DescribeContainerInstances keeps runningTasksCount at 0 and keeps remainingResources.MEMORY at the full registered amount, so a running job reserves nothing and the memory-based placement hold it is supposed to create never exists.
AWS:      Smithy models ContainerInstance.runningTasksCount as "the number of tasks on the container instance that have a desired status (desiredStatus) of RUNNING" and remainingResources as the resources "not already allocated to tasks"; DescribeContainerInstances returns both. Recorded behavior (https://docs.aws.amazon.com/batch/latest/userguide/viewing-memory.html): once a submitted job reaches RUNNING, the instance it was placed on reports runningTasksCount 1 and remainingResources.MEMORY equal to registeredMEMORY minus the job's MEMORY resourceRequirement; a second job asking for one MiB more than what remains stays in a pre-RUNNING state (SUBMITTED/PENDING/RUNNABLE/STARTING) for as long as the holder runs, and runs on that same instance only after the holder is terminated, after which remainingResources.MEMORY returns to the registered amount.
Emulator: Batch does move the first job to RUNNING, but the backing ECS container instance never reflects it: the last read before the check gave up is runningTasksCount 0, pendingTasksCount 0 and remainingResources MEMORY 4096 — identical to registeredResources MEMORY 4096 — so no task is counted and no memory is held. AssertionError: "the running job's task on the instance did not happen within 13s". Everything downstream (the remaining-memory arithmetic, the blocked job's hold at RUNNABLE, the release after terminate, the placement of the larger job on the same instance) is therefore never graded.
Why:      ECS resource accounting is what makes placement decisions observable. A client that reads remainingResources to decide whether more work fits sees an instance that is permanently empty, so it over-commits; and because the emulator reports a RUNNING job with no task on any instance, a client cannot correlate a Batch job with the ECS task and container instance that AWS documents it runs on.
Fix:      the ECS task-placement/state path in the ecs service that binds a started task to a container instance and the DescribeContainerInstances read model that derives runningTasksCount/pendingTasksCount and subtracts each placed task's CPU and MEMORY reservations from remainingResources; the Batch job -> ECS task linkage must put the task on the compute environment's container instance rather than leaving the instance idle.
Traces:   batch__ecs.batch-job-not-placed-while-running-job-holds-instance-memory.

Related OPEN issues that do NOT carry these checks' replay keys and therefore do not cover them: 20261222T113215Z-batch-ecs-a-fargate-batch-job-with-propagatetags.md (FARGATE propagateTags, a different scenario), 20261217T054511Z-batch-ecs-3-causes-a-managed-ec2-compute.md and 20261217T054511Z-batch-6-causes-canceljob-stops-a-running-job.md (a MANAGED EC2 compute environment launching no instance at all — here the instance does register and goes ACTIVE with agentConnected true).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 900/1109 passed (81.2%), 147 mismatched, 62 errored, 0 skipped, bootstrap_signal false. Heading `### batch__ecs`: 1/3 (33%), 2 failed — both clustered here, neither marked ALREADY FILED or OWNED by.

Cause 1:
[mismatch] batch__ecs.batch-ecs-reserved-memory-setting-removes-its-mib-from-registered-memory
  Setup that passes: launch template with user data appending `ECS_RESERVED_MEMORY=288` to /etc/ecs/ecs.config; MANAGED/EC2 compute environment over c5.large reaches VALID; job queue reaches VALID; exactly one ACTIVE, agentConnected container instance appears; registeredResources MEMORY == remainingResources MEMORY == 3808 MiB (= 4096 nominal - 288).
  Probe (run as the job's command): `t=0; while read k v u; do [ "$k" = MemTotal: ] && t=$v; done < /proc/meminfo; d=$(( t/1024 - 288 - 3808 )); [ $d -eq 0 ] && exit 0; c=$(( d + 100 )); [ $c -lt 1 ] && c=1; [ $c -gt 255 ] && c=255; exit $c`
  expected (AWS): job status SUCCEEDED, container exitCode 0 — i.e. MemTotal(MiB) - 288 == the registered MiB.
  actual (emulator): job status FAILED, container exitCode 1, statusReason 'Essential container in task exited'. Exit 1 is the probe's low clamp, so the container's MemTotal is >= 99 MiB below (registered + reserve).
  AssertionError: MemTotal MiB less the 288 MiB reserve did not equal the registered 3808 MiB: job 'FAILED', exit code 1 (100 + MiB difference), reason 'Essential container in task exited'

Cause 2:
[mismatch] batch__ecs.batch-job-not-placed-while-running-job-holds-instance-memory
  Setup that passes: MANAGED/EC2 compute environment over c5.large VALID; queue VALID; one ACTIVE agentConnected container instance with registeredResources MEMORY 4096 == remainingResources MEMORY 4096; a job with resourceRequirements MEMORY=512 submitted and observed reaching status RUNNING.
  expected (AWS): DescribeContainerInstances then reports runningTasksCount == 1 and remainingResources MEMORY == 4096 - 512.
  actual (emulator): the instance read back is {'runningTasksCount': 0, 'pendingTasksCount': 0, 'status': 'ACTIVE', 'agentConnected': True, 'remainingResources': [... {'name': 'MEMORY', 'integerValue': 4096} ...], 'registeredResources': [... {'name': 'MEMORY', 'integerValue': 4096} ...]} — unchanged from idle.
  AssertionError: the running job's task on the instance did not happen within 13s; last read [{'containerInstanceArn': 'arn:aws:ecs:us-west-2:...:container-instance/AWSBatch-.../000...01', 'runningTasksCount': 0, 'pendingTasksCount': 0, ...}]
  Smithy: ContainerInstance.runningTasksCount (Integer, default 0) = "The number of tasks on the container instance that have a desired status (desiredStatus) of RUNNING"; ContainerInstance.remainingResources = resources "that wasn't already allocated to tasks and is therefore available for new tasks".

## Steps to Reproduce
Boot the emulator from this checkout.

Cause 1:
1. Create a security group in the default VPC and an instance profile whose role allows the ECS agent actions (ecs:RegisterContainerInstance, ecs:Poll, ecs:Submit*, ...).
2. ec2 CreateLaunchTemplate whose LaunchTemplateData.UserData is MIME multipart user data appending `ECS_RESERVED_MEMORY=288` to /etc/ecs/ecs.config.
3. batch CreateComputeEnvironment type=MANAGED, computeResources {type: EC2, instanceTypes: ['c5.large'], min/desired/maxvCpus 2, instanceRole: <profile arn>, launchTemplate: <that template>}; poll DescribeComputeEnvironments to VALID; CreateJobQueue over it and poll to VALID.
4. ecs ListContainerInstances/DescribeContainerInstances on the compute environment's ecsClusterArn until one ACTIVE agentConnected instance exists; read registeredResources MEMORY (observed 3808 = 4096 - 288).
5. RegisterJobDefinition (container, MEMORY 128, VCPU 1) whose command is the /proc/meminfo probe above with reserve=288 and registered=<step 4>; SubmitJob and poll DescribeJobs to a terminal status.
6. Expect SUCCEEDED/exitCode 0. Observed FAILED/exitCode 1 — the container's MemTotal is not the host kernel total the registration claims to be derived from.
7. Re-replay batch__ecs.batch-ecs-reserved-memory-setting-removes-its-mib-from-registered-memory.

Cause 2:
1. Same compute environment/queue over c5.large (no launch template needed); wait for one ACTIVE agentConnected container instance and read registeredResources MEMORY (observed 4096).
2. RegisterJobDefinition (container, VCPU 1, MEMORY 128, json-file log driver).
3. SubmitJob with containerOverrides {command: ['/bin/sh','-c','sleep 900'], resourceRequirements: [VCPU 1, MEMORY 512]}; poll DescribeJobs until status == RUNNING.
4. DescribeContainerInstances on the cluster — expect runningTasksCount 1 and remainingResources MEMORY == registered-512; observed runningTasksCount 0 and remainingResources MEMORY == registered.
5. (Unreachable today) SubmitJob asking for registered-512+1 MiB and confirm it stays pre-RUNNING while the holder runs, then TerminateJob the holder and confirm the larger job SUCCEEDS on the same containerInstanceArn and remaining memory returns to the registered amount.
6. Re-replay batch__ecs.batch-job-not-placed-while-running-job-holds-instance-memory.
