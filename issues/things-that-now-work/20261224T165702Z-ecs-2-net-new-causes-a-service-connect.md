Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.service-connect-rejects-discovery-name-taken-in-namespace ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.exec-disabled-task-session-rejected-while-enabled-streams ecs.exec-enabled-task-reports-an-execute-command-agent-on-every-container
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.service-connect-rejects-discovery-name-taken-in-namespace|_rejected#23|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: e64faf43ad29f361fe52acbaefedcf3d5c3b4045

# ecs: 2 net-new causes — a Service Connect discoveryName already taken in the namespace is accepted, and a CFN ASG-backed capacity provider never yields a container instance for RunTask

> _Note: this issue was identified against the code base at commit `e64faf43ad29f361fe52acbaefedcf3d5c3b4045`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Two net-new root causes in the ECS emulator. Neither is marked ALREADY FILED or OWNED in the replay report; the open issue 20261217T071158Z-ecs-8-net-new-causes-gateway-refusals-and.md carries the OTHER Service Connect discoveryName refusals (leading hyphen, over-64-characters, port name absent from the task definition) but not the uniqueness-within-the-namespace rule below, and 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md covers AWS::ECS::CapacityProvider under the cloudformation__ecs heading, not the ECS-side capacity registration below.

Cause 1 of 2: CreateService accepts a Service Connect discoveryName that is already a Cloud Map service in the same namespace.
AWS: Smithy ServiceConnectService.discoveryName — "The discoveryName is the name of the new Cloud Map service that Amazon ECS creates for this Amazon ECS service. This must be unique within the Cloud Map namespace." A second service whose serviceConnectConfiguration names the same namespace and reuses a discoveryName already registered there is refused with HTTP 400 and error code ClientException; recorded behavior for the message is the fixed text "SC service is already used by " followed by one variable part, the Cloud Map namespace ARN taken from the request's serviceConnectConfiguration.namespace (e.g. arn:aws:servicediscovery:<region>:<account>:namespace/<ns-id>). The refused service is not created — DescribeServices for it returns an empty services list and one failure with reason MISSING — and the namespace still lists only the first discovery name.
Emulator: HTTP 200. CreateService returns the second service fully created: {'service': {'serviceName': 'sim2real-scd2-…', 'status': 'ACTIVE', 'launchType': 'FARGATE', 'deployments': [{'id': 'ecs-svc/0000000000000000002', 'status': 'PRIMARY', …}], …}}. No ClientException, no refusal at all.
Why: a client gets two ECS services claiming the same Cloud Map discovery name in one namespace. On AWS the second CreateService fails fast and the caller renames; here it succeeds and the namespace is left with a colliding or silently overwritten registration, so name resolution between tasks points at the wrong service and the conflict is never reported.
Fix: the CreateService handler's serviceConnectConfiguration validation — resolve the namespace and check each services[].discoveryName (defaulted from portName when omitted) against the discovery names already registered in that namespace before any state is written.
Traces: ecs.service-connect-rejects-discovery-name-taken-in-namespace.

Cause 2 of 2: an ASG-backed AWS::ECS::CapacityProvider provisioned by CloudFormation never produces an ACTIVE container instance, so RunTask with that capacityProviderStrategy is never placeable.
AWS: a capacity provider whose autoScalingGroupProvider points at an ASG of ECS-optimized instances registers those instances into the named cluster; ListContainerInstances/DescribeContainerInstances report one instance with status ACTIVE, and RunTask with capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}] returns a task with no failures that reaches launchType EC2, containerInstanceArn equal to that instance and lastStatus RUNNING (Smithy: RunTask.capacityProviderStrategy / CapacityProviderStrategyItem; cluster capacity provider associations via PutClusterCapacityProviders).
Emulator: the check is killed at its 60 s process budget while polling for an ACTIVE container instance in the stack's cluster, so nothing after that point is graded — "the check timed out: its process outlived its 60s budget and was killed". Hypothesis: the ASG created by the stack never registers a container instance with the ECS cluster, so the ACTIVE-instance poll can never converge and the subsequent RunTask placement assertions are unreachable.
Why: a client that provisions EC2 capacity through a capacity provider gets a cluster that never gains capacity; every RunTask routed through that provider stays unplaced, and the emulator gives no refusal either — the call simply never settles.
Fix: the capacity-provider path that registers Auto Scaling group instances as container instances of the associated cluster (capacity provider state plus the container-instance registration it drives), and RunTask's capacityProviderStrategy placement onto those instances.
Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Cause 1 — expected: HTTP 400 ClientException "SC service is already used by arn:aws:servicediscovery:<region>:<account>:namespace/<ns-id>" (fixed text + the namespace ARN from the request), the second service absent (DescribeServices -> services=[], failures=[{reason: 'MISSING'}]) and the namespace still listing only the first discovery name. Actual: HTTP 200, the check reports "expected a refusal, but the call was accepted: {'service': {'serviceArn': 'arn:aws:ecs:us-west-2:000000000000:service/sim2real-scdc-…/sim2real-scd2-…', 'status': 'ACTIVE', 'desiredCount': 0, 'launchType': 'FARGATE', 'deployments': [{'id': 'ecs-svc/0000000000000000002', 'status': 'PRIMARY', …}]}}".
Cause 2 — expected: an ACTIVE container instance in the stack's cluster, then RunTask placing a task with launchType 'EC2' on that containerInstanceArn and lastStatus 'RUNNING'. Actual: "the check timed out: its process outlived its 60s budget and was killed" while waiting on _wait_container_instance_active for the ASG-backed provider; no container instance ever appears.

## Steps to Reproduce
Cause 1: create a Cloud Map HTTP namespace; create a cluster and an awsvpc/FARGATE task definition with a named portMapping ('api'); CreateService #1 with serviceConnectConfiguration={enabled: true, namespace: <ns-arn>, services: [{portName: 'api', discoveryName: 'catalog-x', clientAliases: [{port: 8080}]}]} and wait until Cloud Map lists 'catalog-x'; CreateService #2 in the same cluster with the SAME discoveryName and a different clientAlias port — it is accepted instead of refused with ClientException.
Cause 2: deploy a CFN stack containing AWS::ECS::Cluster, an EC2 LaunchTemplate + AutoScalingGroup, AWS::ECS::CapacityProvider (autoScalingGroupProvider) and AWS::ECS::ClusterCapacityProviderAssociations; poll ListContainerInstances/DescribeContainerInstances for an ACTIVE instance in that cluster, then RunTask with capacityProviderStrategy naming the provider — no ACTIVE container instance ever appears.
