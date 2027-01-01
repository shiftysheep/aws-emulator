Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.m5-large-trunked-host-places-ten-awsvpc-tasks-and-refuses-the-eleventh ecs.m5-xlarge-trunked-host-places-twenty-awsvpc-tasks-and-refuses-the-twenty-first ecs.m5d-16xlarge-without-trunking-places-fourteen-awsvpc-tasks-and-rejects-the-fifteenth ecs.run-task-member-of-refusal-names-each-instance-with-its-own-reason ecs.start-task-reports-resource-memory-for-the-full-instance-beside-a-task-on-the-free-one ecs.explicit-shared-isolation-narrows-compatibility-and-fargate-service-rejected ecs.fargate-service-spreads-its-tasks-one-per-availability-zone-of-its-subnets ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance ecs.start-dependency-lets-the-dependent-run-beside-a-dependency-that-never-exits ecs.start-timeout-expiry-keeps-the-dependent-container-from-starting ecs.update-task-protection-refused-while-protected-task-blocks-deployment ecs.update-container-agent-on-al2-arm64-instance-rejected ecs.update-container-agent-on-a-windows-instance-rejected ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.m5-large-trunked-host-places-ten-awsvpc-tasks-and-refuses-the-eleventh|_host_role#16|AssertionError|assert (put["name"], put["value"], put["principalArn"]) == ("awsvpcTrunking", value, role_arn), (
Issue-Key: ecs.m5-xlarge-trunked-host-places-twenty-awsvpc-tasks-and-refuses-the-twenty-first|_host_role#16|AssertionError|assert (put["name"], put["value"], put["principalArn"]) == ("awsvpcTrunking", value, role_arn), (
Issue-Key: ecs.m5d-16xlarge-without-trunking-places-fourteen-awsvpc-tasks-and-rejects-the-fifteenth|_pin_trunking_off#6|AssertionError|assert (got["name"], got["value"], got["principalArn"]) == ("awsvpcTrunking", "disabled", role_arn), (
Issue-Key: ecs.run-task-member-of-refusal-names-each-instance-with-its-own-reason|run#21|AssertionError|assert sorted(refused["failures"], key=lambda f: f.get("arn", "")) == sorted(expected, key=lambda f: f["arn"]), (
Issue-Key: ecs.start-task-reports-resource-memory-for-the-full-instance-beside-a-task-on-the-free-one|run#19|AssertionError|assert mixed["failures"] == [_short_of(second_arn, wanted, left_on_second)], (
Issue-Key: ecs.explicit-shared-isolation-narrows-compatibility-and-fargate-service-rejected|run#28|AssertionError|assert second["compatibilities"] == ["MANAGED_INSTANCES"], (
Issue-Key: ecs.fargate-service-spreads-its-tasks-one-per-availability-zone-of-its-subnets|run#19|AssertionError|assert sorted(placed) == sorted(set(zones.values())), (
Issue-Key: ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance|_wait_for#36|AssertionError|raise AssertionError(f"{what} not reached within {budget:.0f}s; last read {value!r}")
Issue-Key: ecs.start-dependency-lets-the-dependent-run-beside-a-dependency-that-never-exits|run#25|AssertionError|assert sidecar.get("exitCode") == _KILLED_EXIT, (
Issue-Key: ecs.start-timeout-expiry-keeps-the-dependent-container-from-starting|run#26|AssertionError|assert slow_gate.get("lastStatus") == "STOPPED" and slow_gate.get("exitCode") == _KILLED_EXIT, (
Issue-Key: ecs.update-task-protection-refused-while-protected-task-blocks-deployment|run#30|AssertionError|assert blocked is not None and blocked["failures"], (
Issue-Key: ecs.update-container-agent-on-al2-arm64-instance-rejected|run#45|AssertionError|assert got_x86 == current, (
Issue-Key: ecs.update-container-agent-on-a-windows-instance-rejected|_wait_for#19|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 6dd8c415b7c6c1662cda403bd0952b754e616442

# ecs: 9 net-new causes — PutAccountSetting ignores principalArn, RunTask/StartTask failures omit detail, SHARED isolation does not narrow compatibilities, no AZ spread, FARGATE-only revision placed on EC2, kill exit code 143, UpdateTaskProtection never blocks, UpdateContainerAgent never refuses, ASG capacity provider still never usable

> _Note: this issue was identified against the code base at commit `6dd8c415b7c6c1662cda403bd0952b754e616442`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Nine net-new root causes under the `### ecs` heading of this replay, in the account-setting, placement, task-lifecycle and container-agent planes. None of the listed failing checks carried an ALREADY FILED or an OWNED by marker.

=== Cause 1 of 9: PutAccountSetting ignores principalArn — the setting is recorded against the calling identity instead of the named principal. Failing checks: ecs.m5-large-trunked-host-places-ten-awsvpc-tasks-and-refuses-the-eleventh, ecs.m5-xlarge-trunked-host-places-twenty-awsvpc-tasks-and-refuses-the-twenty-first, ecs.m5d-16xlarge-without-trunking-places-fourteen-awsvpc-tasks-and-rejects-the-fifteenth.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models PutAccountSetting{name: SettingName required, value: String required, principalArn: String} -> {setting: Setting}; Setting.principalArn is documented as "The ARN of the principal. It can be a user, role, or the root user. If this field is omitted, the authenticated user is assumed", and Setting.type (SettingType) says whether AWS or the user manages it. Recorded behavior: PutAccountSetting(name='awsvpcTrunking', value='enabled'|'disabled', principalArn=<the container-instance role's ARN>) answers a Setting whose principalArn IS that role ARN (and whose type reflects a role, not the caller), so the opt-in applies to the instance role the ECS agent assumes — which is what turns ENI trunking on for instances launched with that role.
Emulator: the answer comes back as {'name': 'awsvpcTrunking', 'value': 'enabled', 'principalArn': 'arn:<partition>:iam::<account>:user/emulator', 'type': 'user'} — the request's principalArn is dropped and the setting is attributed to the authenticated caller. All three checks die here, in setup, before any task placement is attempted, so the per-instance-type awsvpc density limits those checks exist to verify are not graded at all.
Why:      awsvpcTrunking is only meaningful per principal: the account root/user setting does not govern instances whose agent assumes a different role. A client that opts a specific instance role in cannot verify the opt-in (the read-back names the wrong principal), and anything that opts in per role — the documented way to enable trunking for one fleet and not another — is silently a no-op.
Fix:      the PutAccountSetting handler and the account-setting state in the ecs service — key stored settings by (principalArn, name), defaulting to the caller only when principalArn is omitted, and echo the stored principal and its type in the Setting.
Traces:   the three checks above; each fails on the same assertion over the PutAccountSetting response.

=== Cause 2 of 9: RunTask/StartTask failures[] entries omit the modeled `detail` member and mis-attribute the reasons. Failing checks: ecs.run-task-member-of-refusal-names-each-instance-with-its-own-reason, ecs.start-task-reports-resource-memory-for-the-full-instance-beside-a-task-on-the-free-one.
AWS:      Smithy models Failure{arn, reason, detail} — `detail` is "The details of the failure" — and both RunTask and StartTask return failures: Failures. Recorded behavior: an instance that cannot take the task because its memory is reserved yields {arn: <container-instance ARN with no cluster segment>, reason: 'RESOURCE:MEMORY', detail: 'Insufficient memory available (<requested> requested, <available> available).'} — the fixed text is `Insufficient memory available (` / ` requested, ` / ` available).` and the two numbers are the task's requested MiB and the instance's remaining MiB — and an instance excluded by a memberOf placement constraint yields {arn: ..., reason: 'MemberOf placement constraint unsatisfied.', detail: 'MemberOf placement constraint unsatisfied.'}. Each failure is attributed to the instance it belongs to: the attributed instance holding the filler task reports RESOURCE:MEMORY, the instance lacking the attribute reports the unsatisfied constraint.
Emulator: every failures[] entry carries only {arn, reason} — the `detail` member is absent on both the RESOURCE:MEMORY and the constraint entry — and in the memberOf case the two reasons are attached to the wrong instances (the attributed instance, which is the one whose memory the filler reserved, reports 'MemberOf placement constraint unsatisfied.' while the other reports 'RESOURCE:MEMORY').
Why:      `detail` is where the numbers live; without it a client cannot tell how much memory was short, and scale-out logic that reads the shortfall has nothing to read. The swapped attribution is worse: it blames the wrong container instance, so remediation (draining, resizing, fixing attributes) is applied to a healthy host.
Fix:      the RunTask/StartTask placement-failure construction in the ecs service — populate Failure.detail for every rejection reason and attribute each reason to the instance that produced it.
Traces:   the two checks above.

=== Cause 3 of 9: trustedExecutionConfiguration isolationMode SHARED does not narrow the derived compatibilities. Failing check: ecs.explicit-shared-isolation-narrows-compatibility-and-fargate-service-rejected.
AWS:      Smithy models RegisterTaskDefinition.trustedExecutionConfiguration: TrustedExecutionConfiguration and TaskDefinition.compatibilities: CompatibilityList (derived, not echoed from requiresCompatibilities). Recorded behavior: a revision that declares no trustedExecutionConfiguration derives compatibilities {EC2, FARGATE, MANAGED_INSTANCES}; the identical revision that declares trustedExecutionConfiguration={'isolationMode': 'SHARED'} stores that configuration and derives compatibilities EXACTLY ['MANAGED_INSTANCES'], and a FARGATE-requiring registration naming SHARED is refused with ClientException `Fargate compatible task definitions do not support trustedExecutionConfiguration`.
Emulator: the SHARED revision derives ['EC2', 'FARGATE', 'MANAGED_INSTANCES'] — the same list as the plain revision; the isolation mode does not restrict the launch types at all.
Why:      compatibilities is the field every client and console reads to decide where a revision can run. Reporting FARGATE and EC2 for a shared-isolation revision invites a launch AWS refuses, and it hides the whole point of the isolation mode.
Fix:      the task-definition compatibility derivation in the ecs service — when trustedExecutionConfiguration.isolationMode is SHARED, derive MANAGED_INSTANCES only.
Traces:   ecs.explicit-shared-isolation-narrows-compatibility-and-fargate-service-rejected.

=== Cause 4 of 9: a Fargate service does not spread its tasks across the availability zones of its subnets. Failing check: ecs.fargate-service-spreads-its-tasks-one-per-availability-zone-of-its-subnets.
AWS:      recorded behavior only (the model carries no placement trait for this; AWS documents that Fargate services balance tasks across the AZs of the subnets in their awsvpcConfiguration). Recorded behavior: a desiredCount=2 Fargate service whose networkConfiguration names one subnet in each of two zones places one task in each zone — the two tasks' availabilityZone values are the two distinct zones of the subnets.
Emulator: both tasks are placed in the SAME zone ('us-west-2a', 'us-west-2a') although the service's subnets span two.
Why:      zone spread is the only thing making a two-task service survive a zone impairment; a client that asserts its service is multi-AZ (directly, or through an availabilityZoneRebalancing/placement expectation) is told it is, while every task sits in one zone.
Fix:      the Fargate task placement in the ecs service — distribute tasks across the distinct availability zones of the service's configured subnets instead of always choosing the first.
Traces:   ecs.fargate-service-spreads-its-tasks-one-per-availability-zone-of-its-subnets.

=== Cause 5 of 9: StartTask of a FARGATE-only revision onto an EC2 container instance is accepted and the task never settles. Failing check: ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance.
AWS:      Smithy models StartTask{containerInstances required, taskDefinition required} with InvalidParameterException and the failures[] list. Recorded behavior: starting a revision whose requiresCompatibilities is FARGATE-only directly on an EC2 container instance does not yield a running task — the attempt reaches a terminal outcome (the task stops, so a poller sees lastStatus STOPPED with its stop reason) rather than hanging.
Emulator: the task is accepted onto the EC2 instance with launchType 'EC2' and then never leaves provisioning: the poll reads lastStatus 'PROVISIONING', the container 'PENDING' and the ENI attachment 'ATTACHING' until the check's budget expires. Nothing refuses it and nothing stops it.
Why:      an incompatible launch is neither rejected nor terminated, so a client waiting on either outcome (a failure entry, or a STOPPED task with a reason) waits forever; worse, the emulator reports a FARGATE-only revision as having been placed on EC2 hardware, which AWS does not allow.
Fix:      the StartTask placement path and the task state machine in the ecs service — either refuse the incompatible revision up front or drive the task to STOPPED with its stop reason instead of leaving it PROVISIONING.
Traces:   ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance.

=== Cause 6 of 9: a container that ignores SIGTERM and is killed past its stop timeout reports exitCode 143 instead of 137. Failing checks: ecs.start-dependency-lets-the-dependent-run-beside-a-dependency-that-never-exits, ecs.start-timeout-expiry-keeps-the-dependent-container-from-starting.
AWS:      recorded behavior only (Smithy models Container.exitCode: BoxedInteger with no constraint). Recorded behavior: when a task stops, a container that does not exit on SIGTERM within its stopTimeout is SIGKILLed and reports exitCode 137 (128 + SIGKILL/9); 143 (128 + SIGTERM/15) is the code of a container that DID exit on the term signal.
Emulator: both checks read exitCode 143 on a container whose command is a shell sleeping for 600 s and ignoring SIGTERM — the emulator reports a graceful SIGTERM exit for a container that could not have taken one, i.e. the stop path never escalates to SIGKILL and simply stamps 143.
Why:      143 and 137 are how operators distinguish a clean shutdown from a forced kill. Reporting 143 for every stop hides every container that is failing to honour SIGTERM, which is precisely the condition stopTimeout tuning exists to find; alarms and dashboards keyed on 137 never fire.
Fix:      the task-stop/container-kill path in the ecs service — honour stopTimeout, escalate to SIGKILL and record exitCode 137 for containers that do not exit on the term signal.
Traces:   the two checks above.

=== Cause 7 of 9: UpdateTaskProtection never reports a protected task that is blocking a deployment. Failing check: ecs.update-task-protection-refused-while-protected-task-blocks-deployment.
AWS:      Smithy models UpdateTaskProtection{cluster required, tasks required, protectionEnabled required, expiresInMinutes} -> {protectedTasks, failures: Failures}, with Failure{arn, reason, detail}. Recorded behavior: while a protected task is holding up a service deployment, the call reports that task in failures[] (with its reason) rather than silently confirming the protection, so a client can see WHICH task is parking the rollout.
Emulator: every call answers {'protected': 1, 'failures': []} — the protected count is reported and failures[] is always empty, so the blocking task is never named (the check polled three times and saw an empty failures list each time).
Why:      the whole point of the failures list here is to identify the task preventing the deployment from completing; with it always empty, a client sees a healthy response while the rollout is stuck indefinitely and has nothing to act on.
Fix:      the UpdateTaskProtection handler in the ecs service — cross-check the named tasks against in-flight deployments and emit the blocking task in failures[] with its reason and detail.
Traces:   ecs.update-task-protection-refused-while-protected-task-blocks-deployment.

=== Cause 8 of 9: UpdateContainerAgent accepts every request — it never answers NoUpdateAvailableException (nor the platform refusal). Failing checks: ecs.update-container-agent-on-al2-arm64-instance-rejected, ecs.update-container-agent-on-a-windows-instance-rejected.
AWS:      Smithy models UpdateContainerAgent{cluster, containerInstance required} -> {containerInstance} with errors ClientException, ClusterNotFoundException, InvalidParameterException, MissingVersionException, NoUpdateAvailableException and UpdateInProgressException (all client 400). Recorded behavior: an instance that is already running the recommended agent is refused with HTTP 400 NoUpdateAvailableException and the message `There is no update available for your container agent.` — entirely fixed text — and the agent update is likewise refused on platforms where it is not supported, rather than being accepted; an accepted update is the one case that answers 200 with agentUpdateStatus PENDING.
Emulator: the x86_64 Amazon Linux 2 instance already on the recommended agent answers accepted/`PENDING` instead of NoUpdateAvailableException, i.e. the handler reports an update as started for every instance regardless of its current agent version or its platform. The Windows-instance check never reaches its assertion within the replay budget, consistent with the same handler never producing a refusal to observe.
Why:      NoUpdateAvailableException is the normal answer for a fleet that is up to date; an emulator that always reports PENDING makes every agent-update loop believe an update is in flight, so clients poll for an agentUpdateStatus transition that will never be meaningful and cannot distinguish 'already current' from 'updating'.
Fix:      the UpdateContainerAgent handler in the ecs service — compare the instance's registered agent version (and its platform) against the recommended one and raise NoUpdateAvailableException with AWS's sentence when there is nothing to do.
Traces:   the two checks above; ecs.update-container-agent-on-a-windows-instance-rejected is reported as a timeout, so its platform refusal should be re-confirmed once the handler can refuse at all.

=== Cause 9 of 9: a CloudFormation-provisioned, ASG-backed ECS capacity provider is still never usable for RunTask. Failing check: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
AWS:      Smithy models RunTask.capacityProviderStrategy: CapacityProviderStrategy with ClusterNotFoundException/InvalidParameterException/UnsupportedFeatureException and a tasks/failures response; the rest is recorded behavior only — a stack declaring AWS::ECS::CapacityProvider over an Auto Scaling group together with AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, the ASG brings up an ECS-optimized instance that registers as a container instance in the named cluster, and RunTask with a capacityProviderStrategy naming that provider returns a task with no failures, placed on an instance from that ASG.
Emulator: the scenario never converges — the check is killed when its process outlives the 60 s replay budget, with no task placed. NOTE: this exact check was carried by the now-resolved issue 20261226T180919Z-ecs-7-net-new-causes-continueservicedeployment-refuses-a (its Cause 7, "an ASG-backed capacity-provider RunTask that never converges"); that issue is resolved, so this failure is unowned, and the behaviour it described is unchanged. This is not a refusal, so it is filed as a recurrence rather than a reopened refusal.
Why:      the capacity provider is the only supported way to give an ECS cluster auto-scaled EC2 capacity; if a CFN-provisioned provider never becomes usable, no EC2-capacity stack can be validated against the emulator at all, and the failure mode is a hang rather than an error, which costs a client its whole budget.
Fix:      the capacity-provider/ASG integration in the ecs service (provider status transition, the ASG-to-container-instance registration, and the RunTask capacityProviderStrategy placement path) — make the provider reach ACTIVE with a registered container instance so RunTask places, or fail the call so a client gets a verdict.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Cause 1 — [mismatch] on all three trunking checks, in _host_role/_pin_trunking_off, asserting (name, value, principalArn) == ('awsvpcTrunking', <value>, <role ARN>):
  actual:   {'name': 'awsvpcTrunking', 'value': 'enabled', 'principalArn': 'arn:aws:iam::000000000000:user/emulator', 'type': 'user'}
  AssertionError: the role's own setting came back as {...principalArn 'user/emulator'...}  (m5.large, m5.xlarge)
  AssertionError: PutAccountSetting as the host role set 'awsvpcTrunking'='disabled'; expected awsvpcTrunking=disabled on the host role itself  (m5d.16xlarge)
  Smithy: PutAccountSetting.principalArn: String; Setting.principalArn doc "The ARN of the principal... If this field is omitted, the authenticated user is assumed."

Cause 2 — [mismatch] ecs.run-task-member-of-refusal-names-each-instance-with-its-own-reason
  expected: [{'arn': <attributed instance>, 'reason': 'RESOURCE:MEMORY', 'detail': 'Insufficient memory available (<requested> requested, <available> available).'}, {'arn': <other instance>, 'reason': 'MemberOf placement constraint unsatisfied.', 'detail': 'MemberOf placement constraint unsatisfied.'}]
  actual:   [{'arn': '...container-instance/...0001', 'reason': 'MemberOf placement constraint unsatisfied.'}, {'arn': '...container-instance/...0002', 'reason': 'RESOURCE:MEMORY'}]  — no detail on either entry, and the reasons on the opposite instances
  [mismatch] ecs.start-task-reports-resource-memory-for-the-full-instance-beside-a-task-on-the-free-one
  expected: [{'arn': <reserved instance>, 'reason': 'RESOURCE:MEMORY', 'detail': 'Insufficient memory available (<requested> requested, <available> available).'}]
  actual:   [{'arn': '...container-instance/...0002', 'reason': 'RESOURCE:MEMORY'}]  — detail absent
  Smithy: Failure{arn, reason, detail}; detail doc "The details of the failure."

Cause 3 — [mismatch] ecs.explicit-shared-isolation-narrows-compatibility-and-fargate-service-rejected
  expected: revision 2 compatibilities == ['MANAGED_INSTANCES'] (revision 1, with no trustedExecutionConfiguration, derives {EC2, FARGATE, MANAGED_INSTANCES})
  actual:   AssertionError: revision 2 derived ['EC2', 'FARGATE', 'MANAGED_INSTANCES'], expected only MANAGED_INSTANCES

Cause 4 — [mismatch] ecs.fargate-service-spreads-its-tasks-one-per-availability-zone-of-its-subnets
  AssertionError: the two tasks must be spread one per zone ['us-west-2a', 'us-west-2b'], placed in ['us-west-2a', 'us-west-2a']  (the zone names are this environment's; the requirement is one task per distinct zone of the service's subnets)

Cause 5 — [mismatch] ecs.start-task-places-a-fargate-only-revision-on-an-ec2-container-instance
  AssertionError: the started task stopped not reached ...; last read lastStatus 'PROVISIONING', launchType 'EC2', containers[0] lastStatus 'PENDING', attachments[0] status 'ATTACHING'

Cause 6 — [mismatch] ecs.start-dependency-lets-the-dependent-run-beside-a-dependency-that-never-exits
  expected exitCode 137 for the sidecar still sleeping when the task stopped; actual 'exitCode': 143, lastStatus 'STOPPED'
  [mismatch] ecs.start-timeout-expiry-keeps-the-dependent-container-from-starting
  expected exitCode 137 for the 'gate' container; actual 'exitCode': 143, lastStatus 'STOPPED'

Cause 7 — [mismatch] ecs.update-task-protection-refused-while-protected-task-blocks-deployment
  AssertionError: UpdateTaskProtection never reported the task blocking the deployment: [{'protected': 1, 'failures': []}, {'protected': 1, 'failures': []}, {'protected': 1, 'failures': []}]

Cause 8 — [mismatch] ecs.update-container-agent-on-al2-arm64-instance-rejected
  AssertionError: the x86_64 Amazon Linux 2 instance, already on the recommended agent, answered ('accepted', 'PENDING') instead of ('NoUpdateAvailableException', 'There is no update available for your container agent.')
  [mismatch] ecs.update-container-agent-on-a-windows-instance-rejected — Check timed out after 60.0s
  Smithy: UpdateContainerAgent errors include NoUpdateAvailableException (client, 400).

Cause 9 — [mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed (no task placed). Same symptom as Cause 7 of the resolved issue 20261226T180919Z-ecs-7-net-new-causes-continueservicedeployment-refuses-a.

## Steps to Reproduce
1. Cause 1: create an IAM role for the container agent; PutAccountSetting(name='awsvpcTrunking', value='enabled', principalArn=<that role's ARN>) -> the returned Setting must carry principalArn == that role ARN (not the caller), and ListAccountSettings(principalArn=<role>) must report it; repeat with value='disabled'. Then re-replay the three trunking checks, which continue into the per-instance-type awsvpc density assertions.
2. Cause 2: cluster + two registered container instances, one carrying a custom attribute; place a filler task on the attributed instance so its remaining memory is below the next task's request; RunTask(count=1, placementConstraints=[{type:'memberOf', expression:"attribute:<k> == gold"}]) -> tasks == [] and failures must contain BOTH entries with `detail` populated, the RESOURCE:MEMORY one on the attributed instance. Same for StartTask(containerInstances=[<reserved>, <free>]).
3. Cause 3: RegisterTaskDefinition twice (identical bodies) — once plain, once with trustedExecutionConfiguration={'isolationMode':'SHARED'} -> compatibilities must be {EC2,FARGATE,MANAGED_INSTANCES} and ['MANAGED_INSTANCES'] respectively.
4. Cause 4: CreateService(launchType='FARGATE', desiredCount=2, networkConfiguration.awsvpcConfiguration.subnets=[<subnet in AZ a>, <subnet in AZ b>]) -> DescribeTasks of the two tasks must report two distinct availabilityZone values.
5. Cause 5: register a FARGATE-only revision; register an EC2 container instance in the cluster; StartTask(containerInstances=[<that instance>], taskDefinition=<FARGATE-only revision>) -> the attempt must reach a terminal verdict (a failures[] entry, or a task that becomes STOPPED with its stop reason) and must not sit in PROVISIONING.
6. Cause 6: run a task whose non-essential container is `sh -c 'sleep 600'` trapping/ignoring SIGTERM; StopTask and wait past stopTimeout -> DescribeTasks must report that container exitCode 137.
7. Cause 7: a service with a protected task that blocks a rollout; UpdateTaskProtection(cluster, tasks=[<task>], protectionEnabled=true) -> failures[] must name the blocking task.
8. Cause 8: register a container instance running the recommended agent version; UpdateContainerAgent(cluster, containerInstance=<it>) -> expect 400 NoUpdateAvailableException 'There is no update available for your container agent.'; repeat on a Windows ECS-optimized instance and expect its own refusal rather than an accepted PENDING.
9. Cause 9: CreateStack with AWS::ECS::Cluster + AWS::AutoScaling::AutoScalingGroup + AWS::ECS::CapacityProvider + AWS::ECS::ClusterCapacityProviderAssociations -> CREATE_COMPLETE, DescribeCapacityProviders ACTIVE, ListContainerInstances shows the ASG instance, then RunTask(capacityProviderStrategy=[{capacityProvider:<it>, weight:1}]) -> one task, failures == [].
10. Re-replay every check listed in trace_ids.
