Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.fargate-added-capability-other-than-sys-ptrace-rejected ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.fargate-added-capability-other-than-sys-ptrace-rejected|_until#17|Timeout|return seen
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f77849ea209804cc5b2a37ef2dfa353a8fa1b725

# ecs: 2 net-new causes — a Fargate task with linuxParameters.capabilities never reaches STOPPED, and a CloudFormation ASG-backed capacity provider never becomes usable for RunTask (both scenarios reach no verdict)

> _Note: this issue was identified against the code base at commit `f77849ea209804cc5b2a37ef2dfa353a8fa1b725`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Resolution
Cause 1 FIXED. Cause 2 is NOT addressed by this change and carries none of this issue's replay
keys — see below.

Cause 1 — a container of a `LINUX` task now runs on a kernel that publishes the reading
process's own status at `/proc/self/status` (`state/container_procfs.rs`), whose
`CapInh`/`CapPrm`/`CapEff`/`CapBnd`/`CapAmb` rows carry the capability set that container holds
as the hexadecimal masks `capabilities(7)` numbers — the default configuration a container
runtime provides with the container's own `linuxParameters.capabilities.drop` removed and its
`add` applied (`state/kernel_capabilities.rs::granted_capability_mask`). The file is published
per SESSION, because `/proc/self` names the process doing the reading
(`state/container_shell.rs::publish_process_status`). Beside it, a REDIRECTION written on a
compound command is now opened around the whole of it — "the redirection shall apply to the
whole compound command" — so the commands inside read the one stream it opened and write to the
file it names, and `read` walks that stream one line at a time, answering a status greater than
zero at its end (`state/container_shell/redirected_compounds.rs`). Those two together are what a
program written as `while read -r key val; do …; done < /proc/self/status` needs: before this
change the loop reached a form the session performed nothing of, so the container claimed no
exit status at all and its task never went terminal.

Cause 2 is NOT addressed: it carries none of this issue's replay keys, and the capability it
asks for — a CloudFormation-declared ASG-backed `AWS::ECS::CapacityProvider` whose instances
register as container instances and then take placements — is implemented and pinned by
`core/router/tests/all/cfn_deployed_managed_scaling_provider_acquires_its_capacity.rs` and
`core/router/tests/all/cloudformation_ec2_capacity_ecs_service_converges.rs`. Nothing refuses
the recorded chain; it does not finish inside the check's 60 s process budget. The open issues
the issue text names own that symptom.

## Description
Two net-new root causes in the ECS data plane. Both are observed as a replayed check being killed at the harness's 60s budget while blocked on an ECS read that AWS settles in seconds-to-minutes; in each case the emulator never advances the resource to the state AWS reaches, so the scenario produces no verdict at all.

Cause 1 of 2: a Fargate task registered with linuxParameters.capabilities.add never runs its containers to completion, so DescribeTasks never reports lastStatus STOPPED.
  AWS: RegisterTaskDefinition (Smithy: ECS RegisterTaskDefinition, input containerDefinitions required; errors ClientException 400, InvalidParameterException 400) accepts a FARGATE/awsvpc revision whose container carries linuxParameters.capabilities.add. Smithy KernelCapabilities$add documents "Tasks launched on Fargate only support adding the SYS_PTRACE kernel capability" and enumerates the valid values, so SYS_PTRACE is accepted and any other added capability is refused. RunTask on that accepted revision launches the task, the containers execute, and DescribeTasks (Smithy: DescribeTasks, output tasks/failures, readonly) walks the task through PROVISIONING -> PENDING -> RUNNING -> STOPPED with each container carrying its own exitCode; the granted container's effective capability set carries CAP_SYS_PTRACE and its sibling's does not. Only after that does the negative half apply: registering a FARGATE revision that adds NET_ADMIN is refused with ClientException and the message "NET_ADMIN is not allowed on Fargate." — fixed text "<capability> is not allowed on Fargate.", where the variable part is the offending capability name taken verbatim from the request's linuxParameters.capabilities.add — and the refused registration leaves no revision of that family behind (ListTaskDefinitions over ACTIVE and INACTIVE returns nothing for it).
  Emulator: the check never gets past the positive control. It polls DescribeTasks for lastStatus == STOPPED (its own budget is 600s) and is still polling when the harness kills the process at 60s. The task never goes terminal, so no container exitCode is ever produced and the whole capability contract — including the NET_ADMIN refusal and the no-stray-revision assertion that follow it — is never exercised.
  Why: a client that launches a Fargate task and waits on DescribeTasks for a terminal lastStatus (the ordinary way to run a one-shot task, and what every ECS waiter does) hangs forever. Nothing it depends on — exitCode, stoppedReason, per-container results — is ever observable, and the Fargate capability allow-list cannot be relied on either way.
  Fix: the RunTask/task-lifecycle component — the task state machine that advances a Fargate task through PROVISIONING/PENDING/RUNNING/STOPPED and records per-container exitCode, plus the RegisterTaskDefinition validation that enforces the Fargate added-capability allow-list and refuses without persisting a revision.
  Traces: failing check ecs.fargate-added-capability-other-than-sys-ptrace-rejected (verdict mismatch, "Check timed out after 60.0s").

Cause 2 of 2: a CloudFormation stack holding an ASG-backed AWS::ECS::CapacityProvider plus ClusterCapacityProviderAssociations never becomes usable, so RunTask with that capacityProviderStrategy never places a task.
  AWS: recorded behavior only for the stack-settling timings; the contract the check asserts is that after the stack reaches CREATE_COMPLETE, the ASG launches an ECS-optimized instance (AMI read from SSM /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id) that registers as an agent-connected container instance in the named cluster, and RunTask with capacityProviderStrategy naming that provider places a task on it (Smithy: RunTask returns tasks/failures; a provider that can place nothing returns a failure entry rather than placing).
  Emulator: the scenario never settles. The check is killed at the 60s harness budget with "the check timed out: its process outlived its 60s budget and was killed" — the capacity-provider-backed estate never yields a usable container instance, so the RunTask placement is never graded.
  Why: a client that provisions ECS capacity through CloudFormation and then runs tasks against that capacity provider gets a stack it can never use; RunTask with a capacityProviderStrategy neither places nor reports a placement failure, so the caller cannot tell the difference between "not ready yet" and "never will be".
  Fix: the capacity-provider/container-instance registration path — the ASG-backed provider must produce an agent-connected container instance in its associated cluster, and the RunTask placement engine must resolve capacityProviderStrategy against it (or answer a failures entry).
  Related open issues that describe a similar symptom but do NOT own this check's replay key: 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md, 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md.
  Traces: failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (verdict mismatch, "the check timed out: its process outlived its 60s budget and was killed").

## Evidence
Behavioral suite, service heading '### ecs':

[mismatch] ecs.fargate-added-capability-other-than-sys-ptrace-rejected
  Error: Check timed out after 60.0s
  Blocked in: _until(lambda: ecs.describe_tasks(cluster=cluster, tasks=[task_arn])['tasks'][0], lambda t: t.get('lastStatus') == 'STOPPED', budget_s=600.0, pause_s=2.0, what='task ran both capability probes to completion')
  Expected (AWS): the task reaches lastStatus STOPPED; containers['granted'].exitCode == 81 (CapEff holds CAP_SYS_PTRACE) and containers['plain'].exitCode == 92 (CapEff lacks it); then RegisterTaskDefinition of the same FARGATE revision with capabilities.add=['NET_ADMIN'] is refused ClientException / 'NET_ADMIN is not allowed on Fargate.' and leaves zero revisions of that family in ACTIVE or INACTIVE.
  Actual (emulator): the task never leaves a non-terminal lastStatus; no exitCode is ever produced and the refusal half of the contract is never reached.

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (AWS): the CFN stack with AWS::ECS::CapacityProvider (ASG-backed) + AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, the ASG instance registers as an agent-connected container instance in the cluster, and RunTask with that capacityProviderStrategy returns a placed task with no failures.
  Actual (emulator): the deploy-and-place sequence never settles inside the check's budget; no verdict on the placement is produced.

## Steps to Reproduce
Cause 1:
1. CreateCluster.
2. RegisterTaskDefinition: family=<f>, networkMode=awsvpc, requiresCompatibilities=[FARGATE], cpu=256, memory=512, two containers — 'plain' (essential=false) and 'granted' (essential=true, linuxParameters.capabilities.add=['SYS_PTRACE'], dependsOn plain COMPLETE) — each running a /proc/self/status CapEff probe that exits 81/82 (granted) or 91/92 (plain).
3. RunTask launchType=FARGATE count=1 with an awsvpcConfiguration naming a subnet and security group.
4. Poll DescribeTasks for lastStatus == 'STOPPED'. AWS reaches STOPPED; the emulator never does (check killed at 60s).
5. (Never reached) RegisterTaskDefinition the same revision with capabilities.add=['NET_ADMIN'] and expect ClientException 'NET_ADMIN is not allowed on Fargate.' with no revision persisted.

Cause 2:
1. GetParameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id.
2. CreateStack with an ECS cluster, an ASG-backed AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations; wait for CREATE_COMPLETE.
3. Wait for a container instance to register agent-connected in the cluster (ListContainerInstances/DescribeContainerInstances).
4. RunTask with capacityProviderStrategy naming that provider and expect a placed task. The emulator never settles; the check is killed at its 60s budget.
