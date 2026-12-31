Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.create-service-gateway-connector-without-associated-gateway-rejected ecs.update-gateway-omitted-alb-settings-are-cleared ecs.update-gateway-reports-update-then-settles-with-new-desync-mode ecs.update-gateway-without-test-traffic-rules-clears-them ecs.update-gateway-rejects-omitted-infrastructure-role ecs.create-gateway-without-host-shared-alb-rejected ecs.delete-gateway-with-an-active-cluster-association-rejected ecs.disassociate-gateway-from-a-never-associated-cluster-answers-inactive ecs.service-connect-discovery-name-over-64-characters-rejected ecs.service-connect-rejects-discovery-name-with-leading-hyphen ecs.service-connect-rejects-port-name-absent-from-task-definition ecs.service-connect-names-cloud-map-service-after-port-name ecs.service-connect-rejects-discovery-name-taken-in-namespace
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.create-service-gateway-connector-without-associated-gateway-rejected|_refusal#28|AssertionError|raise AssertionError(f"expected the call to be refused, but it returned {result!r}")
Issue-Key: ecs.update-gateway-omitted-alb-settings-are-cleared|run#29|AssertionError|assert seen == (2, "defensive", False), (
Issue-Key: ecs.update-gateway-reports-update-then-settles-with-new-desync-mode|run#30|AssertionError|assert after["deletionProtection"] is True, (
Issue-Key: ecs.update-gateway-without-test-traffic-rules-clears-them|run#21|AssertionError|assert "testTrafficRules" not in alb, (
Issue-Key: ecs.update-gateway-rejects-omitted-infrastructure-role|_refusal#21|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: ecs.create-gateway-without-host-shared-alb-rejected|run#21|AssertionError|assert no_variant == ("InvalidParameterException", "configuration.hostSharedAlb is required; HOST_SHARED_ALB is the only supported configuration type"), (
Issue-Key: ecs.delete-gateway-with-an-active-cluster-association-rejected|run#25|AssertionError|assert got == _EXPECTED, f"deleting an associated gateway gave {got!r}, expected {_EXPECTED!r}"
Issue-Key: ecs|DisassociateGatewayFromCluster|ResourceNotFoundException
Issue-Key: ecs.service-connect-discovery-name-over-64-characters-rejected|_expect_refusal#21|AssertionError|raise AssertionError(f"the call should have been refused, yet it returned {result!r}")
Issue-Key: ecs.service-connect-rejects-discovery-name-with-leading-hyphen|_code_and_message#21|AssertionError|raise AssertionError(f"no refusal: the request was accepted and returned {result!r}")
Issue-Key: ecs.service-connect-rejects-port-name-absent-from-task-definition|_refusal#19|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {result!r}")
Issue-Key: ecs.service-connect-names-cloud-map-service-after-port-name|_wait#20|Timeout|time.sleep(pause)
Issue-Key: ecs.service-connect-rejects-discovery-name-taken-in-namespace|_until#20|Timeout|time.sleep(1.5)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ecs: 8 net-new causes — gateway refusals and update semantics diverge, and Service Connect configuration is never validated

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateGateway

## Resolution
Causes 1, 3, 4, 5, 6 and 7 FIXED; causes 2 and 8 were already fixed on mainline (the replay of this
issue's units reports their keys `fixed` against this branch's parent).

Cause 1 — `CreateService`/`UpdateService` no longer store a service whose gateway connector attaches
it to nothing: a connector may only be held in a cluster a gateway is associated with
(`state::ComAmazonawsEcsAmazonec2containerservicev20141113::unassociated_gateway_connector_refusal`),
answered `InvalidParameterException`. The connector's own `filters` still only SELECT among the
cluster's ingress paths, so a connector that matches none of them holds no route rather than being
refused.

Cause 3 — `UpdateGateway` requires `infrastructureRoleArn`: a request that asks a gateway to change
and hands over no role — the member absent, or the member naming no role at all — is refused
`InvalidParameterException` with "infrastructureRoleArn is required and cannot be blank", after the
gateway reference has resolved and the "no change at all" refusal, so the refusals those conditions
already published are unchanged.

Cause 4 — a `configuration` naming no variant of the gateway configuration union is refused
`InvalidParameterException` with "configuration.hostSharedAlb is required; HOST_SHARED_ALB is the
only supported configuration type", stated before dispatch (such a body is no value of the input
shape, so no handler could answer it) for the create and the update alike.

Cause 5 — `DeleteGateway`'s cluster-association refusal carries the recorded sentence, "Cannot delete
gateway with active cluster associations. Disassociate all clusters first."

Cause 6 — `DisassociateGatewayFromCluster` is idempotent in the state it leaves: a pair this account
holds no association between is answered with that pair and `INACTIVE` rather than
`ResourceNotFoundException`, and writes nothing.

Cause 7 — `CreateService`/`UpdateService` hold a `serviceConnectConfiguration`'s names to the rules
its own members state: `portName` must name a `portMappings` entry of the revision the call leaves
the service on ("portName(<name>) does not refer to any named PortMapping in the container
definitions.", the recorded sentence) and a stated `discoveryName` must be a name Cloud Map accepts
(at most 64 characters of lowercase letters, numbers, underscores and hyphens, not hyphen-first),
both answered `ClientException` with nothing stored. The two discoveryName units still differ from
the recording in the TAIL of that fixed sentence, which the replay harness truncates: the first ~180
characters it does disclose are reproduced verbatim and the sentence is completed from
`ServiceConnectService$discoveryName`'s own rule.

## Description
Eight net-new root causes across the ECS gateway surface and Service Connect configuration. The open issue 20261216T124558Z-ecs-3-net-new-causes-gateway-refusals-answer.md covers other gateway refusals and does not carry these checks.

Cause 1 of 8: CreateService accepts a gateway connector naming a gateway that is not associated with the cluster.
AWS: the connector's gateway must already be associated with the service's cluster; otherwise the request is refused with a 400 (InvalidParameterException/ClientException) naming the gateway, and no service is created.
Emulator: HTTP 200 returning the new service ARN.
Why: a client wires a service to a gateway that will never route to it and gets no signal at create time.
Fix: CreateService validation of gatewayConnectors against the cluster's gateway associations.
Traces: ecs.create-service-gateway-connector-without-associated-gateway-rejected.

Cause 2 of 8: UpdateGateway treats members omitted from the request as "keep the current value" instead of resetting them to their defaults.
AWS: UpdateGateway replaces the gateway's configuration — a member left out of the request reverts to its default (deletionProtection true, httpDesyncMode 'defensive', maxAlbCount 10) and omitted testTrafficRules are cleared.
Emulator: omitted members are preserved or left at the previous/false value. The replay reads "after updating only maxAlbCount the gateway reads maxAlbCount, httpDesync, has-test-rules (2, 'strictest', True), expected 2, the default 'defensive' and no test-traffic rule"; "an update that omits deletionProtection left it False, expected the default True"; "an update omitting testTrafficRules left them on the gateway: {'header': {'name': 'x-canary-route', 'values': ['blue','green']}}".
Why: a client that updates one field unintentionally keeps stale routing rules and protection settings — the gateway's state after an update does not match what the same request produces on AWS.
Fix: the UpdateGateway handler's merge semantics (replace-with-default for omitted members) and the gateway state it writes.
Traces: ecs.update-gateway-omitted-alb-settings-are-cleared, ecs.update-gateway-reports-update-then-settles-with-new-desync-mode, ecs.update-gateway-without-test-traffic-rules-clears-them.

Cause 3 of 8: UpdateGateway accepts a request that omits the infrastructure role.
AWS: the infrastructure role ARN is required on UpdateGateway; omitting it is refused with a 400 naming the member.
Emulator: HTTP 200 with `{'gatewayArn': ..., 'name': ..., 'status': 'UPDATE_IN_PROGRESS'}`.
Why: the gateway proceeds to an update ECS could not perform without the role; the client never learns the role is mandatory.
Fix: UpdateGateway input validation.
Traces: ecs.update-gateway-rejects-omitted-infrastructure-role.

Cause 4 of 8: CreateGateway with an empty `configuration` answers the wrong error class and message.
AWS: `InvalidParameterException` with "configuration.hostSharedAlb is required; HOST_SHARED_ALB is the only supported configuration type" (fixed text).
Emulator: `ValidationException` with "union 'GatewayConfiguration' had no member set" — a generated union-deserialization message, not ECS's parameter error.
Why: a client branching on InvalidParameterException for bad parameters sees a ValidationException it does not handle, with wording AWS never emits.
Fix: CreateGateway's configuration validation (error class + message) ahead of union deserialization.
Traces: ecs.create-gateway-without-host-shared-alb-rejected.

Cause 5 of 8: DeleteGateway's refusal for an associated gateway carries an emulator-authored message.
AWS: `ClientException` with "Cannot delete gateway with active cluster associations. Disassociate all clusters first." (fixed text).
Emulator: `ClientException` with "Gateway has cluster associations. Disassociate all clusters first."
Why: message-matching clients and operators see text AWS does not emit for this class.
Fix: DeleteGateway's refusal message.
Traces: ecs.delete-gateway-with-an-active-cluster-association-rejected.

Cause 6 of 8: DisassociateGatewayFromCluster on a cluster that was never associated raises ResourceNotFoundException instead of answering with an INACTIVE association.
AWS: the call succeeds and reports the association in an INACTIVE state (the operation is idempotent for a pair that is not currently associated).
Emulator: `ResourceNotFoundException: Gateway cluster association not found.`
Why: idempotent teardown code that disassociates unconditionally now fails where AWS succeeds.
Fix: the DisassociateGatewayFromCluster handler (absent-association path).
Traces: ecs.disassociate-gateway-from-a-never-associated-cluster-answers-inactive.

Cause 7 of 8: Service Connect configuration is accepted without any validation of discoveryName / portName.
AWS (Smithy ServiceConnectService): `discoveryName` may be up to 64 characters of lowercase letters, numbers, underscores and hyphens and "can't start with a hyphen"; `portName` "must match the name of one of the portMappings from all the containers in the task definition". Violations are refused with a 400 InvalidParameterException naming the offending value, and no service is created.
Emulator: all three requests are accepted with HTTP 200 and an ACTIVE service — a 65-character discoveryName, a discoveryName starting with '-', and a portName that no container in the revision declares.
Why: a client builds a Service Connect service whose Cloud Map name AWS would reject, and the failure surfaces only against real AWS.
Fix: CreateService/UpdateService serviceConnectConfiguration validation.
Traces: ecs.service-connect-discovery-name-over-64-characters-rejected, ecs.service-connect-rejects-discovery-name-with-leading-hyphen, ecs.service-connect-rejects-port-name-absent-from-task-definition.

Cause 8 of 8: Service Connect Cloud Map naming and duplicate-discovery-name refusal never reach a verdict.
AWS: when discoveryName is omitted, ECS creates the Cloud Map service named after the port mapping (`portName`), and a second service claiming a discoveryName already taken in the namespace is refused with a 400.
Emulator: both checks are killed at the 60 s budget with nothing graded — the Service Connect registration never settles, so neither the Cloud Map service name nor the duplicate refusal is ever observable.
Why: no client can verify Service Connect name allocation; the whole feature is unobservable.
Fix: the Service Connect reconciliation path (CreateService -> Cloud Map service creation and its name/uniqueness bookkeeping).
Traces: ecs.service-connect-names-cloud-map-service-after-port-name, ecs.service-connect-rejects-discovery-name-taken-in-namespace.

## Evidence
1: expected a refusal; actual the ARN 'arn:aws:ecs:us-west-2:000000000000:service/<cluster>/<service>' returned.
2: "after updating only maxAlbCount the gateway reads maxAlbCount, httpDesync, has-test-rules (2, 'strictest', True), expected 2, the default 'defensive' and no test-traffic rule"; "an update that omits deletionProtection left it False, expected the default True"; "an update omitting testTrafficRules left them on the gateway: {'header': {'name': 'x-canary-route', 'values': ['blue', 'green']}}".
3: expected a 400; actual HTTP 200 `{'status': 'UPDATE_IN_PROGRESS'}`.
4: expected ('InvalidParameterException', 'configuration.hostSharedAlb is required; HOST_SHARED_ALB is the only supported configuration type'); actual ('ValidationException', "union 'GatewayConfiguration' had no member set").
5: expected ('ClientException', 'Cannot delete gateway with active cluster associations. Disassociate all clusters first.'); actual ('ClientException', 'Gateway has cluster associations. Disassociate all clusters first.').
6: expected an INACTIVE association in the response; actual `ResourceNotFoundException ... when calling the DisassociateGatewayFromCluster operation: Gateway cluster association not found.`
7: expected 400s; actual HTTP 200 ACTIVE services for a 65-char discoveryName, a leading-hyphen discoveryName and an unknown portName.
8: "Error: Check timed out after 60.0s" for both Service Connect naming checks.

## Steps to Reproduce
1. CreateService with a gatewayConnector naming a gateway not associated with the cluster (cause 1).
2. CreateGateway with HOST_SHARED_ALB settings, then UpdateGateway sending only maxAlbCount / only a desync mode / no testTrafficRules and re-read DescribeGateway (cause 2); UpdateGateway without the infrastructure role (cause 3).
3. CreateGateway with `configuration={}` (cause 4); DeleteGateway while a cluster association exists (cause 5); DisassociateGatewayFromCluster for a never-associated pair (cause 6).
4. CreateService with serviceConnectConfiguration whose discoveryName is 65 chars / starts with '-' / whose portName is absent from the revision (cause 7); CreateService with no discoveryName, and a second service reusing a taken discoveryName (cause 8).
