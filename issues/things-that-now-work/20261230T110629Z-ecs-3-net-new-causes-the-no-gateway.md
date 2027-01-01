Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.create-service-gateway-connector-without-associated-gateway-rejected ecs.service-connect-discovery-name-over-64-characters-rejected ecs.service-connect-rejects-discovery-name-with-leading-hyphen ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.create-service-gateway-connector-without-associated-gateway-rejected|run#31|AssertionError|assert (code, stem) == ("InvalidParameterException", _NO_GATEWAY), (
Issue-Key: ecs.service-connect-discovery-name-over-64-characters-rejected|run#22|AssertionError|assert got == ("ClientException", _INVALID_NAME), f"refusal of a 65-character name was {got!r}"
Issue-Key: ecs.service-connect-rejects-discovery-name-with-leading-hyphen|run#22|AssertionError|assert got == _REFUSAL, f"a discoveryName starting with '-' was refused as {got!r}, expected {_REFUSAL!r}"
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 17e52263d2cd977a1ef396718a8ec776320a3040

# ecs: 3 net-new causes — the no-gateway gatewayConnectors refusal and the Service Connect discoveryName refusal are emulator-worded, and a CFN-declared ASG-backed capacity provider never becomes usable for RunTask

> _Note: this issue was identified against the code base at commit `17e52263d2cd977a1ef396718a8ec776320a3040`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Three root causes, all in the `ecs` service, grounded in the four failing behavioral checks listed under '### ecs' that the suite marks neither ALREADY FILED nor OWNED. Every other failing check under that heading is marked OWNED by an open issue and is skipped here.

=== Cause 1 of 3: CreateService's refusal of a gatewayConnectors request on a cluster with no gateway association carries emulator-authored prose instead of AWS's message, and names no cluster. Failing check id: ecs.create-service-gateway-connector-without-associated-gateway-rejected.

AWS:      CreateService with `gatewayConnectors` is refused when the target cluster has no gateway associated with it. Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): CreateService.gatewayConnectors targets GatewayConnectorList with @length max 1; CreateService's modelled errors include InvalidParameterException (client, HTTP 400, httpError defaulted) alongside ClientException, ClusterNotFoundException, NamespaceNotFoundException, UnsupportedFeatureException. The recorded behavior is error code `InvalidParameterException` with the message whose FIXED text is `gatewayConnectors were specified but no gateways are associated with cluster ` followed by the cluster the request named — the trailing whitespace-delimited token is the cluster identifier (its final '/'-separated path segment is the cluster name), which is the only VARIABLE part. The refusal must also create nothing: DescribeServices for that service name answers services=[] with one failure whose reason is `MISSING`.

Emulator: the same request is refused with the correct code `InvalidParameterException` but the message `Cannot use a gateway connector in a cluster with no active gateway association. Associate a gateway with the cluster first.` — entirely emulator-authored prose, and it never names the cluster, so the check's extraction of the trailing cluster identifier has nothing to match.

Why:      a client that matches on the refusal text (or that parses the cluster out of it to report which cluster is unassociated — CDK/CLI wrappers and the ECS gateway troubleshooting runbook do exactly this) cannot recognise or attribute the refusal. The failure looks like a different, unmodelled error class.

Fix:      the CreateService handler's gateway-connector validation in the ECS crate — emit AWS's sentence and append the cluster identifier taken from the request.

Traces:   ecs.create-service-gateway-connector-without-associated-gateway-rejected.

=== Cause 2 of 3: the Service Connect `discoveryName` validation refusal ends with the model-documentation sentence instead of AWS's refusal sentence. Failing check ids: ecs.service-connect-discovery-name-over-64-characters-rejected, ecs.service-connect-rejects-discovery-name-with-leading-hyphen.

AWS:      a serviceConnectConfiguration whose services[].discoveryName is longer than 64 characters, or starts with a hyphen, is refused with code `ClientException` (Smithy: ClientException, client error, HTTP 400, httpError defaulted; it is a modelled error of CreateService and UpdateService). Smithy ServiceConnectService.discoveryName is a plain String whose documentation states the rule (unique within the Cloud Map namespace, up to 64 characters, lowercase letters/numbers/underscores/hyphens, may not start with a hyphen) but the model carries no @length or @pattern, so the refusal text is recorded behavior: the message is one fixed sentence set with NO variable parts — `The discovery name that you provided is invalid. This must be unique within the AWS Cloud Map namespace. Up to 64 characters are allowed. The characters can include lowercase letters, numbers, underscores (_), and hyphens (-). A hyphen can\u2019t be the first character.` Note the final sentence and its U+2019 right single quotation mark; both the over-length and the leading-hyphen violation answer this identical text.

Emulator: the correct code `ClientException` is returned, but the final sentence is replaced: `... and hyphens (-). The name can't start with a hyphen.` — i.e. the emulator renders the sentence from the Smithy member DOCUMENTATION ('The name can't start with a hyphen.', ASCII apostrophe) rather than AWS's refusal wording ('A hyphen can\u2019t be the first character.'). Everything before 'hyphens (-).' matches. The same wrong tail is served for both violation classes, so one fix closes both checks.

Why:      clients and test harnesses that assert on the documented refusal text (and localisation/catalogue tooling keyed on the exact sentence) see an unrecognised message; the divergence also hides the fact that the message is a fixed, parameterless string in AWS.

Fix:      the Service Connect discoveryName validation in the ECS crate's CreateService/UpdateService validation path — use AWS's refusal sentence, not the member's documentation sentence.

Traces:   ecs.service-connect-discovery-name-over-64-characters-rejected, ecs.service-connect-rejects-discovery-name-with-leading-hyphen.

=== Cause 3 of 3: a CloudFormation-declared ASG-backed AWS::ECS::CapacityProvider plus ClusterCapacityProviderAssociations never becomes usable for RunTask — the scenario never converges and the check is killed at its budget. Failing check id: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      after a stack containing an AWS::AutoScaling::AutoScalingGroup, an AWS::ECS::CapacityProvider referencing it and an AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, the launched instance registers with the cluster so ListContainerInstances/DescribeContainerInstances report an ACTIVE container instance; RunTask with capacityProviderStrategy=[{capacityProvider:<name>, weight:1}] then returns no `failures`, and DescribeTasks reports that task with launchType `EC2`, containerInstanceArn equal to the ASG-registered instance, and lastStatus progressing to `RUNNING`. Recorded behavior only for the convergence timing; the Smithy model states the shapes but no timing.

Emulator: the check never reaches a verdict — the replay detail is, verbatim, `Error: the check timed out: its process outlived its 60s budget and was killed`. The scenario is a sequence of bounded polls (up to 600 s for an ACTIVE container instance, then up to 180 s for the task to be placed) and none of the awaited observations arrived before the process was killed, so at least one of them never becomes true. Hypothesis (stated by neither the model nor the recording): the CFN-created ASG-backed capacity provider never produces a registered, agent-connected container instance, so the wait for an ACTIVE container instance never completes and RunTask is never reached. The verdict does not say which wait expired, so a fixer must re-replay the check id to localize it.

Why:      a client that provisions ECS EC2 capacity the documented way (CFN capacity provider + cluster association) gets a cluster that never acquires capacity; RunTask with that strategy never places a task and any tool that polls for the instance or the task blocks indefinitely instead of failing fast.

Fix:      the ECS crate's capacity-provider / container-instance registration path together with the CloudFormation resource handlers for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations — a provider whose ASG has launched must yield an ACTIVE container instance in the cluster, and RunTask with that capacityProviderStrategy must place an EC2-launchType task on it.

Related open issues the suite did NOT treat as covering this failure (they describe the same scenario from earlier runs and are still unfixed; they should be closed together with this cause): 20261224T204232Z-ecs-runtask-with-a-capacityproviderstrategy-naming-a-cloudformation.md, 20261226T022111Z-ecs-a-cfn-declared-asg-backed-capacity-provider-125e88.md, 20261226T034355Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider.md, 20261227T032506Z-ecs-a-cfn-deployed-asg-backed-ecs-capacity.md, 20261228T214121Z-ecs-a-cfn-deployed-asg-backed-capacity-provider.md and the second cause of 20261229T043825Z-ecs-2-net-new-causes-listgatewayclusterassociations-accepts-out.md.

Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Cause 1 — failing check ecs.create-service-gateway-connector-without-associated-gateway-rejected, verdict [mismatch].
Detail verbatim (tail):
  assert (code, stem) == ("InvalidParameterException", _NO_GATEWAY), (
  AssertionError: a gateway connector on a cluster with no gateway answered ('InvalidParameterException', 'Cannot use a gateway connector in a cluster with no active gateway association. Associate a gateway with the cluster first.')
Expected (AWS): code 'InvalidParameterException', message 'gatewayConnectors were specified but no gateways are associated with cluster <cluster>'. Message shape: the fixed text is 'gatewayConnectors were specified but no gateways are associated with cluster '; the only variable part is the trailing cluster identifier taken from the request (the check strips it with message.rpartition(' ') and compares its last '/'-separated segment to the cluster name it created). The emulator's reply names no cluster at all.
Same request sequence: CreateCluster (no gateway associated) -> RegisterTaskDefinition (FARGATE/awsvpc, one container with portMappings name 'http') -> CreateService WITHOUT gatewayConnectors succeeds (positive control) -> the identical CreateService WITH gatewayConnectors=[{portName:'http', filters:{accessTypes:['PRIVATE']}}] must be refused as above, and DescribeServices for it must answer services=[] with failures reason 'MISSING'.

Cause 2 — failing checks ecs.service-connect-discovery-name-over-64-characters-rejected and ecs.service-connect-rejects-discovery-name-with-leading-hyphen, both [mismatch].
Detail verbatim (tails):
  AssertionError: refusal of a 65-character name was ('ClientException', "The discovery name that you provided is invalid. This must be unique within the AWS Cloud Map namespace. Up to 64 characters are allowed. The characters can include lowercase letters, numbers, underscores (_), and hyphens (-). The name can't start with a hyphen.")
  AssertionError: a discoveryName starting with '-' was refused as ('ClientException', "The discovery name that you provided is invalid. ... and hyphens (-). The name can't start with a hyphen."), expected ('ClientException', 'The discovery name that you provided is invalid. This must be unique within the AWS Cloud Map namespace. Up to 64 characters are allowed. The characters can include lowercase letters, numbers, underscores (_), and hyphens (-). A hyphen can\u2019t be the first character.')
Expected vs actual: code 'ClientException' (HTTP 400) matches in both; only the final sentence of the message diverges — expected 'A hyphen can\u2019t be the first character.' (U+2019), actual "The name can't start with a hyphen." (the Smithy member documentation's sentence, ASCII apostrophe). The message has NO variable parts; the 65-character name and the leading-hyphen name are inputs, not part of the template. The 63-character name is accepted in the same check (Cloud Map's DNS label caps a single label at 63), so the boundary itself is not what diverges.

Cause 3 — failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task, verdict [mismatch].
Detail verbatim:
  Error: the check timed out: its process outlived its 60s budget and was killed
Scenario shape (from the replayed check source): ssm.GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') -> CreateStack of a template holding an ASG, an AWS::ECS::CapacityProvider over it and AWS::ECS::ClusterCapacityProviderAssociations -> poll ListContainerInstances/DescribeContainerInstances for an ACTIVE container instance (budget up to 600 s) -> RegisterTaskDefinition (bridge, busybox, memory 128) -> RunTask(count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]) expecting no 'failures' -> poll DescribeTasks (budget up to 180 s) for launchType 'EC2', containerInstanceArn == the ASG-registered instance, lastStatus 'RUNNING' and not 'STOPPED'.
Actual: none of those observations arrived; the process was killed at its budget. No HTTP status or error code diverges — the divergence is a state that is never reached.

## Steps to Reproduce
Cause 1:
1. git_clone this checkout and boot the emulator.
2. ecs.CreateCluster(clusterName=<cluster>) and do NOT associate any gateway with it.
3. ecs.RegisterTaskDefinition(family=<f>, networkMode='awsvpc', requiresCompatibilities=['FARGATE'], cpu='256', memory='512', containerDefinitions=[{name:'web', image:<pinned image>, essential:true, portMappings:[{name:'http', containerPort:8080, protocol:'tcp', appProtocol:'http'}]}]).
4. ecs.CreateService(cluster=<cluster>, serviceName=<plain>, taskDefinition=<td>, desiredCount=0, launchType='FARGATE', networkConfiguration={awsvpcConfiguration:{subnets:[2 subnets], securityGroups:[<sg>], assignPublicIp:'DISABLED'}}) — this must succeed.
5. Repeat step 4 with a new serviceName and gatewayConnectors=[{portName:'http', filters:{accessTypes:['PRIVATE']}}]. Observe the refusal: expected InvalidParameterException with 'gatewayConnectors were specified but no gateways are associated with cluster <cluster>'; the emulator answers the 'Cannot use a gateway connector ...' prose with no cluster named.
6. ecs.DescribeServices(cluster=<cluster>, services=[<refused name>]) and confirm services=[] with one failure reason 'MISSING'.

Cause 2:
1. ecs.CreateCluster and ecs.RegisterTaskDefinition with a named portMapping, plus a Cloud Map namespace for Service Connect.
2. ecs.CreateService(..., desiredCount=0, serviceConnectConfiguration={enabled:true, namespace:<ns>, services:[{portName:'<port>', discoveryName:'<65-character name>'}]}) — observe the ClientException message.
3. Repeat with discoveryName='-<name>' (leading hyphen) — observe the same ClientException message.
4. In both cases the message must end 'A hyphen can\u2019t be the first character.'; the emulator ends "The name can't start with a hyphen.".
5. Confirm a 63-character discoveryName is still accepted.

Cause 3:
1. cloudformation.CreateStack with a template containing an AWS::AutoScaling::AutoScalingGroup (ECS-optimized AMI from ssm.GetParameter), an AWS::ECS::CapacityProvider over that ASG and AWS::ECS::ClusterCapacityProviderAssociations for the cluster; wait for CREATE_COMPLETE.
2. Poll ecs.ListContainerInstances/ecs.DescribeContainerInstances for an ACTIVE container instance in the cluster — observe that none appears.
3. ecs.RegisterTaskDefinition(networkMode='bridge', one container with memory 128) and ecs.RunTask(cluster=<cluster>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]); assert no 'failures'.
4. Poll ecs.DescribeTasks for launchType 'EC2', containerInstanceArn equal to the registered instance, lastStatus 'RUNNING'.
5. Re-replay the check id in trace_ids (it currently exhausts its 60 s budget while polling).
