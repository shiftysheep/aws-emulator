Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.update-gateway-without-test-traffic-rules-clears-them
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.update-gateway-without-test-traffic-rules-clears-them|run#22|AssertionError|assert cleared.get("deletionProtection") is True, (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 97dbb9bd680219eadd80c588fe257142a9942a98

# ecs: 2 net-new causes — a CFN ASG-backed capacity provider never yields a registered container instance, and UpdateGateway omitting deletionProtection leaves it off

> _Note: this issue was identified against the code base at commit `97dbb9bd680219eadd80c588fe257142a9942a98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateGateway

## Description
Two net-new root causes under the `### ecs` heading of this replay. Neither failing check carried an ALREADY FILED or an OWNED by marker, so the replay did not place either on an existing issue.

Cause 1 of 2: a CloudFormation-provisioned ASG-backed AWS::ECS::CapacityProvider never becomes usable capacity — no container instance ever registers into the stack's cluster, so RunTask with that capacityProviderStrategy is never reached and the scenario produces no verdict at all.
AWS:      recorded behavior only (no Smithy constraint governs convergence). The recording stands up a stack holding AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate over the SSM-published ECS-optimized AMI (/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id), an AWS::AutoScaling::AutoScalingGroup of one t3.micro, an AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100) and AWS::ECS::ClusterCapacityProviderAssociations binding them. The ASG instance then joins the cluster, so ListContainerInstances(cluster, status='ACTIVE') returns an ARN whose DescribeContainerInstances row reads status ACTIVE with agentConnected true; RunTask(taskDefinition=<bridge-mode family>, capacityProviderStrategy=[{capacityProvider:<name>, weight:1}]) then answers with no `failures` and the task reaches lastStatus RUNNING with launchType EC2 and containerInstanceArn equal to that instance.
Emulator: the check is killed at its budget — `the check timed out: its process outlived its 60s budget and was killed` — with nothing graded. The check's own waits (_wait_container_instance_active, cap 600 s, then _wait_task_placed) never see their condition, i.e. no ACTIVE, agent-connected container instance ever appears for the provider's ASG, so the run never gets as far as RunTask.
Why:      EC2-launch-type capacity declared through a capacity provider is unobservable. A client gets a stack that reports success over a cluster with no instances, and any RunTask/CreateService that names the provider sits in PENDING with no `failures` entry to branch on, so capacity-provider workflows stall silently instead of placing work.
Fix:      the capacity-provider reconciliation path in the ecs service — association of an ASG-backed provider with a cluster through to container-instance registration (status ACTIVE, agentConnected true), and RunTask's capacityProviderStrategy placement onto those instances.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
Related but not covering: open issue 20261219T084254Z-ecs-2-net-new-causes-listgatewayclusterassociations-never-validates.md describes this scenario in its prose and lists this check among its Issue-Trace-Ids, but it carries no replay key for it (its Issue-Key lines name only the two ListGatewayClusterAssociations checks), so the replay left this check unowned and it is still failing; 20261108T150857Z-ecs-2-net-new-causes-updatecapacityprovider-is-a.md covers UpdateCapacityProvider's own semantics, not provider-backed placement.

Cause 2 of 2: UpdateGateway treats an omitted `deletionProtection` as 'leave it off' instead of resetting the gateway to the service default, so a gateway created with deletionProtection false and then updated without that member reads back false where AWS reads back true.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models UpdateGateway.deletionProtection as BoxedBoolean, documented 'Specifies whether to enable deletion protection for the gateway. When enabled, the gateway can't be deleted.'; the operation also binds ClientException/400, GatewayNotFoundException/400, InvalidParameterException/400, AccessDeniedException/403, UnsupportedFeatureException/400 and ServerException/500. The model states no default, so the rest is recorded behavior only: UpdateGateway is a replace-style update — a member the request omits is reset to the service default, not carried over from the current gateway — and the recorded default for deletionProtection is enabled. So an UpdateGateway that carries only `infrastructureRoleArn` and `configuration` settles UPDATE_COMPLETE with DescribeGateway reporting deletionProtection true, exactly as the same update drops the omitted configuration.hostSharedAlb.testTrafficRules; a later update that explicitly sends deletionProtection=false reads back false again.
Emulator: the same update settles UPDATE_COMPLETE with the carried-over configuration applied (httpDesync strictest) and testTrafficRules correctly cleared, but DescribeGateway reports `deletionProtection` false — the value the gateway was created with — so the replay fails on `AssertionError: an update omitting deletionProtection reads it as False`.
Why:      deletion protection is a safety flag whose omission AWS resolves toward the protected state. A client that issues a partial UpdateGateway (a config-only change) believes the gateway it then reads is unprotected when AWS has protected it, and its teardown path — which must clear protection with an explicit deletionProtection=false before DeleteGateway — is skipped, so DeleteGateway is refused in the emulated world's mirror of a real account, and conversely a client relying on the omission to re-arm protection is left with an unprotected gateway.
Fix:      the UpdateGateway handler's request-to-state merge in the ecs service — omitted top-level members must be resolved to their service defaults (deletionProtection -> enabled) rather than copied from the stored gateway, the same rule the handler already applies to the nested hostSharedAlb members.
Traces:   ecs.update-gateway-without-test-traffic-rules-clears-them (the testTrafficRules half of the same check passes; only the deletionProtection assertion fails).
Related but not covering: open issues 20261217T071158Z-ecs-8-net-new-causes-gateway-refusals-and.md and 20261218T111255Z-ecs-3-net-new-causes-updategateway-answers-accessdeniedexception.md cover other UpdateGateway divergences (refusal shapes and AccessDeniedException for an absent gateway); neither carries a replay key for this check or describes the omitted-member default.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 892/1109 passed (80.4%), 155 mismatched, 62 errored, 0 skipped, bootstrap_signal false. Heading `### ecs`: 548/636 (86%), 87 failed — 85 of them marked OWNED by an existing issue and skipped; the two below carry no marker.

Cause 1:
[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (recording): ListContainerInstances(cluster, status='ACTIVE') returns the ASG instance; DescribeContainerInstances reports status ACTIVE and agentConnected true; RunTask(capacityProviderStrategy=[{capacityProvider:<name>,weight:1}]) returns a task with no `failures` that reaches lastStatus RUNNING, launchType EC2, containerInstanceArn = that instance.
  Actual: nothing graded — the container-instance wait never sees an ACTIVE, agent-connected instance, so the RunTask assertions are never reached and the process is killed at the budget.

Cause 2:
[mismatch] ecs.update-gateway-without-test-traffic-rules-clears-them
  Sequence: CreateGateway(name=<n>, infrastructureRoleArn=<role>, deletionProtection=False, configuration={hostSharedAlb:{scheme:internal, maxAlbCount:3, httpDesync:defensive, networkConfiguration:{subnets:[..],ipAddressType:ipv4}, testTrafficRules:{header:{name:'x-canary-route', values:['blue','green']}}}}) -> DescribeGateway reads ACTIVE with those testTrafficRules (passes).
  Then UpdateGateway(gateway=<arn>, infrastructureRoleArn=<role>, configuration={hostSharedAlb:{httpDesync:'strictest'}}) — deletionProtection omitted.
  expected: DescribeGateway -> status UPDATE_COMPLETE, configuration.hostSharedAlb.httpDesync 'strictest', no testTrafficRules member, deletionProtection true.
  actual:   status UPDATE_COMPLETE, httpDesync 'strictest', testTrafficRules dropped — but deletionProtection False.
  AssertionError: an update omitting deletionProtection reads it as False
  The check's next step (UpdateGateway carrying deletionProtection=False explicitly, expecting False) is never reached.
  Smithy: UpdateGateway.deletionProtection -> BoxedBoolean, no modeled default; the value names and ARNs above are this replay's, not part of any requirement.

## Steps to Reproduce
Cause 1:
1. Boot the emulator from this checkout.
2. CreateStack with AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate over the AMI read from SSM parameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id, an AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), an AWS::ECS::CapacityProvider over that ASG and AWS::ECS::ClusterCapacityProviderAssociations binding the two.
3. Poll ListContainerInstances(cluster=<ClusterName>, status='ACTIVE') and DescribeContainerInstances — observed: no instance ever appears.
4. RegisterTaskDefinition (networkMode bridge, one 128 MiB container) and RunTask(cluster, taskDefinition, capacityProviderStrategy=[{capacityProvider:<provider>, weight:1}]); poll DescribeTasks — observed: no placement; the check is killed at its budget.
5. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Cause 2:
1. Create an IAM role trusted by ecs.amazonaws.com with elasticloadbalancing/ec2 read permissions.
2. CreateGateway with deletionProtection=False and a hostSharedAlb configuration that includes testTrafficRules; wait for DescribeGateway status ACTIVE.
3. Call UpdateGateway(gateway=<arn>, infrastructureRoleArn=<role>, configuration={hostSharedAlb:{httpDesync:'strictest'}}) — omit deletionProtection entirely.
4. Poll DescribeGateway until UPDATE_COMPLETE: testTrafficRules are correctly gone and httpDesync is 'strictest', but deletionProtection reads False where AWS reads true.
5. Then call UpdateGateway again with deletionProtection=False sent explicitly and confirm it reads False — the distinction between omitted and explicitly-false is what is missing.
6. Re-replay ecs.update-gateway-without-test-traffic-rules-clears-them.

## Resolution

Cause 2 — FIXED. `UpdateGateway` now resolves an omitted `deletionProtection` to the member's own
documented service default (enabled) instead of carrying over the stored value, the same rule the
handler already applied to the members of a stated `hostSharedAlb` configuration;
`propagateTags` (whose own doc states that an omission leaves the setting unchanged) and
`infrastructureRoleArn` (no documented default, and every gateway carries one) still stand.
Pinned by `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/
gateway_update_member_defaults.rs`. The replay check
`ecs.update-gateway-without-test-traffic-rules-clears-them` passes.

Cause 1 — NOT A DEFECT OF THE CURRENT CODE BASE. The reconciliation the cause asks for — an
ASG-backed capacity provider associated with a cluster yielding `ACTIVE`, agent-connected container
instances, and `RunTask` placing an `EC2` task through that provider's strategy — is implemented
and driven end to end by `core/router/tests/all/ecs_capacity_provider_stack_is_usable_for_run_task.rs`
(the same CloudFormation estate this report describes, from the SSM-published AMI through to the
task's `containerInstanceArn`; it passes in about 3 s) and by
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/
asg_backed_provider_capacity_runs_a_task.rs`, whose table includes the row where the group's launch
configures the agent with nothing at all, so the association alone places the machine.

The two traces `ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task` and
`ecs.e2e-daemon-instance-join-schedules-task-consequence` still end as "the check timed out: its
process outlived its 60s budget and was killed", with NOTHING graded: they report no divergent
value of this emulator, carry no `Issue-Key` line, and the replay places no cause for them, so they
are kept out of the resolution above rather than claimed as fixed. The ECS surface has no
scaffolded operation left for either flow to reach, and both timed out identically before this
change, which touches only the gateway update path.
