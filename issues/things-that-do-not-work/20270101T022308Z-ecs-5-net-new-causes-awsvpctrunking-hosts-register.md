Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.m5-large-trunked-host-places-ten-awsvpc-tasks-and-refuses-the-eleventh ecs.m5-xlarge-trunked-host-places-twenty-awsvpc-tasks-and-refuses-the-twenty-first ecs.update-container-agent-on-al2-arm64-instance-rejected ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance ecs.update-task-protection-refused-while-protected-task-blocks-deployment ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.m5-large-trunked-host-places-ten-awsvpc-tasks-and-refuses-the-eleventh|run#24|AssertionError|assert "ecs.awsvpc-trunk-id" in on_attrs, f"the trunked host has no trunk attribute: {sorted(on_attrs)!r}"
Issue-Key: ecs.m5-xlarge-trunked-host-places-twenty-awsvpc-tasks-and-refuses-the-twenty-first|run#24|AssertionError|assert "ecs.awsvpc-trunk-id" in on_attrs, f"the trunked host has no trunk attribute: {sorted(on_attrs)!r}"
Issue-Key: ecs.update-container-agent-on-al2-arm64-instance-rejected|run#46|AssertionError|assert got_arm == refusal, f"the arm64 instance's agent update answered {got_arm!r}"
Issue-Key: ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance|_wait_for#36|AssertionError|raise AssertionError(f"{what} not reached within {budget:.0f}s; last read {value!r}")
Issue-Key: ecs.update-task-protection-refused-while-protected-task-blocks-deployment|_until#42|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 894e813625729d6a69f0d9a0151529e0496ddc4e

# ecs: 5 net-new causes — awsvpcTrunking hosts register with no ecs.awsvpc-trunk-id attribute, UpdateContainerAgent on arm64 answers the wrong refusal, a StartTask task never follows its exited containers to STOPPED, an unblocked deployment never reaches COMPLETED, and the Managed-Instances daemon surface never settles

> _Note: this issue was identified against the code base at commit `894e813625729d6a69f0d9a0151529e0496ddc4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContainerAgent

## Description
Five distinct root causes in the emulator's ECS surface, each grounded in behavioral checks that the replay report lists under '### ecs' and does NOT mark 'ALREADY FILED' or 'OWNED by'. They are bundled because they all belong to one service; each must be closed on its own.

Cause 1 of 5: a container instance whose instance-profile role enables awsvpcTrunking registers WITHOUT the ecs.awsvpc-trunk-id attribute, so ENI trunking is not modelled at all and the trunked awsvpc task density per instance type is not applied. Failing checks: ecs.m5-large-trunked-host-places-ten-awsvpc-tasks-and-refuses-the-eleventh, ecs.m5-xlarge-trunked-host-places-twenty-awsvpc-tasks-and-refuses-the-twenty-first.
  AWS: the Smithy model (ecs, AmazonEC2ContainerServiceV20141113) does not enumerate container-instance attributes (ContainerInstance.attributes is a generic Attributes list), so this is recorded/documented behavior only. ECS documents (eni-trunking-supported-instance-types.html, container-instance-eni.html) that when the awsvpcTrunking account/role setting is enabled and the instance type supports trunking, the instance registers a trunk ENI and DescribeContainerInstances reports an attribute named 'ecs.awsvpc-trunk-id' (its value is the trunk interface id, a per-run value) among the host's attributes; a host whose role DISABLES the setting carries no such attribute. The trunked host then accepts the documented trunked number of awsvpc tasks for its type (10 for m5.large, 20 for m5.xlarge) and refuses the next RunTask with a failure whose reason is 'RESOURCE:ENI', while the untrunked twin refuses at the untrunked limit (2 for m5.large). Stopping one task frees exactly one slot.
  Emulator: the host registered from a role with awsvpcTrunking=enabled carries no 'ecs.awsvpc-trunk-id' attribute at all. The check asserts at the first read of DescribeContainerInstances and reports the full attribute set it did get — the standard com.amazonaws.ecs.capability.* / ecs.capability.* capability list plus ecs.ami-id and ecs.availability-zone — with no trunk attribute, so no trunked density can be exercised either.
  Why: a client that enables ENI trunking to raise awsvpc task density per host cannot tell trunking is in effect (the attribute is how ECS publishes it) and gets the untrunked placement limit, so capacity planning built on the documented trunked limits places far fewer tasks than AWS would, or sees RESOURCE:ENI refusals AWS would not return.
  Fix: the container-instance registration path and the container-instance state it writes (the attribute set computed from the instance's role/account awsvpcTrunking setting and its instance type), plus the awsvpc ENI-slot accounting the task-placement path consults.
  Traces: ecs.m5-large-trunked-host-places-ten-awsvpc-tasks-and-refuses-the-eleventh, ecs.m5-xlarge-trunked-host-places-twenty-awsvpc-tasks-and-refuses-the-twenty-first.

Cause 2 of 5: UpdateContainerAgent against an ARM64 Amazon Linux 2 container instance answers NoUpdateAvailableException instead of the modelled ClientException refusal. Failing check: ecs.update-container-agent-on-al2-arm64-instance-rejected.
  AWS: Smithy (ecs): UpdateContainerAgent input {cluster, containerInstance (required)}; modelled errors include ClientException (client, 400), NoUpdateAvailableException (client, 400), MissingVersionException, UpdateInProgressException. On an Arm-architecture container instance the agent update is not supported and AWS refuses with error code 'ClientException' and the message 'Update not supported on Arm architecture.' — that message is entirely fixed text, it interpolates nothing from the request or state. NoUpdateAvailableException with 'There is no update available for your container agent.' (also entirely fixed text) is the correct answer only for an instance already on the recommended agent version, which is what the x86_64 half of the same check asserts and which the emulator gets right.
  Emulator: the arm64 instance's UpdateContainerAgent answers ('NoUpdateAvailableException', 'There is no update available for your container agent.') — the architecture-based refusal is never evaluated, so the handler falls through to the version comparison for every instance.
  Why: a client that probes agent updatability to decide whether to replace Arm hosts is told 'already current' rather than 'not supported on Arm', so it treats an unsupported host as up to date and its error handling for the ClientException branch is never exercised.
  Fix: the UpdateContainerAgent handler — it must check the container instance's architecture attribute before the version comparison and raise ClientException with the fixed message above.
  Traces: ecs.update-container-agent-on-al2-arm64-instance-rejected.

Cause 3 of 5: StartTask of a FARGATE-only revision on an EC2 container instance is placed, its container exits cleanly, but the TASK's own lastStatus never follows its containers to STOPPED. Failing check: ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance.
  AWS: Smithy (ecs): StartTask input {cluster, containerInstances (required), taskDefinition (required), networkConfiguration, startedBy, ...}, output {tasks, failures}. Recorded behavior: a revision whose requiresCompatibilities is ['FARGATE'] still computes compatibilities containing 'EC2', and StartTask places it on the named container instance (tasks=[one task] with launchType 'EC2', failures=[]). When the task's only essential container exits 0, DescribeTasks must report the TASK at lastStatus 'STOPPED' (and desiredStatus 'STOPPED'), with containers[].exitCode 0; the task-level status is derived from its containers.
  Emulator: the placement succeeds and DescribeTasks reports the container at lastStatus 'STOPPED' with exitCode 0, but the task's own lastStatus has not become STOPPED, so the wait for the stopped task never succeeds. Evidence shows the read-back task carrying containers[0].lastStatus 'STOPPED', exitCode 0 while the task itself is still not STOPPED. NOTE for the fixer: the remaining harness budget capped this particular wait at 5 s, so re-replay the check and also verify the transition directly (StartTask a short-lived revision, poll DescribeTasks until the container exits, then assert the task's lastStatus/desiredStatus) — the divergence to fix is the task-level status not being derived from the containers' terminal state.
  Why: every client that waits on DescribeTasks/the tasks_stopped waiter for a run-to-completion task hangs forever even though the work finished, and cannot read the task's exit outcome.
  Fix: the task state machine — the container-to-task status derivation that should move a task to STOPPED (desiredStatus STOPPED, stoppedReason/stoppingAt recorded) once its essential containers reach a terminal state.
  Traces: ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance.

Cause 4 of 5: after the protected task that blocked a deployment is unprotected, the held deployment never reaches rolloutState COMPLETED. Failing check: ecs.update-task-protection-refused-while-protected-task-blocks-deployment.
  AWS: Smithy (ecs): UpdateTaskProtection input {cluster (required), tasks (required), protectionEnabled (required), expiresInMinutes}, output {protectedTasks, failures}. While a protected task blocks a rolling deployment, a further UpdateTaskProtection(protectionEnabled=true) is refused per task with failures[].reason 'DEPLOYMENT_BLOCKED' and protectedTasks=[] — the emulator already gets that part right here. Recorded behavior: once UpdateTaskProtection(protectionEnabled=false) releases the task (failures=[]), the scheduler stops the old task and the second deployment settles: DescribeServices reports exactly one deployment, status PRIMARY, rolloutState 'COMPLETED', runningCount equal to desiredCount, on the second revision, and the replaced task reaches lastStatus/desiredStatus 'STOPPED'.
  Emulator: after the release the service converges on its counts but the deployment never flips to COMPLETED. The last read shows a single deployment (status PRIMARY, taskDefinition revision :2, desiredCount 1, runningCount 1, pendingCount 0, failedTasks 0) whose rolloutState has still not reached 'COMPLETED', so the wait times out.
  Why: a client (or the services_stable waiter, or CodeDeploy/CFN on top of it) that gates on rolloutState COMPLETED after releasing task protection never observes the deployment finishing, even though the desired count is satisfied — deployments appear to hang permanently.
  Fix: the deployment/rollout state machine in the service scheduler — the rolloutState transition to COMPLETED once the primary deployment's running count meets desiredCount and the superseded tasks are drained, on the path where the drain was previously blocked by task protection.
  Traces: ecs.update-task-protection-refused-while-protected-task-blocks-deployment.

Cause 5 of 5: the ECS Managed Instances daemon surface never settles — the CreateCapacityProvider(managedInstancesProvider) / RegisterDaemonTaskDefinition / CreateDaemon / DescribeDaemon sequence reaches no verdict, so the 'a daemon alone launches no instance and schedules no task' behavior can never be observed. Failing check: ecs.e2e-daemon-instance-join-schedules-task-consequence.
  AWS: Smithy (ecs): DescribeDaemon input {daemonArn (required)} -> {daemon: DaemonDetail}, errors ClientException, ClusterNotFoundException, DaemonNotFoundException, InvalidParameterException, UnsupportedFeatureException, AccessDeniedException, ServerException. Recorded behavior: after CreateCapacityProvider with a managedInstancesProvider reaches status ACTIVE, PutClusterCapacityProviders binds it, RegisterDaemonTaskDefinition returns a daemonTaskDefinitionArn and CreateDaemon returns a daemonArn, DescribeDaemon's daemon.status reaches 'ACTIVE' and daemon.currentRevisions becomes a single revision naming exactly that capacity provider ARN with runningCount 0, withoutDaemonCount 0, totalRunningCount 0 and totalWithoutDaemonCount 0 — a daemon on its own launches no instance, so ListContainerInstances and ListTasks stay empty. (If the feature were unavailable AWS would refuse CreateCapacityProvider with UnsupportedFeatureException, which the check handles explicitly; the emulator refuses nothing.)
  Emulator: the sequence produces no verdict at all — the check is killed at its budget ('the check timed out: its process outlived its 60s budget and was killed') while polling the server-side conditions (capacity-provider ACTIVE, daemon ACTIVE, then currentRevisions non-empty), so none of the daemon's revision/placement counters is ever served in a settled form.
  Why: a client managing per-host agents through ECS daemons cannot learn whether its daemon rolled out: it polls DescribeDaemon forever and can never distinguish 'no instances, nothing to place' from 'not rolled out yet'.
  Fix: the Managed Instances capacity-provider lifecycle (status transition to ACTIVE) and the daemon state that feeds DescribeDaemon — daemon.status and daemon.currentRevisions, including the per-provider runningCount/withoutDaemonCount and the revision totals, which must settle at zero over a cluster with no container instance. A related open issue, 20261231T132036Z-ecs-2-net-new-causes-a-cfn-asg--r2.md, lists this check id among its Issue-Trace-Ids but describes a different cause (a CFN/ASG-backed capacity provider not usable for RunTask, and the UpdateTaskProtection re-grant path) and does not carry this check's replay key; the daemon/DescribeDaemon surface above is not covered there.
  Traces: ecs.e2e-daemon-instance-join-schedules-task-consequence.

## Evidence
Replay report, service heading '### ecs' (none of these checks is marked 'ALREADY FILED' or 'OWNED by'):

[mismatch] ecs.m5-large-trunked-host-places-ten-awsvpc-tasks-and-refuses-the-eleventh
  AssertionError: the trunked host has no trunk attribute: ['com.amazonaws.ecs.capability.docker-remote-api.1.17', ... 'com.amazonaws.ecs.capability.privileged-container', 'com.amazonaws.ecs.capability.task-iam-role', 'ecs.ami-id', 'ecs.availability-zone', 'ecs.capability.aws-appmesh', ... ]
  Expected: DescribeContainerInstances on the host launched with the awsvpcTrunking=enabled instance profile reports an attribute named 'ecs.awsvpc-trunk-id'; the host whose role disables trunking reports none; the trunked host then takes 10 awsvpc tasks (m5.large) / 20 (m5.xlarge) and refuses the next with failure reason 'RESOURCE:ENI'.
  Actual: no 'ecs.awsvpc-trunk-id' attribute is present on the trunking-enabled host, so trunked density is never reached.
[mismatch] ecs.m5-xlarge-trunked-host-places-twenty-awsvpc-tasks-and-refuses-the-twenty-first — identical assertion and identical attribute set.

[mismatch] ecs.update-container-agent-on-al2-arm64-instance-rejected
  AssertionError: the arm64 instance's agent update answered ('NoUpdateAvailableException', 'There is no update available for your container agent.')
  Expected: ('ClientException', 'Update not supported on Arm architecture.') — 400, fixed message text.
  Actual: ('NoUpdateAvailableException', 'There is no update available for your container agent.'). The same check's x86_64 assertion (expecting exactly NoUpdateAvailableException) passed, so only the Arm branch is missing.

[mismatch] ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance
  AssertionError: the started task stopped not reached within 5s; last read {... 'containers': [{... 'name': 'worker', 'lastStatus': 'STOPPED', 'exitCode': 0, ...}], 'containerInstanceArn': '.../container-instance/<cluster>/<id>', 'connectivity': 'CONNECTED', ...}
  Expected: DescribeTasks reports the task at lastStatus 'STOPPED' once its only essential container exits 0.
  Actual: the container reads STOPPED/exitCode 0 while the task's own lastStatus is still not STOPPED.

[mismatch] ecs.update-task-protection-refused-while-protected-task-blocks-deployment
  AssertionError: timed out waiting for the second deployment to complete once the task was unprotected; last read {'serviceName': ..., 'status': 'ACTIVE', 'desiredCount': 1, 'runningCount': 1, 'pendingCount': 0, 'launchType': 'FARGATE', 'taskDefinition': '.../<family>:2', 'deployments': [{'id': 'ecs-svc/...', 'status': 'PRIMARY', 'taskDefinition': '.../<family>:2', 'desiredCount': 1, 'pendingCount': 0, 'runningCount': 1, 'failedTasks': 0, ...}]}
  Expected: exactly one deployment with rolloutState 'COMPLETED' and runningCount 1 after UpdateTaskProtection(protectionEnabled=false) released the blocking task, then the replaced task at lastStatus/desiredStatus 'STOPPED'.
  Actual: one PRIMARY deployment on the second revision with its counts already satisfied, but rolloutState never becomes 'COMPLETED'. (The earlier assertions of this check — failures[].reason 'DEPLOYMENT_BLOCKED', protectedTasks=[], GetTaskProtection still true — all passed.)

[mismatch] ecs.e2e-daemon-instance-join-schedules-task-consequence
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: CreateCapacityProvider(managedInstancesProvider) -> status ACTIVE; PutClusterCapacityProviders; RegisterDaemonTaskDefinition; CreateDaemon -> DescribeDaemon daemon.status 'ACTIVE' and currentRevisions == one revision naming that capacityProviderArn with runningCount 0, withoutDaemonCount 0, totalRunningCount 0, totalWithoutDaemonCount 0; ListContainerInstances == [] and ListTasks == [].
  Actual: no verdict — the polled server-side conditions never become true inside the budget.

## Steps to Reproduce
Cause 1:
1. Create two clusters. Create two instance profiles whose roles carry the ECS account setting awsvpcTrunking=enabled and =disabled respectively.
2. RunInstances an m5.large (then repeat with m5.xlarge) with each profile, joining one cluster each.
3. Poll ListContainerInstances/DescribeContainerInstances until each host is ACTIVE; read its attributes -> the trunking-enabled host must carry 'ecs.awsvpc-trunk-id', the other must not.
4. RegisterTaskDefinition(networkMode=awsvpc, requiresCompatibilities=[EC2]) and RunTask repeatedly on each host: the trunked host must take 10 (m5.large) / 20 (m5.xlarge) tasks and refuse the next with failure reason 'RESOURCE:ENI'; the untrunked host must refuse the third. StopTask one and re-issue the identical request -> it is placed.

Cause 2:
1. Create a cluster; launch one x86_64 and one arm64 Amazon Linux 2 ECS-optimized instance into it; wait for both to register with an agent version.
2. UpdateContainerAgent(cluster, containerInstance=<arm64 instance ARN>) -> expect 400 ClientException 'Update not supported on Arm architecture.'; observed NoUpdateAvailableException 'There is no update available for your container agent.'.
3. UpdateContainerAgent on the x86_64 instance -> NoUpdateAvailableException (already correct).
4. DescribeContainerInstances the arm64 instance -> agentUpdateStatus and versionInfo.agentVersion unchanged.

Cause 3:
1. Create a cluster, register a FARGATE-only revision (requiresCompatibilities=['FARGATE'], networkMode=awsvpc) with one short-lived container, and register an EC2 container instance.
2. StartTask(cluster, taskDefinition=<fargate-only>, containerInstances=[<instance ARN>], networkConfiguration=awsvpc) -> one task, launchType 'EC2', failures=[].
3. Poll DescribeTasks -> the container reaches lastStatus 'STOPPED' with exitCode 0, but the task's lastStatus never becomes 'STOPPED'.

Cause 4:
1. Create a cluster, register revision :1, CreateService(launchType=FARGATE, desiredCount=1); wait for one RUNNING task.
2. UpdateTaskProtection(tasks=[task], protectionEnabled=true, expiresInMinutes=60).
3. UpdateService(taskDefinition=:2); re-issue UpdateTaskProtection until it answers failures=[{reason: 'DEPLOYMENT_BLOCKED'}] (this works today).
4. UpdateTaskProtection(tasks=[task], protectionEnabled=false) -> failures=[].
5. Poll DescribeServices -> expect one deployment with rolloutState 'COMPLETED', runningCount 1, on revision :2; observed rolloutState never reaching COMPLETED.

Cause 5:
1. Create the ECS infrastructure role and the ecsInstanceRole-* instance profile for Managed Instances.
2. CreateCapacityProvider(cluster, managedInstancesProvider={infrastructureRoleArn, instanceLaunchTemplate{...}}) and poll DescribeCapacityProviders for status ACTIVE.
3. PutClusterCapacityProviders binding it as the cluster default.
4. RegisterDaemonTaskDefinition, then CreateDaemon(clusterArn, daemonTaskDefinitionArn, capacityProviderArns=[cp]).
5. Poll DescribeDaemon for daemon.status 'ACTIVE' and for currentRevisions to hold one revision with zero runningCount/withoutDaemonCount/totals; then ListContainerInstances and ListTasks must both be empty.
