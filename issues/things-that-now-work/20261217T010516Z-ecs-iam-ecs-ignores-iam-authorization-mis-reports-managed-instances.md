Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__iam.create-cluster-with-a-request-tag-outside-the-condition-rejected ecs__iam.list-clusters-under-a-cluster-arn-scoped-grant-rejected ecs__iam.managed-instances-launch-template-empty-instance-profile-rejected ecs__iam.managed-instances-launch-template-without-instance-profile-rejected ecs__iam.managed-instances-provider-without-infrastructure-role-rejected ecs__iam.run-task-without-pass-role-on-its-task-role-rejected ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected
Issue-Key: ecs__iam.create-cluster-with-a-request-tag-outside-the-condition-rejected|_retry_denied#20|Timeout|time.sleep(pause)
Issue-Key: ecs__iam.list-clusters-under-a-cluster-arn-scoped-grant-rejected|_refusal#29|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ecs__iam.managed-instances-launch-template-empty-instance-profile-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ecs__iam.managed-instances-launch-template-without-instance-profile-rejected|run#15|AssertionError|assert got == ("ClientException", "Managed Instances capacity provider must specify an instance profile."), (
Issue-Key: ecs__iam.managed-instances-provider-without-infrastructure-role-rejected|run#14|AssertionError|assert got == ("InvalidParameterException",
Issue-Key: ecs__iam.run-task-without-pass-role-on-its-task-role-rejected|_refused#34|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Key: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# ECS ignores IAM authorization, mis-reports managed-instances capacity provider validation, and accepts a volume role absent from IAM

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListClusters

## Description
Three net-new root causes in ECS.

Cause 1 of 3: ECS operations are served without evaluating the caller's identity policy, including request-tag conditions and iam:PassRole.
AWS: CreateCluster with a request tag outside an `aws:RequestTag/<key>` condition, ListClusters under a grant scoped to a single cluster ARN, and RunTask whose task definition names a task role the caller may not pass are each refused with HTTP 403 and error code AccessDeniedException, message of the form `User: <caller-arn> is not authorized to perform: <ecs:Action|iam:PassRole> on resource: <resource-arn> because no identity-based policy allows the <action> action` (fixed text as quoted; caller ARN, action and resource come from the request). Smithy (ecs): these operations model AccessDeniedException, so the shape is modeled; the wording is recorded behavior only.
Emulator: each is served. ListClusters answers HTTP 200 with the cluster ARNs, RunTask answers HTTP 200 with a task in `PROVISIONING`, and the CreateCluster request-tag leg never produces a refusal at all (its check is killed at the 60s budget).
Why: ABAC and least privilege over ECS give no isolation on the emulator, and RunTask becomes an unconditional way to assume any task role in the account.
Fix: the authorization step of the ecs CreateCluster, ListClusters and RunTask handlers (including request-tag context and iam:PassRole on taskRoleArn/executionRoleArn).
Traces: ecs__iam.create-cluster-with-a-request-tag-outside-the-condition-rejected, ecs__iam.list-clusters-under-a-cluster-arn-scoped-grant-rejected, ecs__iam.run-task-without-pass-role-on-its-task-role-rejected.

Cause 2 of 3: CreateCapacityProvider's managed-instances validation uses the wrong code and message, and accepts an empty instance-profile ARN.
AWS, three legs of one validation surface: (a) a managedInstancesProvider whose instanceLaunchTemplate omits `ec2InstanceProfileArn` is refused with error code `ClientException` and the message `Managed Instances capacity provider must specify an instance profile.` (fixed text exactly as quoted, no request values); (b) a managedInstancesProvider with no `infrastructureRoleArn` is refused with error code `InvalidParameterException` and the message `Empty infrastructureRoleArn. Please provide valid input for Managed Instances Provider` (fixed text exactly as quoted); (c) an `ec2InstanceProfileArn` present but empty is likewise refused and no provider is created. Smithy (ecs) confirms CreateCapacityProvider models both ClientException and InvalidParameterException (HTTP 400) and that the managedInstancesProvider members are NOT `required` in the model, so these are service-side semantic checks.
Emulator: (a) answers `InvalidParameterException` with the framework message `1 validation error detected: Value null at 'managedInstancesProvider.instanceLaunchTemplate.ec2InstanceProfileArn' failed to satisfy constraint: Member must not be null` — wrong error code and wrong message; (b) answers `InvalidParameterException` with `1 validation error detected: Value null at 'managedInstancesProvider.infrastructureRoleArn' failed to satisfy constraint: Member must not be null` — right code, wrong message; (c) is accepted outright, HTTP 200 with a capacity provider in `PROVISIONING` whose `ec2InstanceProfileArn` is the empty string.
Why: a client cannot distinguish ECS's own semantic refusal from a shape-validation error, message assertions diverge, and in leg (c) a provider that can never launch an instance is created and must be cleaned up.
Fix: the request validation of the ecs CreateCapacityProvider handler — it must apply the managed-instances semantic checks (with ECS's own codes and messages) instead of leaning on generic null-member validation, and must reject an empty profile ARN.
Traces: ecs__iam.managed-instances-launch-template-empty-instance-profile-rejected, ecs__iam.managed-instances-launch-template-without-instance-profile-rejected, ecs__iam.managed-instances-provider-without-infrastructure-role-rejected.

Cause 3 of 3: UpdateService accepts an EBS volume configuration roleArn that does not exist in IAM.
AWS: the roleArn in a service-managed EBS volumeConfiguration is resolved at UpdateService time; a role absent from IAM is refused with HTTP 400 and an InvalidParameterException naming the role, and the service is left unchanged.
Emulator: the update is served — HTTP 200 with the full service echoed back (`'status': 'ACTIVE'`, a new PRIMARY deployment) and the nonexistent role stored.
Why: the service is configured with a role ECS cannot assume, so volume attachment fails later instead of at the call AWS refuses.
Fix: the request validation of the ecs UpdateService handler (resolve volumeConfiguration roleArn in IAM).
Traces: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected.

## Evidence
Cause 1 — expected HTTP 403 `AccessDeniedException`; actual `AssertionError: expected the call to be refused, but it succeeded: {'clusterArns': ['arn:aws:ecs:us-west-2:000000000000:cluster/<cluster>'], ...}` (ListClusters, HTTP 200), `AssertionError: expected a refusal, the call returned {'tasks': [{... 'lastStatus': 'PROVISIONING' ...}]}` (RunTask), and `Error: Check timed out after 60.0s` (CreateCluster request-tag leg, no refusal ever produced).
Cause 2 — expected `('ClientException', 'Managed Instances capacity provider must specify an instance profile.')`; actual `('InvalidParameterException', "1 validation error detected: Value null at 'managedInstancesProvider.instanceLaunchTemplate.ec2InstanceProfileArn' failed to satisfy constraint: Member must not be null")`. Expected `('InvalidParameterException', 'Empty infrastructureRoleArn. Please provide valid input for Managed Instances Provider')`; actual `('InvalidParameterException', "1 validation error detected: Value null at 'managedInstancesProvider.infrastructureRoleArn' failed to satisfy constraint: Member must not be null")`. For the empty-string ARN: HTTP 200 with `{'capacityProvider': {'status': 'PROVISIONING', 'managedInstancesProvider': {'instanceLaunchTemplate': {'ec2InstanceProfileArn': '', ...}}}}`.
Cause 3 — expected an HTTP 400 refusal naming the missing role; actual HTTP 200 with `{'service': {'status': 'ACTIVE', 'deployments': [{'status': 'PRIMARY', ...}]}}`.
Cluster/service/provider names, ARNs, subnet and security-group ids and timestamps are this run's values only.

## Steps to Reproduce
Cause 1: (a) assume a role whose CreateCluster grant is conditioned on `aws:RequestTag/<key>` and create a cluster with a different tag value; (b) assume a role whose ecs:ListClusters grant names a single cluster ARN and call ListClusters; (c) as a role without iam:PassRole on the task role, call RunTask with that task definition. All are served.
Cause 2: call CreateCapacityProvider with a managedInstancesProvider whose instanceLaunchTemplate omits ec2InstanceProfileArn, then one with no infrastructureRoleArn, then one with ec2InstanceProfileArn set to "". Compare codes and messages.
Cause 3: call UpdateService with a volumeConfiguration whose roleArn names a role that does not exist in IAM; observe HTTP 200.
