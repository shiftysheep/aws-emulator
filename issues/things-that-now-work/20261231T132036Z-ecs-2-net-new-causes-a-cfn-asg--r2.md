Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.update-task-protection-extends-existing-expiration
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.update-task-protection-extends-existing-expiration|run#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 0f8be64b33af91a1b4565a871c71c81fc0ff7b51

# ecs: 2 net-new causes — a CFN/ASG-backed capacity provider never becomes usable for RunTask, and the UpdateTaskProtection re-grant/GetTaskProtection expiration path never settles

## Resolution

Cause 1 is ALREADY SERVED by the code base this issue was re-read against: the check
`ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task` replays PASSED, so a stack holding an
ASG-backed capacity provider and its cluster association does yield an `ACTIVE`, agent-connected
container instance and `RunTask` with that `capacityProviderStrategy` places an `EC2` task on it
that reaches `RUNNING`. The path stays pinned by
`core/router/tests/all/ecs_capacity_provider_stack_is_usable_for_run_task.rs`,
`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/ecs_capacity_provider_stack_registers_its_container_instance.rs`
and
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/asg_backed_provider_capacity_runs_a_task.rs`.

Cause 2 is DECLINED, as it was each time it was filed before
(`issues/things-that-now-work/20261215T172912Z-ecs-the-updatetaskprotection-re-extension-lifecycle-reaches-no.md`
and the issues it names): the rule it asks for is the one the emulator already implements, and
what the check runs out of is its own clock. Every `UpdateTaskProtection` that turns protection on
stores the instant THAT call was made plus the period it named (120 minutes when it names none)
for every task it names, replacing any window those tasks held; the reports answer that one stored
instant for as long as the protection is held; so a later call naming the same period answers a
window further on by the time between the two calls. The check's own replay key is a `Timeout` at
its `time.sleep(2)` hold: it spends some 70 seconds of wall clock between its two
`UpdateTaskProtection` calls under a 60 second budget, while the emulator settles the whole estate
(cluster, `FARGATE`/`awsvpc` revision, service, running tasks) in about a second and answers each
protection call in milliseconds. No emulator change shortens a client-side hold.

The rule is pinned over the tasks ONE call names, both forms of the report and the periods
`expiresInMinutes` publishes by
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/task_protection_grant_instant_per_call.rs`
(added with this resolution, 3.2 s for both suites), beside the existing
`tests/all/task_protection_window_holds.rs`, `tests/all/task_protection_scale_in.rs`,
`tests/all/task_protection_window_follows_each_call.rs` and
`tests/all/exec_session_task_protection.rs`.

The third trace listed here, `ecs.e2e-daemon-instance-join-schedules-task-consequence`, carries no
replay key of this issue and ends the same way, at its own 60 second budget; its path is pinned by
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/launched_host_join_schedules_its_daemon_task.rs`.

> _Note: this issue was identified against the code base at commit `0f8be64b33af91a1b4565a871c71c81fc0ff7b51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Two distinct root causes in the emulator's ECS surface, both grounded in behavioral checks that the replay report does NOT mark as already filed or owned. Both checks die at their harness budget with no verdict, which means the awaited server-side condition never becomes true against the emulator.

Cause 1 of 2: a CloudFormation-declared, ASG-backed AWS::ECS::CapacityProvider (plus AWS::ECS::ClusterCapacityProviderAssociations) never yields an ACTIVE, agent-connected container instance, so RunTask with that capacityProviderStrategy never places a task. Failing check: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
  AWS: Smithy (ecs, AmazonEC2ContainerServiceV20141113): RunTask.capacityProviderStrategy -> CapacityProviderStrategy; RunTask errors include ClusterNotFoundException, InvalidParameterException, UnsupportedFeatureException (all client/400). After a stack containing an ASG-backed capacity provider and its cluster association reaches CREATE_COMPLETE, the ASG's instances register with the cluster: ListContainerInstances/DescribeContainerInstances report a container instance with status ACTIVE and agentConnected true. RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider:<name>, weight:1}]) then returns one task in `tasks` with an EMPTY `failures` list, launchType "EC2", containerInstanceArn equal to that registered instance, and the task progresses to lastStatus "RUNNING". Recorded behavior only for the registration timing; the recording shows registration completing and the task reaching RUNNING.
  Emulator: the deploy -> container-instance-registration -> RunTask(capacityProviderStrategy) path never reaches any of those observable states. The check is killed at its budget ("the check timed out: its process outlived its 60s budget and was killed") while polling for an ACTIVE container instance for the capacity provider's ASG, so no verdict is reached at all — nothing is ever placed on a capacity-provider-backed instance.
  Why: a client that models EC2 capacity the way AWS and the CDK/CFN ECS L2s do — cluster + ASG capacity provider + capacity-provider strategy on RunTask/CreateService — hangs forever waiting for capacity that never appears, instead of getting either a placed EC2 task or a modeled refusal. Every EC2-launch-type workflow built on capacity providers is unusable.
  Fix: the capacity-provider lifecycle and its container-instance registration (the ECS capacity-provider state and the ASG-backed instance registration that feeds ListContainerInstances/DescribeContainerInstances), plus RunTask's capacityProviderStrategy placement path in the RunTask handler. Related open issues describe the same path but do not carry this check's replay key: 20261226T022111Z-ecs-a-cfn-declared-asg-backed-capacity-provider-125e88.md, 20261226T034355Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider.md, 20261228T214121Z-ecs-a-cfn-deployed-asg-backed-capacity-provider.md, 20261231T005322Z-ecs-a-cfn-declared-asg-backed-capacity-provider--r2.md, and 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md.
  Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Cause 2 of 2: re-applying UpdateTaskProtection to an already-protected task, and reading it back with GetTaskProtection, never settles — the protect/hold/re-protect sequence on a Fargate service task reaches no verdict. Failing check: ecs.update-task-protection-extends-existing-expiration.
  AWS: Smithy (ecs): UpdateTaskProtection input {cluster (required), tasks (required), protectionEnabled (required), expiresInMinutes}; UpdateTaskProtectionRequest.expiresInMinutes is documented as "you can specify the duration for task protection in minutes. You can specify a value from 1 minute to up to 2,880 minutes (48 hours) ... After this time period lapses, protectionEnabled will be reset to false. If you don't specify the time, then the task is automatically protected for 120 minutes (2 hours)." So the grant is measured FROM THE CALL: a second UpdateTaskProtection with the same expiresInMinutes must set expirationDate to that call's time + expiresInMinutes, i.e. move it forward by about the elapsed time between the two calls, not keep the first grant's (or the task's creation) instant. Between calls expirationDate must stay stable, and GetTaskProtection must report the persisted value from the latest UpdateTaskProtection (protectedTasks[].protectionEnabled true, protectedTasks[].expirationDate equal to the update response's, failures empty).
  Emulator: the whole sequence CreateCluster -> RegisterTaskDefinition(FARGATE/awsvpc) -> CreateService(desiredCount 1, launchType FARGATE) -> tasks RUNNING -> UpdateTaskProtection(expiresInMinutes=10) -> poll GetTaskProtection -> UpdateTaskProtection again produces no verdict: the check is killed at its budget ("Check timed out after 60.0s"), so the emulator never demonstrates a stable, then forward-moved, expirationDate.
  Why: a client using task protection to shield in-flight work from scale-in/deployment termination cannot renew protection — it either cannot learn when protection lapses or sees an expiration that does not track its renewals, so a renewed task can be terminated early (or stay protected past its window) and deployments stall or kill work.
  Fix: the UpdateTaskProtection handler and the task-protection state it writes (expirationDate must be recomputed as now + expiresInMinutes on every enabling call and persisted), and the GetTaskProtection handler that reads it back; also whatever in the Fargate service task lifecycle keeps this sequence from reaching a RUNNING task promptly.
  Traces: ecs.update-task-protection-extends-existing-expiration. NOTE for the fixer: this check holds real wall-clock time (~70s) between its two UpdateTaskProtection calls, so part of the observed timeout may be instrument budget rather than emulator latency; validate the expiration semantics directly (two UpdateTaskProtection calls separated in time, then GetTaskProtection) as well as by re-replaying the check.

## Evidence
Replay report, service heading '### ecs' (both checks are listed there and neither is marked 'ALREADY FILED' or 'OWNED by'):

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: after the CFN stack with AWS::ECS::CapacityProvider (ASG-backed) + AWS::ECS::ClusterCapacityProviderAssociations completes, an ACTIVE container instance exists in the cluster; RunTask(capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]) returns tasks=[one task], failures=[], launchType="EC2", containerInstanceArn=<the ASG-registered instance>, lastStatus reaching "RUNNING".
  Actual: no ACTIVE container instance ever appears for the capacity provider, so RunTask is never even reached and the check produces no verdict.

[mismatch] ecs.update-task-protection-extends-existing-expiration
  Error: Check timed out after 60.0s
  Expected: UpdateTaskProtection(cluster, tasks=[t], protectionEnabled=true, expiresInMinutes=10) -> protectedTasks[0].protectionEnabled true, expirationDate E1, failures=[]; GetTaskProtection repeatedly reports expirationDate within a few seconds of E1 while no update is issued; a second UpdateTaskProtection with the same expiresInMinutes -> expirationDate E2 with (E2 - E1) ≈ the wall-clock elapsed between the two calls (forward extension, reset from 'now'); terminal GetTaskProtection reports E2.
  Actual: the sequence never completes against the emulator — no protectedTasks expiration behavior is ever observed; the check is killed at its budget.

## Steps to Reproduce
Cause 1:
1. CreateStack with a template containing an ECS cluster, an ASG with the ECS-optimized AMI, an AWS::ECS::CapacityProvider backed by that ASG, and AWS::ECS::ClusterCapacityProviderAssociations binding it to the cluster; wait for CREATE_COMPLETE.
2. Poll ListContainerInstances/DescribeContainerInstances on the cluster for an instance with status ACTIVE and agentConnected true -> never appears.
3. RegisterTaskDefinition(family=<f>, networkMode=bridge, one container with memory 128) then RunTask(cluster=<c>, taskDefinition=<f>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]) -> expected one placed EC2 task on the registered instance reaching RUNNING.

Cause 2:
1. CreateCluster.
2. RegisterTaskDefinition(requiresCompatibilities=[FARGATE], networkMode=awsvpc, cpu=256, memory=512, one sleeping container).
3. CreateService(launchType=FARGATE, desiredCount=1, awsvpcConfiguration with a subnet and security group); wait for one RUNNING task.
4. UpdateTaskProtection(cluster, tasks=[task], protectionEnabled=true, expiresInMinutes=10); record expirationDate E1.
5. Poll GetTaskProtection for ~70s: expirationDate must not drift from E1 and protectionEnabled must stay true.
6. UpdateTaskProtection again with the same arguments; record E2 and assert E2 - E1 ≈ elapsed wall clock between steps 4 and 6.
7. GetTaskProtection -> must report E2.
