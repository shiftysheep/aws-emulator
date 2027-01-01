Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-express-gateway-error-invalid-role
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-express-gateway-error-invalid-role ecs-express-gateway-error-missing-execution-role ecs-express-gateway-error-role-trust ecs-express-gateway-invalid-role-error ecs-express-gateway-service-error-paths ecs-express-gateway-service-invalid-role
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|CreateExpressGatewayService|4xx->2xx|$.service.activeConfigurations[*].ingressPaths[*].endpoint
Issue-Key: ecs|DeleteCluster|2xx->4xx|$.cluster
Issue-Key: ecs|DeleteCluster|2xx->4xx|$.clusterCount
Issue-Key: ecs|DeleteCluster|2xx->4xx|status
Issue-Related: 20261029T220901Z-ecs-express-gateway-and-daemon-operations-skip-validation.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b188f4a1b0954c29a40a760987f25eefe41e28f9

# ecs: CreateExpressGatewayService skips role validation and leaves the cluster undeletable

> _Note: this issue was identified against the code base at commit `b188f4a1b0954c29a40a760987f25eefe41e28f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExpressGatewayService

## Description
2 causes. CreateExpressGatewayService does not validate the execution/task role members at all, so a request AWS refuses is accepted and an express gateway service is minted; the cluster that service lives in then cannot be deleted. The two causes appear in one and the same fixture (ecs-express-gateway-service-error-paths), and the second is a consequence of the state the first leaves behind, but they are distinct operations and distinct replay steps.

Cause 1 of 2: CreateExpressGatewayService with a blank/absent executionRoleArn (and the other invalid-role forms in this cluster) answers HTTP 200 with a created service instead of refusing the request.
  AWS: Smithy (ecs, AmazonEC2ContainerServiceV20141113): CreateExpressGatewayService input {infrastructureRoleArn (required), executionRoleArn, serviceName, cluster, healthCheckPath, primaryContainer, taskRoleArn, networkConfiguration, cpu, memory, cpuArchitecture, scalingTarget, tags, taskDefinitionArn}, output {service: ECSExpressGatewayService}; modelled errors include InvalidParameterException (client, httpError 400) and ClientException (400). Recorded behavior: when executionRoleArn is blank the request is refused with HTTP 400, __type 'InvalidParameterException', message 'ExecutionRoleArn can not be blank.' - that message is entirely fixed text and interpolates nothing from the request or state. No service is created and the response carries no `service` member.
  Emulator: HTTP 200 - 'status: expected 400, got 200', '$.__type: missing (expected InvalidParameterException)', '$.message: missing (expected ExecutionRoleArn can not be blank.)' - and it returns a fully-formed service. Worse, the service it returns publishes an ingress endpoint on a host the emulator does not serve: the replay flags '$.service.activeConfigurations[0].ingressPaths[0].endpoint: host_not_own (expected None, got an https URL under <id>.ecs.<region>.on.aws)'. The recording expects no service and therefore no endpoint at all; the generated id and region in that URL are per-run values, the defect is that the emulator announces an address other than the one it is reached on.
  Why: a client whose template omits or blanks the execution role is told the express gateway service was created, and is handed an endpoint URL that resolves to nothing it can reach, instead of getting the parameter refusal that tells it which member to fix. Its error-handling branch for InvalidParameterException is never exercised, and it proceeds against a service AWS would never have created.
  Fix: CreateExpressGatewayService's input validation - the executionRoleArn / taskRoleArn / infrastructureRoleArn checks that must run before any service is created, raising InvalidParameterException with the fixed message above; and the endpoint the service serializer publishes, which must be a host the emulator actually serves.
  Traces: ecs-express-gateway-error-invalid-role#task#1 (6 affected steps: ecs-express-gateway-error-invalid-role#task#1, ecs-express-gateway-error-missing-execution-role#task#1, ecs-express-gateway-error-role-trust#task#2, ecs-express-gateway-invalid-role-error#task#1, ecs-express-gateway-service-error-paths#task#3, ecs-express-gateway-service-invalid-role#task#1).

Cause 2 of 2: DeleteCluster answers HTTP 400 instead of 200 with the cluster INACTIVE.
  AWS: Smithy: DeleteCluster input {cluster (required)}, output {cluster: Cluster}; modelled errors include ClusterContainsServicesException, ClusterContainsContainerInstancesException, ClusterContainsTasksException, ClusterContainsCapacityProviderException, ClusterNotFoundException and InvalidParameterException (all client, 400). Recorded behavior: deleting a cluster that holds no active service, task, container instance or capacity provider answers HTTP 200 with the cluster at status 'INACTIVE', activeServicesCount 0, pendingTasksCount 0, runningTasksCount 0, registeredContainerInstancesCount 0, capacityProviders [], defaultCapacityProviderStrategy [], statistics [] and tags []. The cluster name/ARN in the recording is that run's generated name; the requirement is the 200 with the cluster returned at INACTIVE and zeroed counts.
  Emulator: HTTP 400 with no cluster in the body - 'status: expected 400... ' reported as 'status: expected 200, got 400', '$.cluster: missing', '$.clusterCount: missing'. The refusal's __type is not carried in the replay detail.
  Why: a client (or any teardown/CloudFormation stack delete) cannot delete the cluster it created; the cluster is stuck ACTIVE forever and every subsequent run against the same cluster name collides with a resource that cannot be removed.
  Hypothesis: the cluster still holds the express gateway service that cause 1 should have refused to create (ecs-express-gateway-service-error-paths#task#3 is a member of cause 1's cluster and teardown#7 is the same fixture's DeleteCluster), so the emulator refuses the delete for a service AWS would never have created. That is a hypothesis - neither the model nor the recording states which refusal the emulator raised - so the fixer must confirm whether DeleteCluster is refusing on cluster contents or for an unrelated reason; the requirement either way is the recorded 200 with the cluster at INACTIVE.
  Fix: the DeleteCluster handler and the cluster-contents precondition it evaluates (and, via cause 1, the express-gateway service state that should never have been written).
  Traces: ecs-express-gateway-service-error-paths#teardown#7.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up true, score 96.0%, 91/2308 steps mismatched). Both clusters report owned_by [] and stub_path "".

[mismatch] CreateExpressGatewayService - fixture ecs-express-gateway-error-invalid-role, step task#1, expected 400 / actual 200 (6 affected steps):
  status: expected 400, got 200
  $.__type: missing (expected 'InvalidParameterException', got None)
  $.message: missing (expected 'ExecutionRoleArn can not be blank.', got None)
  $.service.activeConfigurations[0].ingressPaths[0].endpoint: host_not_own (expected None, got an https endpoint under <generated-id>.ecs.<region>.on.aws - a host the emulator does not serve)
  affected: ecs-express-gateway-error-invalid-role#task#1, ecs-express-gateway-error-missing-execution-role#task#1, ecs-express-gateway-error-role-trust#task#2, ecs-express-gateway-invalid-role-error#task#1, ecs-express-gateway-service-error-paths#task#3, ecs-express-gateway-service-invalid-role#task#1

[mismatch] DeleteCluster - fixture ecs-express-gateway-service-error-paths, step teardown#7, expected 200 / actual 400:
  status: expected 200, got 400
  $.cluster: missing (expected the cluster at status 'INACTIVE' with activeServicesCount 0, pendingTasksCount 0, runningTasksCount 0, registeredContainerInstancesCount 0, capacityProviders [], defaultCapacityProviderStrategy [], statistics [], settings [{containerInsights: disabled}], tags [], got None)
  $.clusterCount: missing

Model basis: smithy_query on the ECS model - CreateExpressGatewayService input carries executionRoleArn/taskRoleArn/infrastructureRoleArn(required) and models InvalidParameterException at httpError 400; DeleteCluster {cluster(required)} -> {cluster} models ClusterContainsServicesException / ClusterContainsTasksException / ClusterContainsContainerInstancesException / ClusterContainsCapacityProviderException alongside InvalidParameterException, all client 400.

## Steps to Reproduce
1. Replay fixture ecs-express-gateway-error-invalid-role, step task#1: CreateExpressGatewayService with a blank executionRoleArn returns HTTP 200 with a created service (and an ingress endpoint on an unserved *.ecs.<region>.on.aws host) instead of HTTP 400 InvalidParameterException 'ExecutionRoleArn can not be blank.'.
2. Re-run the other members of that cluster to confirm the whole invalid-role family: ecs-express-gateway-error-missing-execution-role#task#1, ecs-express-gateway-error-role-trust#task#2, ecs-express-gateway-invalid-role-error#task#1, ecs-express-gateway-service-error-paths#task#3, ecs-express-gateway-service-invalid-role#task#1.
3. Replay fixture ecs-express-gateway-service-error-paths through its teardown, step teardown#7: DeleteCluster on the fixture's cluster returns HTTP 400 with no cluster body instead of HTTP 200 with the cluster at status 'INACTIVE' and zeroed counts.
4. By hand: CreateCluster, CreateExpressGatewayService(cluster, infrastructureRoleArn=<valid>, executionRoleArn='') -> expect 400 InvalidParameterException 'ExecutionRoleArn can not be blank.'; then DeleteCluster on the empty cluster -> expect 200 with status INACTIVE.
