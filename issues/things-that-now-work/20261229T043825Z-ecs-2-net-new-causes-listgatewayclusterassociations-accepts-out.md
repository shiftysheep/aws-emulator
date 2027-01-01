Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.gateway-cluster-associations-filter-by-cluster-and-status ecs.list-gateway-cluster-associations-rejects-malformed-inputs ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.gateway-cluster-associations-filter-by-cluster-and-status|_refusal#17|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ecs.list-gateway-cluster-associations-rejects-malformed-inputs|_refusal#22|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f98582cabf3e2d8f64ff104ca6ca7b10d33fb0d3

# ecs: 2 net-new causes — ListGatewayClusterAssociations accepts out-of-enum status filter values instead of refusing them, and a CFN-declared ASG-backed capacity provider never becomes usable for RunTask

> _Note: this issue was identified against the code base at commit `f98582cabf3e2d8f64ff104ca6ca7b10d33fb0d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayClusterAssociations

## Description
2 net-new causes, both grounded in failing behavioral checks listed under '### ecs' that the suite marked neither ALREADY FILED nor OWNED.

Cause 1 of 2: ListGatewayClusterAssociations does not validate the `status` filter against the association-status enum — a token outside the enum is silently dropped and a 200 listing is served. Failing check ids for this cause: ecs.gateway-cluster-associations-filter-by-cluster-and-status, ecs.list-gateway-cluster-associations-rejects-malformed-inputs.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): ListGatewayClusterAssociations.status targets GatewayClusterAssociationStatusList (list @length max 3, uniqueItems) whose member is the GatewayClusterAssociationStatus enum, whose complete value set is ACTIVE, DISASSOCIATING, INACTIVE; the operation's modelled errors include ClientException (httpError 400), InvalidParameterException (400), AccessDeniedException (403), UnsupportedFeatureException (400) and ServerException (500). A status filter member carrying any token outside that enum is refused with HTTP 400 and error code ClientException; the message is the fixed sentence 'Invalid status filter value: ' followed by the offending token copied verbatim from the request — the fixed text is 'Invalid status filter value: ' and the only variable part is that request-supplied token (the two checks exercise the lower-case 'active' and the wrong-domain 'PENDING'; those are the checks' values, not part of the template). Wording is recorded behavior; the enum and the error class are modelled. Valid filter values are honoured normally — both checks show ACTIVE and INACTIVE filtering against the emulator already behaves correctly, so only the refusal of an unmodelled token is missing.
Emulator: answers HTTP 200 with body {'gatewayClusterAssociations': []} (content-type application/x-amz-json-1.1, content-length 33) and emits no error code and no message at all, so the unrecognised filter token is discarded instead of refused. In the same checks the sibling refusals of the operation — a gateway ARN without a name ('InvalidParameterException', 'The gateway identifier is invalid', 400), a truncated cluster ARN ('InvalidParameterException', 'The cluster identifier is invalid', 400), an unissued nextToken ('ClientException', 'Invalid nextToken', 400) and maxResults 101 ('ClientException', 'maxResults must be between 1 and 100', 400) — are all produced correctly, so only the status-enum gate is absent.
Why:      a client that passes a mistyped, lower-cased, deprecated or wrong-domain status token gets a successful page whose contents were filtered by nothing it asked for. It concludes its filter was honoured and acts on a result set that is in fact unfiltered (or, as here, on an empty page it reads as 'no associations exist'), a silently wrong answer in place of the 400 AWS returns, which no retry or error branch can detect.
Fix:      the ListGatewayClusterAssociations handler's input validation — validate every `status` member against the GatewayClusterAssociationStatus enum and refuse the request with ClientException/HTTP 400 and the message above before any state is read or any page assembled, rather than dropping unknown members. Related open issues name the same fault elsewhere but do not carry these behavioral check keys: '20261219T053758Z-ecs-request-validation-diverges-createservice-strategy-limit-message.md' records exactly this cause for ListGatewayClusterAssociations from the WIRE corpus (fixture ecs-gateway-cluster-association-listing-refusals#task#7, token DELETED) and '20261227T122941Z-ecs-gateway-listing-operations-accept-status-filter-values.md' records it for the sibling ListGatewayRoutes and ListGateways; '20261226T051024Z-ecs-listgatewayclusterassociations-refuses-a-status-filter-at-the.md' concerns that operation's three-item list ceiling, not the enum. A shared status-filter validator across the gateway listings is likely the right shape; these two behavioral checks are the replay evidence for this operation.
Traces:   ecs.gateway-cluster-associations-filter-by-cluster-and-status (fails at list_gateway_cluster_associations(gateway=<arn>, status=['active'])), ecs.list-gateway-cluster-associations-rejects-malformed-inputs (fails at list_gateway_cluster_associations(gateway=<arn>, status=['PENDING'])).

Cause 2 of 2: a CloudFormation-declared ASG-backed ECS capacity provider never becomes usable for RunTask — the deploy → container-instance-registration → RunTask → RUNNING path never reaches an observable state and the check is killed at its budget. Failing check id for this cause: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
AWS:      recorded behavior only (the scenario spans CFN, EC2 Auto Scaling and ECS; no single model statement covers it). A stack declaring AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate with ECS_CLUSTER user data, an AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), an AWS::ECS::CapacityProvider over that ASG and AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE; the launched instance registers with the cluster, so ListContainerInstances/DescribeContainerInstances report one ACTIVE, agent-connected container instance; RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider:<name>, weight:1}]) then returns a task with no failures whose launchType is 'EC2', whose containerInstanceArn is that registered instance, and which reaches lastStatus 'RUNNING'.
Emulator: the check never completes — the replay verdict is, verbatim, 'Error: the check timed out: its process outlived its 60s budget and was killed'. The scenario is a sequence of bounded polls (up to 600 s for an ACTIVE container instance, then up to 180 s for the task to be placed), so the emulator produced none of the awaited observations before the process was killed: it leaves the sequence permanently unresolved rather than answering with a wrong value. Hypothesis (stated by neither the model nor a recording, and the verdict does not localize the stage): the ASG the capacity provider wraps never registers a container instance into the cluster, so the first wait never returns; the replay cannot distinguish that from the deploy or the RunTask placement hanging, so a fixer must re-replay the check to localize it.
Why:      every EC2-launch-type workload built the standard way — capacity declared in CloudFormation and consumed through a capacityProviderStrategy — is unusable: RunTask has no instance to place on, so a client blocks indefinitely waiting for capacity that never appears instead of getting a task or a placement failure.
Fix:      the capacity-provider / container-instance registration path in the ECS crate (the ASG-backed capacity provider's instance registration into the cluster and the RunTask placement that consumes it), together with the CloudFormation resource handlers for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations that stand it up. Several open issues already describe this same scenario from earlier runs and remain unfixed — '20261224T204232Z-ecs-runtask-with-a-capacityproviderstrategy-naming-a-cloudformation.md', '20261226T022111Z-ecs-a-cfn-declared-asg-backed-capacity-provider-125e88.md', '20261226T034355Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider.md', '20261227T032506Z-ecs-a-cfn-deployed-asg-backed-ecs-capacity.md', '20261228T162740Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider-f16917.md' and '20261228T214121Z-ecs-a-cfn-deployed-asg-backed-capacity-provider.md'; none of them carries this run's replay key, so the suite reported this check as net-new. It should be closed together with them.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Cause 1 — failing checks ecs.gateway-cluster-associations-filter-by-cluster-and-status and ecs.list-gateway-cluster-associations-rejects-malformed-inputs, both verdict [mismatch].

Detail verbatim (gateway-cluster-associations-filter-by-cluster-and-status):
  File "check_ecs_gateway_cluster_associations_filter_by_cluster_and_status.py", line 224, in run
    got = _refusal(lambda: ecs.list_gateway_cluster_associations(gateway=gateway_arn, status=["active"]))
  AssertionError: expected the call to be refused, but it succeeded: {'gatewayClusterAssociations': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  The check asserts: got == ("ClientException", "Invalid status filter value: active", 400).

Detail verbatim (list-gateway-cluster-associations-rejects-malformed-inputs):
  File "check_ecs_list_gateway_cluster_associations_rejects_malformed_inputs.py", line 236, in run
    got = _refusal(lambda: ecs.list_gateway_cluster_associations(gateway=gateway_arn, status=["PENDING"]))
  AssertionError: expected the call to be refused, but it succeeded: {'gatewayClusterAssociations': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  The check asserts: got == ("ClientException", "Invalid status filter value: PENDING", 400).

Expected vs actual: HTTP 400 / code ClientException / message 'Invalid status filter value: <token>' versus HTTP 200 with an empty gatewayClusterAssociations list and no error members. Message template: fixed text 'Invalid status filter value: ' + <the rejected token taken verbatim from the request>; 'active' and 'PENDING' are these checks' values, not part of the template.
Smithy: GatewayClusterAssociationStatus enum = [ACTIVE, DISASSOCIATING, INACTIVE]; ListGatewayClusterAssociations.status -> GatewayClusterAssociationStatusList (@length max 3, uniqueItems); errors include ClientException (httpError 400) and InvalidParameterException (400).
Both checks' other refusal legs passed against the emulator in the same run (invalid gateway ARN, truncated cluster ARN, unissued nextToken, maxResults 101), and the ACTIVE / INACTIVE / ['ACTIVE','INACTIVE'] filter listings also passed — only the out-of-enum refusal is missing.

Cause 2 — failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task, verdict [mismatch].
Detail verbatim:
  Error: the check timed out: its process outlived its 60s budget and was killed
Scenario shape (from the replayed check source): CFN stack with AWS::ECS::Cluster, AWS::IAM::Role + InstanceProfile (AmazonEC2ContainerServiceforEC2Role), AWS::EC2::LaunchTemplate (t3.micro, ECS-optimized AMI from SSM /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id, UserData writing ECS_CLUSTER), AWS::AutoScaling::AutoScalingGroup (Min 1 / Max 1 / Desired 1), AWS::ECS::CapacityProvider over that ASG and AWS::ECS::ClusterCapacityProviderAssociations; then RegisterTaskDefinition (bridge network mode, busybox 'sleep 300', memory 128) and RunTask with capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}].
Expected (AWS), in order: an ACTIVE container instance arn within 600 s; RunTask answering with no failures; the task reading launchType 'EC2', containerInstanceArn equal to the ASG-registered instance, and lastStatus 'RUNNING' within 180 s.
Actual (emulator): none of those observations arrived — the check's process outlived its 60 s budget while polling and was killed, i.e. the emulator leaves the sequence permanently unresolved rather than answering with a wrong value.

## Steps to Reproduce
Cause 1:
1. Clone the checkout and boot the emulator.
2. iam.CreateRole with an ecs.amazonaws.com trust policy; ec2.CreateVpc + two subnets in two AZs.
3. ecs.CreateGateway(name=<name>, infrastructureRoleArn=<role>, deletionProtection=false, configuration={hostSharedAlb:{scheme:'internal', networkConfiguration:{subnets:[...]}}}); keep gatewayArn.
4. ecs.CreateCluster and ecs.AssociateGatewayWithCluster(gateway=<gatewayArn>, cluster=<clusterArn>).
5. Call ecs.ListGatewayClusterAssociations(gateway=<gatewayArn>, status=['active']) and again with status=['PENDING'] — i.e. any token outside [ACTIVE, DISASSOCIATING, INACTIVE]. AWS answers HTTP 400, code ClientException, message 'Invalid status filter value: active' / 'Invalid status filter value: PENDING'; the emulator answers HTTP 200 with {'gatewayClusterAssociations': []} and no error members.
6. Confirm the valid filters still work (status=['ACTIVE'] lists the association, status=['INACTIVE'] lists none) and that the refused calls leave the association unchanged.
7. Re-replay ecs.gateway-cluster-associations-filter-by-cluster-and-status and ecs.list-gateway-cluster-associations-rejects-malformed-inputs.

Cause 2:
1. ssm.GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') for the AMI; pick a default subnet and security group.
2. cloudformation.CreateStack with AWS::ECS::Cluster, IAM role + instance profile, AWS::EC2::LaunchTemplate (UserData 'echo ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config'), AWS::AutoScaling::AutoScalingGroup (1/1/1), AWS::ECS::CapacityProvider over the ASG and AWS::ECS::ClusterCapacityProviderAssociations; wait for CREATE_COMPLETE.
3. Poll ecs.ListContainerInstances / DescribeContainerInstances on the cluster for one ACTIVE, agent-connected instance — observe that none ever registers.
4. ecs.RegisterTaskDefinition (bridge, busybox, memory 128), then ecs.RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]) and poll DescribeTasks for launchType 'EC2', the ASG instance's containerInstanceArn and lastStatus 'RUNNING' — observe that the task never becomes placed/RUNNING.
5. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (it currently exhausts its budget while polling).

## Resolution

Cause 1 — ALREADY SATISFIED by the current code base, and now pinned one step further. The code
base drifted since the commit this report names: `ListGatewayClusterAssociations` judges every
`status` entry against the statuses an association is ever in before it reads anything
(`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/ops/list_gateway_cluster_associations.rs`,
through `crate::state::gateway_status_filter_violation` and `gateway_status_filter_message`), as
the sibling `ListGateways` and `ListGatewayRoutes` listings do over their own enums. Both of this
issue's replay keys — `ecs.gateway-cluster-associations-filter-by-cluster-and-status` and
`ecs.list-gateway-cluster-associations-rejects-malformed-inputs` — PASS. What the rule did not yet
have a suite for is WHEN the judgement happens, which this report's own Fix sentence states
("before any state is read or any page assembled"):
`tests/all/gateway_status_filter_precedes_the_store.rs` now drives each of the three listings with
an unreadable status entry beside a fault only the store could have found (a `gateway` name this
account resolves nothing for, a `nextToken` the listing never minted — each first driven alone, so
every paired row carries two faults), and asserts the surface is reported identically afterwards.

Cause 2 — NOT A DEFECT OF THE CURRENT CODE BASE, and kept out of the resolution above rather than
claimed as fixed. The chain it describes is implemented and driven end to end:
`core/router/tests/all/ecs_capacity_provider_stack_is_usable_for_run_task.rs` deploys exactly this
estate (the SSM-published ECS-optimized AMI, the instance role and profile, the launch template
whose user data configures the agent, the group at desired capacity one, the
`AWS::ECS::CapacityProvider` and the `AWS::ECS::ClusterCapacityProviderAssociations`) against the
STARTED binary over its own front door, and reads back the `ACTIVE`, agent-connected container
instance, the `RunTask` answered with no failures and the task at `RUNNING` with `launchType` `EC2`
on that instance, then the stack down to `DELETE_COMPLETE`. The CloudFormation crate's
`tests/all/ecs_capacity_provider_stack_registers_its_container_instance.rs` spans ten declarations
of the same estate. The two traces `ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task` and
`ecs.e2e-daemon-instance-join-schedules-task-consequence` still end as "the check timed out: its
process outlived its 60s budget and was killed", with NOTHING graded: they report no divergent
status, error code, message or value of this emulator, they carry no `Issue-Key` line, and the
replay places no cause for them. The same two traces have ended that way across every earlier
report that listed them (see the several `issues/things-that-now-work/` reports carrying both).
