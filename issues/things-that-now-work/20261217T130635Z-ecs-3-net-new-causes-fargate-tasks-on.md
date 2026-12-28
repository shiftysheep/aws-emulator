Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.fargate-added-capability-other-than-sys-ptrace-rejected ecs.init-process-enabled-container-command-is-not-pid-one ecs.awsvpc-task-beyond-m5a-4xlarge-eni-capacity-rejected ecs.awsvpc-task-beyond-m5ad-large-eni-capacity-rejected ecs.awsvpc-task-beyond-m6idn-2xlarge-eni-capacity-rejected ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.fargate-added-capability-other-than-sys-ptrace-rejected|_until#14|Timeout|time.sleep(pause_s)
Issue-Key: ecs.init-process-enabled-container-command-is-not-pid-one|_until#16|Timeout|time.sleep(pause_s)
Issue-Key: ecs.awsvpc-task-beyond-m5a-4xlarge-eni-capacity-rejected|_all_running#23|AssertionError|assert not stopped, (
Issue-Key: ecs.awsvpc-task-beyond-m5ad-large-eni-capacity-rejected|_all_running#23|AssertionError|assert not stopped, (
Issue-Key: ecs.awsvpc-task-beyond-m6idn-2xlarge-eni-capacity-rejected|_all_running#23|AssertionError|assert not stopped, (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# ecs: 3 net-new causes — Fargate tasks on a digest-pinned public image never settle, awsvpc EC2 tasks stop with CannotPullContainerError before RUNNING, and a CFN ASG-backed capacity provider never yields a usable container instance

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Three distinct root causes in the ECS task-lifecycle / capacity-provider paths, all grounded in failing behavioral checks that are not marked ALREADY FILED or OWNED by any open issue.

Cause 1 of 3: a Fargate task whose containers use a digest-pinned public image never reaches a terminal state, so linuxParameters semantics are unobservable.
AWS: RunTask with launchType FARGATE on a revision whose containerDefinitions name public.ecr.aws/amazonlinux/amazonlinux@sha256:<digest> starts the containers; DescribeTasks walks the task PROVISIONING -> PENDING -> RUNNING -> STOPPED and reports each container's exitCode and reason. Smithy (ecs): LinuxParameters$initProcessEnabled — "Run an init process inside the container that forwards signals and reaps processes. This parameter maps to the --init option to docker run"; KernelCapabilities$add — "Tasks launched on Fargate only support adding the SYS_PTRACE kernel capability", so a Fargate revision that adds any other capability (NET_ADMIN) is refused, recorded behavior only for the exact wording: ClientException with message "<CAPABILITY> is not allowed on Fargate." (fixed text " is not allowed on Fargate.", variable part the capability name taken from the request), and no revision of that family is left behind.
Emulator: the task launched by RunTask never reaches lastStatus STOPPED. Both checks poll DescribeTasks with a 600 s budget and never see a terminal status; the check process is killed at the harness's 60 s budget with "Check timed out after 60.0s", so no exitCode is ever served for either container and the downstream RegisterTaskDefinition refusal for a non-SYS_PTRACE capability is never reached either.
Why: a client cannot observe a Fargate task completing at all — exitCode, reason and container-level results are never produced, so every data-plane behavior that depends on a task running to completion (capability effects, init-process reparenting, command exit status) is invisible, and a deployment that waits on a task settling hangs forever.
Fix: the ECS task state machine and its container runtime (task launch -> image resolution/pull -> container start -> terminal status propagation into DescribeTasks).
Traces: ecs.fargate-added-capability-other-than-sys-ptrace-rejected, ecs.init-process-enabled-container-command-is-not-pid-one.

Cause 2 of 3: awsvpc tasks on an EC2 container instance stop before RUNNING with a container-pull failure, so the instance's ENI capacity limit is never exercised.
AWS: on a registered container instance of a given instance type, ECS places awsvpc tasks up to the instance's elastic-network-interface capacity and the tasks reach RUNNING; only the copy past that capacity is left unplaced. Recorded behavior only for the pull step: a task whose image resolves normally does not stop with a TaskFailedToStart/CannotPullContainerError reason.
Emulator: every placed task stops before running. DescribeTasks reports stoppedReason entries of the form ('TaskFailedToStart', 'CannotPullContainerError: failed to resolve ref public.ecr.aws/amazonlinux/amazonlinux@sha256:<digest>: failed to do request: Get "https://public.ecr.aws/v2/": dial tcp public.ecr.aws:443: i/o timeout') — the fixed text is "CannotPullContainerError: failed to resolve ref " plus "failed to do request", the variable parts are the image reference from the task definition and the registry host; the i/o timeout shows the emulator's runtime resolving the image against the live public registry at task start instead of serving it from its own image store. Because no task ever runs, the per-instance ENI ceiling (7 tasks on m5a.4xlarge, 2 on m5ad.large, 7 on m6idn.2xlarge in these checks) and the refusal of the task past it are never reached.
Why: a client cannot run any awsvpc task on an EC2 container instance in the emulator: every task reports a pull failure it did not cause, and placement/capacity behaviour (how many awsvpc tasks an instance type admits, and the refusal of the next one) cannot be exercised at all.
Fix: the ECS task runtime's container-image resolution (it must resolve a digest-pinned reference without a live call to the public registry) and the awsvpc placement/ENI-accounting path that the placed tasks feed.
Traces: ecs.awsvpc-task-beyond-m5a-4xlarge-eni-capacity-rejected, ecs.awsvpc-task-beyond-m5ad-large-eni-capacity-rejected, ecs.awsvpc-task-beyond-m6idn-2xlarge-eni-capacity-rejected.

Cause 3 of 3: a CloudFormation-provisioned ASG-backed capacity provider never produces an ACTIVE, agent-connected container instance a RunTask capacityProviderStrategy can place onto.
AWS: a stack carrying AWS::ECS::Cluster, an AWS::AutoScaling::AutoScalingGroup, AWS::ECS::CapacityProvider (AutoScalingGroupProvider with ManagedScaling ENABLED, TargetCapacity 100) and AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE; the ASG instance registers into the cluster so ListContainerInstances/DescribeContainerInstances report it status ACTIVE with agentConnected true; RunTask with capacityProviderStrategy [{capacityProvider: <name>, weight: 1}] then places a task with launchType EC2 on exactly that containerInstanceArn and it reaches lastStatus RUNNING. Recorded behavior only (no model constraint covers the placement).
Emulator: the scenario reaches no verdict — the check is killed with "the check timed out: its process outlived its 60s budget and was killed" while polling for stack CREATE_COMPLETE and then for an ACTIVE, agent-connected container instance, so no container instance ever becomes usable and the capacityProviderStrategy placement is never observable.
Why: a client that provisions EC2 capacity for ECS through CloudFormation cannot run a single task on it — the capacity provider is created but never backs a schedulable container instance.
Fix: the capacity-provider / container-instance registration path (ASG-backed provider -> container instance registration + agentConnected) and the RunTask capacityProviderStrategy placement that consumes it. Related but distinct open issues name the CDK/CFN variants of this path: 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md and 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md; neither carries this check's replay key.
Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Cause 1 — ecs.fargate-added-capability-other-than-sys-ptrace-rejected and ecs.init-process-enabled-container-command-is-not-pid-one.
Expected: DescribeTasks reaches lastStatus STOPPED within the check's 600 s budget and reports containers[].exitCode (the SYS_PTRACE-added container exits 81 for CapEff holding CAP_SYS_PTRACE, its plain sibling 82; the initProcessEnabled container exits 52 for 'not PID 1', its bare sibling 53 for 'PID 1'); RegisterTaskDefinition of a FARGATE revision adding NET_ADMIN is then refused ClientException "NET_ADMIN is not allowed on Fargate." leaving no revision of the family.
Actual: 'Error: Check timed out after 60.0s' — the task never leaves a non-terminal status, no exitCode is served, and the refusal assertion is never reached.

Cause 2 — ecs.awsvpc-task-beyond-m5a-4xlarge-eni-capacity-rejected (same for m5ad.large and m6idn.2xlarge).
Expected: the copies placed up to the instance type's ENI capacity all reach RUNNING; only the copy past it is refused/unplaced.
Actual: AssertionError: a task stopped before running: [('TaskFailedToStart', 'CannotPullContainerError: failed to resolve ref public.ecr.aws/amazonlinux/amazonlinux@sha256:3e7b0ffe7af430d7af252a12ecb419209afb008e3a3552fab7474ae3e513bbda: failed to do request: Get "https://public.ecr.aws/v2/": dial tcp public.ecr.aws:443: i/o timeout'), ...] — one such entry per placed copy.

Cause 3 — ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
Expected: stack CREATE_COMPLETE, then ListContainerInstances/DescribeContainerInstances report an instance with status ACTIVE and agentConnected true, then RunTask with the capacityProviderStrategy returns no failures and DescribeTasks reports launchType EC2, containerInstanceArn equal to that instance and lastStatus RUNNING.
Actual: 'Error: the check timed out: its process outlived its 60s budget and was killed' while still waiting for the stack/container instance; no container instance and no placement were ever observed.

## Steps to Reproduce
Cause 1: create a cluster; RegisterTaskDefinition with requiresCompatibilities [FARGATE], networkMode awsvpc, cpu 256, memory 512 and two containers on public.ecr.aws/amazonlinux/amazonlinux@sha256:3e7b0ffe7af430d7af252a12ecb419209afb008e3a3552fab7474ae3e513bbda — one plain, one with linuxParameters.capabilities.add ["SYS_PTRACE"] (or linuxParameters.initProcessEnabled true) depending on dependsOn COMPLETE of the first; RunTask launchType FARGATE count 1 into a public subnet; poll DescribeTasks for lastStatus STOPPED. It never becomes STOPPED. Then RegisterTaskDefinition the same shape with capabilities.add ["NET_ADMIN"] and observe whether it is refused ClientException "NET_ADMIN is not allowed on Fargate.".

Cause 2: register a container instance of type m5a.4xlarge (or m5ad.large, m6idn.2xlarge) into a cluster; RunTask an awsvpc EC2 task definition on the same digest-pinned public.ecr.aws image, one copy at a time up to the instance type's ENI capacity; poll DescribeTasks. Every copy stops with TaskFailedToStart / CannotPullContainerError instead of reaching RUNNING.

Cause 3: CreateStack with AWS::ECS::Cluster + EC2 LaunchTemplate (ECS-optimized AMI from SSM) + AutoScalingGroup (min/max/desired 1) + AWS::ECS::CapacityProvider (AutoScalingGroupProvider, ManagedScaling ENABLED, TargetCapacity 100) + AWS::ECS::ClusterCapacityProviderAssociations; wait for CREATE_COMPLETE; poll ListContainerInstances(status=ACTIVE)/DescribeContainerInstances for agentConnected; then RunTask with capacityProviderStrategy [{capacityProvider: <name>, weight: 1}] and poll DescribeTasks for RUNNING on that containerInstanceArn.
