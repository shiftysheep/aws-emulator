Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.awsvpc-run-task-on-m5d-large-refuses-the-copy-past-its-two-eni-slots ecs.awsvpc-run-task-on-m6g-12xlarge-refuses-the-copy-past-its-seven-eni-slots ecs.awsvpc-run-task-on-m6gd-medium-refuses-the-copy-past-its-one-eni-slot ecs.awsvpc-run-task-on-m6id-4xlarge-places-seven-and-refuses-the-eighth-for-eni ecs.awsvpc-tasks-on-t3-micro-stop-at-its-interface-limit ecs.m5a-xlarge-host-places-three-awsvpc-tasks-and-refuses-the-fourth-for-eni ecs.m6id-2xlarge-host-out-of-enis-refuses-awsvpc-but-places-bridge-tasks ecs.run-task-on-m6g-4xlarge-without-trunking-places-seven-awsvpc-tasks-and-rejects-an-eighth ecs.run-task-on-m6gd-large-without-trunking-places-two-awsvpc-tasks-and-rejects-a-third ecs.run-task-on-m6idn-large-without-trunking-places-two-awsvpc-tasks-and-rejects-a-third ecs.awsvpc-task-limit-on-m5-large-without-trunking-refuses-the-third ecs.awsvpc-task-limit-on-m6i-large-without-trunking-refuses-the-third ecs.run-task-places-the-copies-memory-holds-and-refuses-the-rest-on-one-instance ecs.start-task-refuses-a-container-instance-of-another-cluster-and-starts-on-its-own ecs.m5ad-xlarge-instance-places-three-awsvpc-tasks-and-rejects-the-fourth ecs.m5d-4xlarge-instance-places-seven-awsvpc-tasks-and-rejects-the-eighth ecs.m6g-medium-instance-places-one-awsvpc-task-and-rejects-the-second ecs.m6gd-4xlarge-instance-places-seven-awsvpc-tasks-and-rejects-the-eighth ecs.run-task-awsvpc-copies-stop-at-the-m5ad-2xlarge-interface-limit ecs.run-task-awsvpc-copies-stop-at-the-m6a-4xlarge-interface-limit ecs.run-task-awsvpc-copies-stop-at-the-m6i-xlarge-interface-limit ecs.fargate-run-task-of-an-ipc-mode-task-definition-rejected ecs.managed-instances-provider-rejects-a-role-arn-as-instance-profile
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.awsvpc-run-task-on-m5d-large-refuses-the-copy-past-its-two-eni-slots|run#32|AssertionError|assert len(placed) == _ENI_TASK_SLOTS, (
Issue-Key: ecs.awsvpc-run-task-on-m6g-12xlarge-refuses-the-copy-past-its-seven-eni-slots|run#32|AssertionError|assert len(placed) == _ENI_TASK_SLOTS, (
Issue-Key: ecs.awsvpc-run-task-on-m6gd-medium-refuses-the-copy-past-its-one-eni-slot|run#32|AssertionError|assert len(placed) == _ENI_TASK_SLOTS, (
Issue-Key: ecs.awsvpc-run-task-on-m6id-4xlarge-places-seven-and-refuses-the-eighth-for-eni|run#33|AssertionError|assert len(placed) == _TASK_LIMIT, (
Issue-Key: ecs.awsvpc-tasks-on-t3-micro-stop-at-its-interface-limit|run#32|AssertionError|assert len(placed) == limit, (
Issue-Key: ecs.m5a-xlarge-host-places-three-awsvpc-tasks-and-refuses-the-fourth-for-eni|run#34|AssertionError|assert len(placed) == ENI_TASK_LIMIT, (
Issue-Key: ecs.m6id-2xlarge-host-out-of-enis-refuses-awsvpc-but-places-bridge-tasks|run#29|AssertionError|assert over["tasks"] == [], f"a copy past the host's interfaces was placed: {over['tasks']!r}"
Issue-Key: ecs.run-task-on-m6g-4xlarge-without-trunking-places-seven-awsvpc-tasks-and-rejects-an-eighth|run#30|AssertionError|assert extra == [], f"an awsvpc task past {_LIMIT} was placed on a full instance: {len(extra)} task(s)"
Issue-Key: ecs.run-task-on-m6gd-large-without-trunking-places-two-awsvpc-tasks-and-rejects-a-third|run#30|AssertionError|assert extra == [], f"an awsvpc task past {_LIMIT} was placed on a full instance: {len(extra)} task(s)"
Issue-Key: ecs.run-task-on-m6idn-large-without-trunking-places-two-awsvpc-tasks-and-rejects-a-third|run#30|AssertionError|assert extra == [], f"an awsvpc task past {_LIMIT} was placed on a full instance: {len(extra)} task(s)"
Issue-Key: ecs.awsvpc-task-limit-on-m5-large-without-trunking-refuses-the-third|run#32|AssertionError|assert "ecs.capability.task-eni" in attrs, f"the host lacks task-eni: {sorted(attrs)!r}"
Issue-Key: ecs.awsvpc-task-limit-on-m6i-large-without-trunking-refuses-the-third|run#32|AssertionError|assert "ecs.capability.task-eni" in attrs, f"the host lacks task-eni: {sorted(attrs)!r}"
Issue-Key: ecs.run-task-places-the-copies-memory-holds-and-refuses-the-rest-on-one-instance|_poll#6|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {value!r}")
Issue-Key: ecs.start-task-refuses-a-container-instance-of-another-cluster-and-starts-on-its-own|_poll#10|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {value!r}")
Issue-Key: ecs|ListAccountSettings|InvalidParameterException
Issue-Key: ecs.fargate-run-task-of-an-ipc-mode-task-definition-rejected|run#25|AssertionError|assert "FARGATE" not in shared.get("compatibilities", []), (
Issue-Key: ecs.managed-instances-provider-rejects-a-role-arn-as-instance-profile|_refusal#18|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ecs: 6 net-new causes — awsvpc placement ignores per-instance ENI capacity, container instances register without capability attributes, ListAccountSettings refuses the caller's own principalArn

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Six net-new root causes in the ECS emulator's task-placement / container-instance / account-settings surface, all grounded in failing behavioral checks under the `ecs` heading.

Cause 1 of 6: RunTask/StartTask place more `awsvpc` tasks on a container instance than the instance type's elastic-network-interface budget allows.
AWS: an `awsvpc` task consumes one ENI on its host. Without ENI trunking a host can hold (instance-type ENI limit - 1) awsvpc tasks; the copy past that limit is NOT placed — RunTask returns the placed tasks plus a `failures` entry with `reason` `RESOURCE:ENI` for the instance (Smithy: RunTask returns `tasks` + `failures`; `Failure.reason`). The limit is a property of the instance type (e.g. m6gd.medium 1, m5d.large/m6gd.large/m6idn.large 2, m5a.xlarge 3, m6g.4xlarge/m6g.12xlarge/m6id.4xlarge 7, t3.micro 1 usable).
Emulator: every copy is placed. The replay shows RunTask with count N returning N tasks and `failures []` on hosts whose ENI budget is smaller, e.g. "m5d.large without trunking holds 2 awsvpc tasks; RunTask placed [... 3 tasks ...]", "RunTask for 8 placed 8 tasks, expected 7; failures []", "RunTask with count 2 placed 2 task(s), expected 1", "an awsvpc task past 7 was placed on a full instance". Bridge-mode tasks are also expected to keep being placeable on a host out of ENIs, so the accounting must be awsvpc-only.
Why: a client sizing a cluster from ECS's placement decisions over-subscribes its hosts — tasks the real service would have left unplaced (and reported as `RESOURCE:ENI` failures) are reported RUNNING, so capacity-provider scaling and placement-failure handling never trigger.
Fix: the RunTask/StartTask placement engine (its per-instance resource accounting) must model remaining ENIs per container instance from the instance type and refuse awsvpc placement when exhausted, returning a `failures` entry instead of a task.
Traces: ecs.awsvpc-run-task-on-m5d-large-refuses-the-copy-past-its-two-eni-slots, ecs.awsvpc-run-task-on-m6g-12xlarge-refuses-the-copy-past-its-seven-eni-slots, ecs.awsvpc-run-task-on-m6gd-medium-refuses-the-copy-past-its-one-eni-slot, ecs.awsvpc-run-task-on-m6id-4xlarge-places-seven-and-refuses-the-eighth-for-eni, ecs.awsvpc-tasks-on-t3-micro-stop-at-its-interface-limit, ecs.m5a-xlarge-host-places-three-awsvpc-tasks-and-refuses-the-fourth-for-eni, ecs.m6id-2xlarge-host-out-of-enis-refuses-awsvpc-but-places-bridge-tasks, ecs.run-task-on-m6g-4xlarge-without-trunking-places-seven-awsvpc-tasks-and-rejects-an-eighth, ecs.run-task-on-m6gd-large-without-trunking-places-two-awsvpc-tasks-and-rejects-a-third, ecs.run-task-on-m6idn-large-without-trunking-places-two-awsvpc-tasks-and-rejects-a-third.

Cause 2 of 6: a registered container instance carries no capability attributes, so `ecs.capability.task-eni` (and the rest of the agent's capability set) is absent.
AWS: DescribeContainerInstances returns the attributes the agent registered, which include the agent's capabilities (`ecs.capability.task-eni` on any instance whose agent supports awsvpc networking) beside the instance-derived ones (`ecs.ami-id`, `ecs.availability-zone`, `ecs.cpu-architecture`, `ecs.instance-type`). Placement of a revision whose `requiresAttributes` names a capability is only possible on an instance that registered it.
Emulator: the instance registers only the four instance-derived attributes — the replay reads "the host lacks task-eni: ['ecs.ami-id', 'ecs.availability-zone', 'ecs.cpu-architecture', 'ecs.instance-type']".
Why: a client that reads container-instance attributes to decide where an awsvpc or capability-constrained task can run sees a host that can run nothing, while the emulator places such tasks there anyway — the attribute set and the placement decision disagree.
Fix: RegisterContainerInstance's attribute derivation (container-instance state) must record the agent capability attributes alongside the instance-derived ones.
Traces: ecs.awsvpc-task-limit-on-m5-large-without-trunking-refuses-the-third, ecs.awsvpc-task-limit-on-m6i-large-without-trunking-refuses-the-third.

Cause 3 of 6: a container instance that has registered never becomes readable, so nothing ever joins the cluster.
AWS: after RegisterContainerInstance (or an ECS-optimized host joining through the agent) the instance is immediately listable with ListContainerInstances/DescribeContainerInstances for that cluster with `status` ACTIVE.
Emulator: the checks poll for the instance joining the cluster and read nothing at all — "the instance joining cluster <name> did not happen within 1s; last read None".
Why: no EC2-launch-type workflow can proceed: RunTask/StartTask targeting a specific container instance has no instance to name, and clients that gate on membership block forever.
Fix: container-instance registration/state (the RegisterContainerInstance handler and the cluster's instance index read by ListContainerInstances). See also the open issue 20261215T084139Z-ecs-container-instance-state-is-never-observable-registration.md, which describes related container-instance observability gaps but does not carry these checks.
Traces: ecs.run-task-places-the-copies-memory-holds-and-refuses-the-rest-on-one-instance, ecs.start-task-refuses-a-container-instance-of-another-cluster-and-starts-on-its-own.

Cause 4 of 6: ListAccountSettings refuses a request that names the calling user's own principal.
AWS: ListAccountSettings accepts `principalArn`; only naming ANOTHER principal from a non-root identity is refused. A caller passing its own ARN gets its settings back (Smithy: ListAccountSettings input member `principalArn`, errors ServerException/ClientException/InvalidParameterException).
Emulator: every such call is refused with `InvalidParameterException` and the message "Only the root user can view or modify the account settings for another user. You do not need to specify a principalArn value to change your own account settings." — the refusal is unconditional on `principalArn` being present, so the checks abort before exercising anything else. Fixed text is AWS's own wording for the cross-principal case; the condition that selects it is wrong, not the string.
Why: any client that reads its own account settings (e.g. to learn whether `awsvpcTrunking` or long ARN formats are on before placing tasks) is refused with a 400 where AWS answers 200, and the whole workflow fails.
Fix: the ListAccountSettings handler's authorization/validation branch — refuse only when the requested `principalArn` is a principal other than the caller and the caller is not root.
Traces: ecs.m5ad-xlarge-instance-places-three-awsvpc-tasks-and-rejects-the-fourth, ecs.m5d-4xlarge-instance-places-seven-awsvpc-tasks-and-rejects-the-eighth, ecs.m6g-medium-instance-places-one-awsvpc-task-and-rejects-the-second, ecs.m6gd-4xlarge-instance-places-seven-awsvpc-tasks-and-rejects-the-eighth, ecs.run-task-awsvpc-copies-stop-at-the-m5ad-2xlarge-interface-limit, ecs.run-task-awsvpc-copies-stop-at-the-m6a-4xlarge-interface-limit, ecs.run-task-awsvpc-copies-stop-at-the-m6i-xlarge-interface-limit.

Cause 5 of 6: a revision that sets `ipcMode` reads back as Fargate-compatible.
AWS: `ipcMode` is not supported on Fargate, so RegisterTaskDefinition derives `compatibilities` WITHOUT `FARGATE` for such a revision, and a Fargate RunTask of it is refused.
Emulator: the revision reads "compatibilities ['EC2', 'FARGATE', 'MANAGED_INSTANCES']", so the derived compatibility set claims Fargate support for an ipcMode revision.
Why: a client that picks a launch type from `compatibilities` chooses FARGATE for a revision real AWS will never run there.
Fix: RegisterTaskDefinition's `compatibilities` derivation (task-definition validation/state) must exclude FARGATE when ipcMode (or any other EC2-only field) is set.
Traces: ecs.fargate-run-task-of-an-ipc-mode-task-definition-rejected.

Cause 6 of 6: CreateCapacityProvider accepts an IAM ROLE arn where a managed-instances launch template requires an INSTANCE PROFILE arn.
AWS: `managedInstancesProvider.instanceLaunchTemplate.ec2InstanceProfileArn` must be an `arn:aws:iam::<account>:instance-profile/<name>`; a `role/<name>` ARN is refused with a 400 InvalidParameterException naming the member.
Emulator: the provider is created and reads back `ec2InstanceProfileArn: 'arn:aws:iam::<account>:role/<name>'` with status PROVISIONING / CREATE_IN_PROGRESS (HTTP 200).
Why: a client that mis-types a role for an instance profile gets a provider that real AWS would never have created, and the error surfaces much later (or never) instead of at the create call.
Fix: CreateCapacityProvider validation for the managed-instances launch template (ARN resource-type check on ec2InstanceProfileArn).
Traces: ecs.managed-instances-provider-rejects-a-role-arn-as-instance-profile.

## Evidence
Cause 1 — expected: RunTask places only as many awsvpc tasks as the host has free ENIs and reports the rest in `failures`; actual: "m5d.large without trunking holds 2 awsvpc tasks; RunTask placed [...3 tasks...]", "RunTask for 8 placed 8 tasks, expected 7; failures []", "RunTask with count 2 placed 2 task(s), expected 1", "an awsvpc task past 7 was placed on a full instance: 1 task(s)", "a copy past the host's interfaces was placed".
Cause 2 — expected `ecs.capability.task-eni` among the container instance's attributes; actual "the host lacks task-eni: ['ecs.ami-id', 'ecs.availability-zone', 'ecs.cpu-architecture', 'ecs.instance-type']".
Cause 3 — expected the registered instance to be listable; actual "the instance joining cluster sim2real-fit-… did not happen within 1s; last read None" (also for cluster sim2real-home-…).
Cause 4 — expected HTTP 200 with the caller's settings; actual `botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the ListAccountSettings operation: Only the root user can view or modify the account settings for another user. You do not need to specify a principalArn value to change your own account settings.`
Cause 5 — expected `compatibilities` without FARGATE for an ipcMode revision; actual "a revision with ipcMode lists compatibilities ['EC2', 'FARGATE', 'MANAGED_INSTANCES']".
Cause 6 — expected a 400 InvalidParameterException naming `ec2InstanceProfileArn`; actual HTTP 200 with `{'managedInstancesProvider': {'instanceLaunchTemplate': {'ec2InstanceProfileArn': 'arn:aws:iam::000000000000:role/sim2real-miprof-inst-…'}}, 'status': 'PROVISIONING'}`.

## Steps to Reproduce
1. Register a container instance of a known instance type (e.g. m5d.large) into a cluster; read DescribeContainerInstances attributes (cause 2) and ListContainerInstances (cause 3).
2. RunTask an awsvpc revision with count = (ENI limit) on that host, then one more copy: all copies are placed (cause 1).
3. Call ListAccountSettings with `principalArn` set to the calling user's own ARN: refused with InvalidParameterException (cause 4).
4. RegisterTaskDefinition with `ipcMode: host` and read `compatibilities` (cause 5).
5. CreateCapacityProvider with `managedInstancesProvider.instanceLaunchTemplate.ec2InstanceProfileArn` set to an `arn:...:role/<name>`: accepted (cause 6).
