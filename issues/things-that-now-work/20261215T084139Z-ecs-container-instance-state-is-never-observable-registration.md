Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-container-instance-attributes-agent-update-deregister
Issue-Step: setup#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-container-instance-attributes-agent-update-deregister
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeClusters|2xx->2xx|$
Issue-Key: ecs|DescribeClusters|2xx->2xx|$.clusters[*].registeredContainerInstancesCount
Issue-Key: ecs|ListContainerInstances|2xx->2xx|$.containerInstanceArns[*]
Issue-Key: ecs|ListAttributes|2xx->2xx|$.attributes[*]
Issue-Key: ecs|ListAttributes|2xx->2xx|$.attributes[*].value
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b230cfcb6bd1d368fcbb1191647ef6b89151dee5

# ecs: container-instance state is never observable — registration count, ListContainerInstances and PutAttributes writes (3 causes)

> _Note: this issue was identified against the code base at commit `b230cfcb6bd1d368fcbb1191647ef6b89151dee5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListContainerInstances

## Description
Three net-new causes in the ECS container-instance surface, all in fixture ecs-container-instance-attributes-agent-update-deregister. Nothing about an EC2 launch-type container instance becomes observable: the cluster's registration counter never moves, the instance is never listed, and an attribute written against it is never readable back. A fixer must close all THREE before submitting.

Cause 1 of 3 — DescribeClusters.clusters[].registeredContainerInstancesCount never leaves 0 (fixture ecs-container-instance-attributes-agent-update-deregister, step setup#8).
AWS: Smithy: DescribeClusters -> Clusters -> Cluster.registeredContainerInstancesCount; RegisterContainerInstance (errors AccessDeniedException 403, ClientException/ClusterNotFoundException/InvalidParameterException 400, ServerException 500) is how an ECS agent on a launched EC2 instance joins a cluster. Once an instance registers, DescribeClusters on that cluster reports registeredContainerInstancesCount incremented to the number of registered instances (1 for the single instance this trace launches). The recorded response is HTTP 200 with registeredContainerInstancesCount 1.
Emulator: HTTP 200, but clusters[0].registeredContainerInstancesCount stays 0 for the whole poll — "poll: not in [1] after 31 attempt(s)", i.e. the full 180 s cap — and the whole cluster document is reported where the recording expected a settled one. Every other cluster counter (runningTasksCount, pendingTasksCount, activeServicesCount) likewise stays 0.
Why: a client that waits for a cluster to acquire capacity before placing EC2 launch-type work waits forever. Any ECS workflow that provisions capacity (ASG/capacity provider, self-managed instances) and then gates on registeredContainerInstancesCount cannot proceed, and the emulator gives no signal distinguishing "still joining" from "will never join".
Fix: the cluster-state projection behind DescribeClusters, and the container-instance registration path it counts (ECS RegisterContainerInstance handler / state). Hypothesis: there is no registration path at all for a launched instance — note that step setup#7 of this same fixture (EC2 RunInstances) is refused 400 and is already owned by 20261029T235636Z-ec2-runinstances-refuses-the-recorded-elb-classic-setup.md and 20261210T053416Z-ec2-runinstances-refuses-the-ecs-container-instance-launch.md, so the instance never launches; the ECS side must still register and count an instance once one exists, and causes 2 and 3 show the ECS-side store is empty independently.
Traces: ecs-container-instance-attributes-agent-update-deregister#setup#8.

Cause 2 of 3 — ListContainerInstances reports an empty containerInstanceArns for a cluster that has a registered instance (fixture ecs-container-instance-attributes-agent-update-deregister, step setup#9).
AWS: Smithy: ListContainerInstances (input cluster/filter/status/maxResults/nextToken, output containerInstanceArns + nextToken, paginated on containerInstanceArns). For a cluster with one registered instance, AWS answers HTTP 200 with containerInstanceArns holding that instance's ARN (arn:aws:ecs:<region>:<account>:container-instance/<cluster>/<id>). The recording asserts containerInstanceArns[0] is present (shaped, value not asserted).
Emulator: HTTP 200 but containerInstanceArns[0] is missing — the list comes back empty, so no container instance ARN can be captured from it.
Why: the container-instance ARN is the handle every downstream container-instance API takes (DescribeContainerInstances, UpdateContainerInstancesState, PutAttributes targetId, DeregisterContainerInstance). With an empty list a client cannot discover the instance it just provisioned, so the entire EC2 launch-type capacity-management flow is unreachable even though each call individually answers 200.
Fix: the ListContainerInstances handler and the container-instance store it reads.
Traces: ecs-container-instance-attributes-agent-update-deregister#setup#9.

Cause 3 of 3 — an attribute written with PutAttributes is not readable through ListAttributes (fixture ecs-container-instance-attributes-agent-update-deregister, steps task#12 and task#14).
AWS: Smithy: PutAttributes (input cluster + required attributes, output attributes; errors AccessDeniedException 403, AttributeLimitExceededException/ClientException/ClusterNotFoundException/InvalidParameterException/TargetNotFoundException 400, ServerException 500) and ListAttributes (input cluster + required targetType, optional attributeName/attributeValue, output attributes, paginated). PutAttributes persists each custom attribute on its targetId, and a subsequent ListAttributes with targetType container-instance returns that attribute as {name, targetId, value} — here the attribute named "stack" with value "blue" on the container-instance ARN the trace captured. The recorded response is HTTP 200 with attributes[0] = {name: stack, targetId: <container-instance ARN>, value: blue}.
Emulator: HTTP 200 but attributes[0] is missing — the list is empty, and the value poll fails as "poll: not in ['blue'] after 20 attempt(s) (expected 'blue', got None)". The PutAttributes call itself is accepted and echoes the attribute back, so the write is acknowledged and then dropped: nothing in the attribute store is visible to the reader. The same empty result recurs at task#14 after the attribute is re-put.
Why: attributes are how ECS expresses custom placement capability — a client sets stack=blue on an instance and then constrains placement with attribute:stack==blue, or reads the attribute back to confirm the write landed. An acknowledged write that reads back absent is worse than a refusal: the client believes the instance is labelled, placement silently never matches, and the discrepancy is invisible until tasks fail to place. If the target genuinely does not exist, AWS refuses the write with TargetNotFoundException (HTTP 400) rather than accepting it.
Fix: the PutAttributes handler's write into the attribute state and the ListAttributes handler that reads it (they must address the same keyed store), plus PutAttributes' target validation so a write against an unknown targetId is refused with TargetNotFoundException instead of being accepted.
Traces: ecs-container-instance-attributes-agent-update-deregister#task#12, ecs-container-instance-attributes-agent-update-deregister#task#14.

No open issue covers these: the ECS issues touching container instances (e.g. 20261125T070016Z-cloudwatch-ecs-logs-listtasks-refuses-a-live-never.md, 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md) are about ListTasks cluster resolution and capacity-provider placement, not container-instance registration, listing or attributes; the replay reports no owner for any of the three clusters.

## Evidence
Replay of trace_set simparity-wire-aws-v1 against the emulator built from this checkout (1841/1920 steps passed, 36 divergence clusters). The three clusters below carry empty stub_path and empty owned_by.

Cause 1 — fixture ecs-container-instance-attributes-agent-update-deregister, step setup#8, operation DescribeClusters, verdict mismatch, expected_status 200 / actual_status 200:
  $: poll capped at 180s (expected None, got {'clusters': [{'clusterArn': 'arn:aws:ecs:us-west-2:000000000000:cluster/<cluster>', 'clusterName': '<cluster>', 'status': 'ACTIVE', 'registeredContainerInstancesCount': 0, 'runningTasksCount': 0, 'pendingTasksCount': 0, 'activeServicesCount': 0, ...}], 'failures': []})
  $.clusters[0].registeredContainerInstancesCount: poll: not in [1] after 31 attempt(s) (expected None, got 0)
Expected: registeredContainerInstancesCount reaches 1. Actual: 0 for all 31 polls.

Cause 2 — fixture ecs-container-instance-attributes-agent-update-deregister, step setup#9, operation ListContainerInstances, verdict mismatch, expected_status 200 / actual_status 200:
  $.containerInstanceArns[0]: missing (expected '<shaped-not-asserted>', got None)
Expected: one container-instance ARN. Actual: empty containerInstanceArns.

Cause 3 — fixture ecs-container-instance-attributes-agent-update-deregister, steps task#12 and task#14, operation ListAttributes, verdict mismatch, expected_status 200 / actual_status 200:
  $.attributes[0]: missing (expected {'name': 'stack', 'targetId': '{{ci_arn}}', 'value': 'blue'}, got None)
  $.attributes[0].value: poll: not in ['blue'] after 20 attempt(s) (expected 'blue', got None)
Expected: the attribute written by the preceding PutAttributes (name 'stack', value 'blue', targetId the captured container-instance ARN). Actual: empty attributes list across 20 polls. The PutAttributes step itself passed (200, attribute echoed), so the write was acknowledged.

In the messages above, the fixed text is AWS's; the cluster name, container-instance ARN, attribute name/value and account/region are values taken from the request and from emulator state, not literals of this recording.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1) and look at fixture ecs-container-instance-attributes-agent-update-deregister.
3. Cause 1: at step setup#8 call ECS DescribeClusters on the fixture's cluster and poll clusters[0].registeredContainerInstancesCount — it stays 0 through the 180 s cap instead of reaching 1.
4. Cause 2: at step setup#9 call ECS ListContainerInstances for that cluster — containerInstanceArns comes back empty instead of carrying the registered instance's ARN.
5. Cause 3: at step task#12 call PutAttributes with attributes=[{name: 'stack', value: 'blue', targetId: <container-instance ARN>, targetType: 'container-instance'}] (it answers 200 and echoes the attribute), then call ListAttributes with targetType='container-instance' on the same cluster — attributes is empty and stays empty across 20 polls; repeat at task#14 for the same result.
