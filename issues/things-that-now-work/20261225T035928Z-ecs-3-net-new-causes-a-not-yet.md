Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.create-cluster-service-connect-namespace-validation ecs.op-contract-createCluster ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.create-cluster-service-connect-namespace-validation|_error#22|AssertionError|raise AssertionError(f"expected the call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: ecs.op-contract-createCluster|run#25|AssertionError|assert re.sub(r"Request ID: [0-9A-Fa-f-]+\) \(SDK Attempt Count: \d+\)",
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 300feb49c350b7cd891abab1f21ce7efc1a91acf

# ecs: 3 net-new causes — a not-yet-resolvable serviceConnectDefaults namespace is materialised as a real Cloud Map namespace, the NamespaceNotFoundException message is emulator-worded, and an ASG-backed capacity provider yields no container instance

> _Note: this issue was identified against the code base at commit `300feb49c350b7cd891abab1f21ce7efc1a91acf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Three net-new root causes under the ecs heading. None of the three failing checks is marked ALREADY FILED or OWNED in the replay report. Note that the open issue 20261224T165702Z-ecs-2-net-new-causes-a-service-connect.md lists ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task among its secondary trace ids for a capacity-provider cause; the replay report does not mark that check as owned by it, so Cause 3 is filed here and that issue is named rather than duplicated silently.

Cause 1 of 3: CreateCluster with a serviceConnectDefaults.namespace that is a plain name eagerly materialises a resolvable Cloud Map namespace.
AWS: recorded behavior only (the model, ClusterServiceConnectDefaultsRequest.namespace, says only that "If you enter a new name, a Cloud Map namespace will be created" with the API-calls/HTTP discovery method). The recording shows ECS does not resolve the namespace at CreateCluster time: the accepted cluster stores a Cloud-Map-ARN-shaped reference `arn:aws:servicediscovery:<region>:<account>:namespace/ns-<id>` whose namespace id is NOT present in Cloud Map, and servicediscovery:GetNamespace(Id=<that ns id>) is refused with error code NamespaceNotFound and an EMPTY message (the code and the empty message are the requirement; the ns id is a value from the emulator's own state). Hypothesis: the Cloud Map namespace creation ECS kicks off is asynchronous, so the reference is dangling at that point.
Emulator: GetNamespace on the id taken out of the cluster's serviceConnectDefaults.namespace answers HTTP 200 with a fully-formed namespace — {'Namespace': {'Id': 'ns-...', 'Arn': 'arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-...', 'Name': 'no-such-namespace-<suffix>', 'Type': 'HTTP', 'ServiceCount': 0, ...}} — i.e. the emulator synchronously creates and registers a Cloud Map namespace named exactly after the unresolvable name instead of storing a reference that Cloud Map refuses.
Why: a client cannot distinguish "my Service Connect namespace exists" from "ECS accepted a name whose namespace is not there": on AWS the GetNamespace 404 is the signal that the default namespace is not usable yet, and tooling that waits for or validates the namespace sees a false ready state here.
Fix: the CreateCluster handler's serviceConnectDefaults resolution and the Cloud Map namespace state it writes — the cluster must store the ARN-shaped reference without registering a resolvable namespace under that id at CreateCluster time.
Traces: ecs.create-cluster-service-connect-namespace-validation.

Cause 2 of 3: the NamespaceNotFoundException CreateCluster raises for a nonexistent namespace ARN carries emulator-authored text instead of the relayed Service Discovery message.
AWS: Smithy CreateCluster errors include NamespaceNotFoundException (client, HTTP 400, "The specified namespace wasn't found"). For a well-formed namespace ARN in the caller's own account whose namespace id does not exist, AWS refuses with code NamespaceNotFoundException and relays Service Discovery's own text: the fixed text "Service returned error code NamespaceNotFound (Service: ServiceDiscovery, Status Code: 400, Request ID: " + the per-request id + ") (SDK Attempt Count: " + the attempt count + ")" — only the request id and attempt count are per-run values, everything else is fixed text.
Emulator: the error code is right but the message is 'Failed to retrieve namespace for arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-0000000000abcdef' — emulator wording that names the ARN from the request and carries none of AWS's fixed relay text, no Service/Status Code/Request ID/SDK Attempt Count fields.
Why: clients and test suites that match on the relayed Service Discovery error text (or parse Status Code / Request ID out of it for support and retry logic) see a message AWS never produces.
Fix: the CreateCluster handler's namespace-lookup failure path — the NamespaceNotFoundException message must reproduce the relayed Service Discovery wording rather than an emulator-authored sentence.
Traces: ecs.op-contract-createCluster.

Cause 3 of 3: an ASG-backed capacity provider provisioned through CloudFormation never produces an ACTIVE container instance, so RunTask through that provider never becomes placeable.
AWS: recorded behavior only (Smithy: RunTask.capacityProviderStrategy / CapacityProviderStrategyItem, cluster associations via PutClusterCapacityProviders). A capacity provider whose autoScalingGroupProvider names an ASG of ECS-optimized instances registers those instances into the associated cluster: ListContainerInstances/DescribeContainerInstances report an instance with status ACTIVE, and RunTask with capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}] returns a task with an empty failures list that reaches launchType EC2 on that containerInstanceArn and lastStatus RUNNING.
Emulator: the check is killed at its 60 s process budget while polling for an ACTIVE container instance — "the check timed out: its process outlived its 60s budget and was killed". No refusal is returned either; the cluster simply never gains capacity. Hypothesis: the ASG instances are never registered as container instances of the associated cluster, so the ACTIVE-instance poll cannot converge and the RunTask placement assertions are unreachable.
Why: a client that provisions EC2 capacity through a capacity provider gets a cluster that never gains capacity and tasks routed through the provider that never place and never fail.
Fix: the capacity-provider path that registers Auto Scaling group instances as container instances of the associated cluster (capacity provider state plus container-instance registration), and RunTask's capacityProviderStrategy placement onto those instances.
Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Cause 1 — expected: servicediscovery:GetNamespace on the id inside the cluster's serviceConnectDefaults.namespace refused with code NamespaceNotFound and message ''. Actual: 'expected the call to be rejected, but it SUCCEEDED and returned {"Namespace": {"Id": "ns-sagy3iro07lti9og", "Arn": "arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-sagy3iro07lti9og", "Name": "no-such-namespace-095c5b41efb5", "Type": "HTTP", "ServiceCount": 0, ...}, "ResponseMetadata": {"HTTPStatusCode": 200, ...}}'.
Cause 2 — expected message (request id and attempt count masked): 'Service returned error code NamespaceNotFound (Service: ServiceDiscovery, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)'. Actual: 'Failed to retrieve namespace for arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-0000000000abcdef'. Error code NamespaceNotFoundException matches.
Cause 3 — expected: an ACTIVE container instance in the stack's cluster, then RunTask placing a task with launchType 'EC2' on that containerInstanceArn with lastStatus 'RUNNING'. Actual: 'the check timed out: its process outlived its 60s budget and was killed' while waiting for the ACTIVE container instance.

## Steps to Reproduce
Cause 1: create a Cloud Map private DNS namespace and a cluster whose serviceConnectDefaults.namespace is that ARN (positive control), then CreateCluster with serviceConnectDefaults={'namespace': '<a name that resolves to nothing>'}; read the namespace reference back from DescribeClusters and call servicediscovery:GetNamespace with its ns id — the emulator answers 200 instead of NamespaceNotFound.
Cause 2: CreateCluster with serviceConnectDefaults={'namespace': 'arn:aws:servicediscovery:<region>:<caller-account>:namespace/ns-0000000000abcdef'} (well-formed, nonexistent) and read Error.Message of the NamespaceNotFoundException.
Cause 3: deploy a CFN stack with AWS::ECS::Cluster, an EC2 LaunchTemplate + AutoScalingGroup, AWS::ECS::CapacityProvider (autoScalingGroupProvider) and AWS::ECS::ClusterCapacityProviderAssociations; poll ListContainerInstances/DescribeContainerInstances for an ACTIVE instance, then RunTask with that capacityProviderStrategy.
