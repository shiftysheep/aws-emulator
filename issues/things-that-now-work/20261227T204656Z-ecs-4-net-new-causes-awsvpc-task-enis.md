Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.awsvpc-tasks-on-t3-micro-stop-at-its-interface-limit ecs.awsvpc-run-task-on-m6id-4xlarge-places-seven-and-refuses-the-eighth-for-eni ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.awsvpc-tasks-on-t3-micro-stop-at-its-interface-limit|run#40|AssertionError|assert task_enis < attached and len(attached) == limit + 1, (
Issue-Key: ecs.awsvpc-run-task-on-m6id-4xlarge-places-seven-and-refuses-the-eighth-for-eni|_wait_for#38|Timeout|time.sleep(pause)
Issue-Key: ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels|_await_stop#17|Timeout|raise AssertionError(
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 15691492992fabcf7254e48c5d19c5176c92d562

# ecs: 4 net-new causes — awsvpc task ENIs are never attached to the container instance, and three awsvpc/capacity-provider/metadata scenarios reach no verdict

> _Note: this issue was identified against the code base at commit `15691492992fabcf7254e48c5d19c5176c92d562`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
FOUR net-new root causes in the ECS emulator, grounded in 4 failing checks the suite marks neither ALREADY FILED nor OWNED. They are bundled because they all belong to the same service (ecs). Each cause is numbered below with its own failing check id; all four must be closed before this issue is submitted.

Cause 1 of 4: a task with networkMode awsvpc that reaches RUNNING on an EC2 container instance gets no elastic network interface in EC2 — the instance still shows only its primary interface. Failing check id: ecs.awsvpc-tasks-on-t3-micro-stop-at-its-interface-limit.
AWS: Smithy (com-amazonaws-ecs-amazonec2containerservicev20141113) — Attachment.type documents the value ElasticNetworkInterface and Attachment.details documents that, for elastic network interfaces, the details carry the network interface ID, the MAC address, the subnet ID and the private IPv4 address; Attachment.status valid values include ATTACHING/ATTACHED. For an awsvpc task ECS provisions one ENI per task in the task's subnet and attaches it to the container instance that hosts the task, so EC2 DescribeInstances/DescribeNetworkInterfaces for that instance reports the primary interface PLUS one interface per running awsvpc task, and the instance's awsvpc task capacity is bounded by that instance type's interface limit (t3.micro: 2 interfaces, so 1 awsvpc task). The per-ENI identifiers are per-run values; the requirement is the count and the attachment, not any specific interface id.
Emulator: after the single awsvpc task on a t3.micro reaches RUNNING, EC2 reports 1 interface on the instance (the primary only) — the task interface was never created or never attached. The check asserts the instance's attached interfaces equal the primary plus the task interfaces and fails with "EC2 shows 1 interface(s) on the instance; expected the primary plus the 1 task interfaces" (check_ecs_awsvpc_tasks_on_t3_micro_stop_at_its_interface_limit.py line 232).
Why: a client that reads the task's ElasticNetworkInterface attachment and then looks the interface up in EC2 (to attach a security group, find the private IP, or reconcile ENI quota) finds nothing, and the ENI accounting that makes an instance refuse awsvpc tasks past its interface limit does not exist, so placement is unbounded where AWS refuses.
Fix: the ECS task-placement/attachment component for networkMode awsvpc — on placing an awsvpc task on a container instance it must create the ENI in the task's subnet, attach it to the instance so EC2 reports it, and surface it as the task's ElasticNetworkInterface attachment; the same interface accounting is what must bound further placements.
Traces: ecs.awsvpc-tasks-on-t3-micro-stop-at-its-interface-limit.

Cause 2 of 4: the m6id.4xlarge awsvpc placement-limit scenario reaches no verdict — the check is killed at the suite's 60 s cap. Failing check id: ecs.awsvpc-run-task-on-m6id-4xlarge-places-seven-and-refuses-the-eighth-for-eni.
AWS: recorded behavior only (the model carries no instance-type capacity table). An m6id.4xlarge offers 8 interfaces, so without a trunk interface it hosts at most 7 awsvpc tasks; the 8th RunTask is answered 200 with an entry in failures whose reason names the ENI resource and whose detail is "Instance network interface limit exceeded." (Smithy: Failure{arn, reason, detail}; RunTask reports unplaceable tasks in failures rather than as an error).
Emulator: the scenario never gets far enough for that assertion — the check process outlives its 60 s budget and is killed, so no RunTask verdict is produced at all. The open issue 20261217T071158Z-ecs-6-net-new-causes-awsvpc-placement-ignores.md covers the sibling instance types (m5ad/m5d/m6g/m6gd/m6i/m6a) but does not carry this check's replay key, and the suite marks this check neither OWNED nor ALREADY FILED; a fixer should check whether the same placement path explains it.
Why: the whole awsvpc capacity contract for this instance family is unobservable — an orchestrator sees neither the 7 placements nor the ENI refusal.
Fix: the ECS placement engine's per-instance awsvpc interface accounting, and whatever step in registering/placing on an m6id.4xlarge does not settle (the check waits on container-instance registration and task state transitions).
Traces: ecs.awsvpc-run-task-on-m6id-4xlarge-places-seven-and-refuses-the-eighth-for-eni.

Cause 3 of 4: a CloudFormation-created ASG-backed capacity provider never becomes usable for RunTask within the scenario's budget — the check is killed at the 60 s cap. Failing check id: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
AWS: recorded behavior only. A stack carrying an AWS::ECS::CapacityProvider over an Auto Scaling group plus AWS::ECS::ClusterCapacityProviderAssociations yields a cluster whose ASG instance registers as an ACTIVE container instance (ListContainerInstances/DescribeContainerInstances), and RunTask with capacityProviderStrategy=[{capacityProvider:<name>, weight:1}] is answered with no failures and a task that reaches a placed state on that instance.
Emulator: the check reaches no verdict — its process outlives the 60 s budget and is killed, so neither the ACTIVE container instance nor the capacity-provider RunTask placement is ever observed. Related open issue 20261108T150857Z-ecs-2-net-new-causes-updatecapacityprovider-is-a.md touches capacity providers but does not carry this check's replay key.
Why: capacity providers are the documented way to run EC2-backed tasks from IaC; if the ASG instance never registers or the strategy never places, every such deployment stalls with no error to act on.
Fix: the ECS capacity-provider/ASG container-instance registration path and RunTask's capacityProviderStrategy placement.
Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Cause 4 of 4: the task metadata endpoint's Labels contract reaches no verdict — the check is killed at the 60 s cap. Failing check id: ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels.
AWS: recorded behavior only. A container started from a task definition with dockerLabels gets ECS_CONTAINER_METADATA_URI_V4 in its environment, and the document that URI serves carries a Labels object holding the container's own dockerLabels beside the agent-authored labels com.amazonaws.ecs.task-definition-family, com.amazonaws.ecs.task-definition-version and com.amazonaws.ecs.container-name (label keys are fixed text; their values come from the task definition and the running task).
Emulator: the scenario produces no exit code at all — the check is killed at 60 s, so the metadata document is never read. Related open issues 20261105T143800Z-ecs-2-net-new-causes-containers-never-execute.md and 20261217T071158Z-ecs-10-net-new-causes-container-runtime-options.md describe neighbouring container-runtime surfaces but neither carries this check's replay key.
Why: anything in a task that reads its own metadata document (sidecar configuration, label-driven routing, log enrichment) cannot be exercised.
Fix: the ECS task-execution path that runs the container and the container-metadata-endpoint document builder (the Labels member).
Traces: ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator (935/1109 passed, 84.3%; bootstrap_signal false). Service heading ecs: 574/636 (90%), 61 failed — of which these 4 are the only ones the report marks neither ALREADY FILED nor OWNED.

Cause 1 — #### [mismatch] ecs.awsvpc-tasks-on-t3-micro-stop-at-its-interface-limit
  File "check_ecs_awsvpc_tasks_on_t3_micro_stop_at_its_interface_limit.py", line 232, in run
    assert task_enis < attached and len(attached) == limit + 1, (
  AssertionError: EC2 shows 1 interface(s) on the instance; expected the primary plus the 1 task interfaces
  Expected (AWS): the container instance hosting one RUNNING awsvpc task has 2 attached interfaces (primary + 1 task ENI), and the task's attachments include an ElasticNetworkInterface entry whose details name that interface id, its MAC, subnet id and private IPv4.
  Actual (emulator): 1 attached interface (primary only); no task ENI in EC2. Interface ids/MACs/IPs are per-run values and are not part of the requirement — the count and the attachment are.

Cause 2 — #### [mismatch] ecs.awsvpc-run-task-on-m6id-4xlarge-places-seven-and-refuses-the-eighth-for-eni
  Error: Check timed out after 60.0s
  Expected (AWS): 7 awsvpc tasks placed on one m6id.4xlarge, the 8th returned in RunTask's failures with the ENI reason and detail "Instance network interface limit exceeded." (fixed text).
  Actual (emulator): no verdict — the check process was killed at its 60 s budget.

Cause 3 — #### [mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (AWS): after the stack settles, DescribeContainerInstances shows an ACTIVE container instance from the ASG and RunTask(capacityProviderStrategy=[{capacityProvider, weight:1}]) returns no failures and a placed task.
  Actual (emulator): no verdict — killed at the 60 s cap before any of it was observed.

Cause 4 — #### [mismatch] ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels
  Error: Check timed out after 60.0s
  Expected (AWS): the container exits 0 after finding org.example.tier/org.example.build plus com.amazonaws.ecs.task-definition-family, com.amazonaws.ecs.task-definition-version and com.amazonaws.ecs.container-name in the Labels object served by $ECS_CONTAINER_METADATA_URI_V4 (the family/version/container-name VALUES come from the task definition and task; the label KEYS are fixed).
  Actual (emulator): no exit code at all — killed at the 60 s cap.

Smithy consulted: ecs Attachment (type values incl. ElasticNetworkInterface; details documented for elastic network interfaces), Failure{arn, reason, detail} and its API-failure-reasons doc link. The model states no instance-type interface limits and no message text, so those are recorded behavior only.

## Steps to Reproduce
Cause 1: register an ECS cluster, launch one t3.micro from the ECS-optimized AMI with the agent role, wait for the container instance to register ACTIVE; RegisterTaskDefinition with networkMode=awsvpc; RunTask count=1 with awsvpcConfiguration naming the instance's subnet; wait for lastStatus RUNNING; then ec2 DescribeNetworkInterfaces/DescribeInstances for that instance — expect 2 attached interfaces (primary + the task ENI) and the ENI id to match the task's ElasticNetworkInterface attachment detail; observed 1.
Cause 2: same setup on an m6id.4xlarge; RunTask an awsvpc task 7 times (all placed), then an 8th — expect a RunTask failures entry with the ENI reason and detail "Instance network interface limit exceeded."; observed: the scenario never reaches that call inside the 60 s cap.
Cause 3: CreateStack with AWS::ECS::CapacityProvider (ASG-backed) + AWS::ECS::ClusterCapacityProviderAssociations for a new cluster; wait CREATE_COMPLETE; poll DescribeContainerInstances for an ACTIVE instance; RegisterTaskDefinition(networkMode=bridge); RunTask(capacityProviderStrategy=[{capacityProvider, weight:1}]) — expect no failures and a placed task; observed: no verdict within 60 s.
Cause 4: RegisterTaskDefinition with dockerLabels {org.example.tier: backend, org.example.build: b-7f3a} and a command that curls $ECS_CONTAINER_METADATA_URI_V4 and greps the Labels object; RunTask and read the container's exit code — expect 0; observed: no exit code within 60 s.
Re-replay the four check ids in trace_ids to confirm the fix.

## Resolution

Cause 4 — FIXED. `ContainerDefinition$dockerLabels` is "a key/value map of labels to add to the
container" which "maps to `Labels` in the docker container create command", so the labels a
definition declares are labels OF the container Amazon ECS creates from it. The task metadata
endpoint reported only the labels the agent authors itself, so a declared label reached no
container; it now reports a container's declared labels beside the agent's own, in the
container's own document and in that container's entry of its task's document, and still reports
no label of a sibling container. Pinned by
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/task_metadata_docker_labels.rs`.

Causes 1 and 2 — already resolved in the code base this issue was re-read against: the checks
`ecs.awsvpc-tasks-on-t3-micro-stop-at-its-interface-limit` and
`ecs.awsvpc-run-task-on-m6id-4xlarge-places-seven-and-refuses-the-eighth-for-eni` both pass on
replay, so the awsvpc task interface is created in the task's subnet, attached to the container
instance Amazon EC2 reports it on, and bounds further placements.

Cause 3 — NOT A DEFECT OF THIS CODE BASE, for the same reason recorded on
`20261220T043316Z-ecs-2-net-new-causes-a-cfn-asg.md`: nothing is graded for
`ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task`, and the whole deploy →
container-instance registration → `RunTask(capacityProviderStrategy=…)` path it describes is
served and exercised end to end by
`core/router/tests/all/ecs_capacity_provider_stack_is_usable_for_run_task.rs` (11.8 s),
`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/ecs_capacity_provider_stack_registers_its_container_instance.rs`
(ten estates, 25 s) and
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/asg_backed_provider_capacity_runs_a_task.rs`.
The trace `ecs.e2e-daemon-instance-join-schedules-task-consequence` ends the same way, with its
own path pinned by
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/launched_host_join_schedules_its_daemon_task.rs`.
