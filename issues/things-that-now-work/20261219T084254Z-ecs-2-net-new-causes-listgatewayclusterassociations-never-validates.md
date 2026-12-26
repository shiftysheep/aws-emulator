Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.gateway-cluster-associations-filter-by-cluster-and-status ecs.list-gateway-cluster-associations-rejects-malformed-inputs ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.gateway-cluster-associations-filter-by-cluster-and-status|_refusal#17|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ecs.list-gateway-cluster-associations-rejects-malformed-inputs|_refusal#22|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 7c08729e3dca9dde43489c6d64b6509d8ab77f7e

# ecs: 2 net-new causes — ListGatewayClusterAssociations never validates its status filter, and a CFN ASG-backed capacity provider never yields usable capacity

> _Note: this issue was identified against the code base at commit `7c08729e3dca9dde43489c6d64b6509d8ab77f7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayClusterAssociations

## Description
Two net-new root causes under the `### ecs` heading of this replay. Neither of the three failing checks below carried an ALREADY FILED or an OWNED by marker, so the replay did not place them on an existing issue.

Cause 1 of 2: ListGatewayClusterAssociations accepts a `status` filter member outside the association-status enum and answers a normal 200 listing instead of refusing the request.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models ListGatewayClusterAssociations.status as GatewayClusterAssociationStatusList (@length max 3, uniqueItems) whose member is the GatewayClusterAssociationStatus enum with values ACTIVE, DISASSOCIATING, INACTIVE; the operation binds ClientException (errorKind client, httpError 400), InvalidParameterException (400), AccessDeniedException (403), UnsupportedFeatureException (400) and ServerException (500). Recorded behavior for the message: a status filter carrying any token outside that enum is refused with HTTP 400, error code `ClientException` and the message `Invalid status filter value: <value>` — the fixed text is `Invalid status filter value: ` and the only variable part is the offending token copied verbatim from the request (the two checks here send the lower-case `active` and the non-member `PENDING`; the value in the message is always the request's own token, never a literal from one run). Well-formed filters are honoured: the same operation's other refusals already behave (a gateway ARN with no name -> InvalidParameterException `The gateway identifier is invalid`, a truncated cluster ARN -> InvalidParameterException `The cluster identifier is invalid`, an unissued nextToken -> ClientException `Invalid nextToken`, maxResults 101 -> ClientException `maxResults must be between 1 and 100`), so only the status-member check is absent.
Emulator: answers HTTP 200 with body `{"gatewayClusterAssociations": []}` — no error code and no message at all. The unknown token is treated as a filter value that simply matches nothing, so the request succeeds and returns an empty page.
Why:      a client that passes a mistyped, lower-cased or newer/older status token gets a 200 whose page was filtered by a value the service does not know. It concludes the filter was applied and acts on an answer that is silently wrong (here: 'no ACTIVE associations exist' when one does), instead of the 400 ClientException AWS returns, which is the only signal that the filter token was bad.
Fix:      the ListGatewayClusterAssociations handler's input validation — every member of `status` must be checked against the GatewayClusterAssociationStatus enum before the listing is served, and any member outside it refused with ClientException/400 and AWS's message, rather than being carried into the state filter as a non-matching value.
Traces:   ecs.gateway-cluster-associations-filter-by-cluster-and-status (fails on status=["active"]), ecs.list-gateway-cluster-associations-rejects-malformed-inputs (fails on status=["PENDING"]).
Related but not covering: open issue 20261219T053758Z-ecs-request-validation-diverges-createservice-strategy-limit-message.md describes the same handler gap from the WIRE corpus (fixture ecs-gateway-cluster-association-listing-refusals#task#7, token DELETED); it carries no behavioral replay key for either check above, so neither check is owned by it and both will remain failing until that handler is fixed. Fixing one fixes both.

Cause 2 of 2: a CloudFormation-provisioned ASG-backed AWS::ECS::CapacityProvider never becomes usable capacity, so RunTask against its capacityProviderStrategy never places a task and the scenario reaches no verdict.
AWS:      recorded behavior only. The recording creates a stack holding AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate over the SSM-published ECS-optimized AMI, an AWS::AutoScaling::AutoScalingGroup, an AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations; the ASG instance then registers into the cluster so ListContainerInstances/DescribeContainerInstances report an ACTIVE container instance, and RunTask with capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}] returns a task with no `failures` that reaches lastStatus RUNNING on that instance.
Emulator: the check is killed at its budget — `the check timed out: its process outlived its 60s budget and was killed` — with nothing graded. Its waits (`_wait_container_instance_active`, cap 600 s, then the placement wait) never see their condition, i.e. no ACTIVE container instance ever appears for the provider's ASG and no task is ever placed.
Why:      EC2-launch-type capacity is unobservable. A client that declares capacity through a capacity provider gets a stack that reports success but a cluster with no instances, and RunTask against the provider hangs in PENDING with no failure to branch on, so every workflow that provisions capacity via a provider stalls silently.
Fix:      the capacity-provider reconciliation path — association of an ASG-backed provider with a cluster through to container-instance registration (ACTIVE), and RunTask's capacityProviderStrategy placement onto those instances.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
Related but not covering: open issue 20261218T111255Z-ecs-3-net-new-causes-updategateway-answers-accessdeniedexception.md mentions this scenario in its prose but carries no replay key for this check (its Issue-Key lines name only the UpdateGateway and Fargate-capability checks), so the replay left this check unowned and it is still failing; 20261108T150857Z-ecs-2-net-new-causes-updatecapacityprovider-is-a.md covers UpdateCapacityProvider, not provider-backed placement.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed (78.9%), 172 mismatched, 62 errored, bootstrap_signal false. Heading `### ecs`: 547/636 (86%), 88 failed — 85 of them marked OWNED by an existing issue and skipped; the three below carry no marker.

Cause 1:
[mismatch] ecs.gateway-cluster-associations-filter-by-cluster-and-status
  ecs.list_gateway_cluster_associations(gateway=<gateway-arn>, status=["active"])
  expected: ('ClientException', 'Invalid status filter value: active', 400)
  actual:   AssertionError: expected the call to be refused, but it succeeded: {'gatewayClusterAssociations': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  The preceding assertions in the same check pass: the cluster filter returns its one ACTIVE row, status=["ACTIVE"] returns both associations and status=["INACTIVE"] returns none — so listing and filtering work; only enum validation of the filter member is missing.

[mismatch] ecs.list-gateway-cluster-associations-rejects-malformed-inputs
  ecs.list_gateway_cluster_associations(gateway=<gateway-arn>, status=["PENDING"])
  expected: ('ClientException', 'Invalid status filter value: PENDING', 400)
  actual:   AssertionError: expected the call to be refused, but it succeeded: {'gatewayClusterAssociations': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  The four earlier refusals asserted by the same check all pass (gateway ARN without a name, truncated cluster ARN, unissued nextToken, maxResults=101), isolating the divergence to the status member.
  Message template: fixed text 'Invalid status filter value: ' + the rejected token taken from the request; 'active' and 'PENDING' are this replay's request values, not part of the template.
  Smithy: GatewayClusterAssociationStatus = [ACTIVE, DISASSOCIATING, INACTIVE]; status list @length max 3, uniqueItems; ClientException httpError 400.

Cause 2:
[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed.
  Expected (recording): an ACTIVE container instance in the stack's cluster, then RunTask with capacityProviderStrategy returning a task with no failures that reaches lastStatus RUNNING with launchType EC2 on that instance.
  Actual: nothing graded — no ACTIVE container instance is ever listed for the provider's ASG, so the check never reaches the RunTask assertions.

## Steps to Reproduce
Cause 1:
1. Boot the emulator from this checkout.
2. CreateGateway (with an ECS-trusted infrastructure role and subnets), CreateCluster, then AssociateGatewayWithCluster for that pair.
3. Call ListGatewayClusterAssociations(gateway=<gateway ARN>, status=["active"]) and again with status=["PENDING"] — any token outside {ACTIVE, DISASSOCIATING, INACTIVE}.
4. Observe HTTP 200 with an empty `gatewayClusterAssociations` list where AWS answers HTTP 400, code ClientException, message 'Invalid status filter value: <that token>'.
5. For contrast, send status=["ACTIVE"] and status=["INACTIVE"] — both are filtered correctly, and maxResults=101 / an unissued nextToken are both refused correctly, so only the enum check is missing.
6. Re-replay ecs.gateway-cluster-associations-filter-by-cluster-and-status and ecs.list-gateway-cluster-associations-rejects-malformed-inputs to confirm.

Cause 2:
1. CreateStack with AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate over the ECS-optimized AMI read from SSM (/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id), an AWS::AutoScaling::AutoScalingGroup, an AWS::ECS::CapacityProvider over that ASG and AWS::ECS::ClusterCapacityProviderAssociations binding them.
2. Poll ListContainerInstances(cluster, status='ACTIVE') / DescribeContainerInstances — observed: no instance ever appears.
3. RegisterTaskDefinition (bridge network mode, one 128 MiB container) and RunTask with capacityProviderStrategy naming the provider; poll DescribeTasks — observed: no placement, and the check is killed at its budget.
4. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
