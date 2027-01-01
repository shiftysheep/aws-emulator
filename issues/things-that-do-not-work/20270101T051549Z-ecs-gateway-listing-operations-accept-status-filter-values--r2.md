Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-gateway-route-listing-refusals
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-gateway-route-listing-refusals ecs-list-gateway-routes-status-item-ceiling ecs-list-gateways-status-filter-item-ceiling
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|ListGatewayRoutes|4xx->2xx|$.__type
Issue-Key: ecs|ListGatewayRoutes|4xx->2xx|$.message
Issue-Key: ecs|ListGatewayRoutes|4xx->2xx|status
Issue-Key: ecs|ListGateways|4xx->2xx|$.__type
Issue-Key: ecs|ListGateways|4xx->2xx|$.message
Issue-Key: ecs|ListGateways|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b188f4a1b0954c29a40a760987f25eefe41e28f9

# ecs: gateway listing operations accept status filter values outside their modelled enums

> _Note: this issue was identified against the code base at commit `b188f4a1b0954c29a40a760987f25eefe41e28f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayRoutes

## Description
2 causes. Two ECS gateway listing operations accept a `status` filter value that is not a member of the enum their status list targets, answering HTTP 200 with a listing where AWS refuses the request with HTTP 400 ClientException. The validation is missing per operation, so each listing operation has to be closed on its own.

Cause 1 of 2: ListGatewayRoutes accepts a status filter value outside GatewayRouteStatus.
  AWS: Smithy (ecs, AmazonEC2ContainerServiceV20141113): ListGatewayRoutes input {gateway, cluster, service, serviceContainerPortName, status: GatewayRouteStatusList (length max 7, uniqueItems), maxResults, nextToken}; GatewayRouteStatus enum = ACTIVE | CREATE_IN_PROGRESS | CREATE_FAILED | UPDATE_IN_PROGRESS | UPDATE_FAILED | DELETE_IN_PROGRESS | DELETE_FAILED; modelled errors include ClientException (client, httpError 400). Recorded behavior: a status list holding a value outside that enum is refused with HTTP 400, __type 'ClientException', message 'Invalid status filter value: RUNNING'. The fixed text of that message is 'Invalid status filter value: '; the part after it is the offending value copied verbatim from the request's status list, so 'RUNNING' here is the request's value filling the template and not part of it.
  Emulator: HTTP 200 with a successful listing - 'status: expected 400, got 200', '$.__type: missing (expected ClientException)', '$.message: missing'. No validation of the status list members happens at all.
  Why: a caller filtering on a status the service does not define (a typo, or a status borrowed from a different ECS resource such as the task 'RUNNING' state) is handed an answer rather than the refusal, so a mis-spelled filter is indistinguishable from 'no gateway routes in that state' and the client silently acts on an empty or unfiltered result.
  Fix: ListGatewayRoutes' input validation - each member of the `status` list must be checked against GatewayRouteStatus before the listing is served, raising ClientException with the message template above.
  Traces: ecs-gateway-route-listing-refusals#task#9 (2 affected steps, the other being ecs-list-gateway-routes-status-item-ceiling#task#4).

Cause 2 of 2: ListGateways accepts a status filter value outside GatewayStatus.
  AWS: Smithy: ListGateways input {names, status: GatewayStatusList (length max 5, uniqueItems), maxResults, nextToken}; GatewayStatus enum = ACTIVE | UPDATE_IN_PROGRESS | UPDATE_COMPLETE | UPDATE_FAILED | DELETED; modelled errors include ClientException (client, httpError 400). Note that 'INACTIVE' - a status ECS uses for clusters and services - is NOT a GatewayStatus member. Recorded behavior: HTTP 400, __type 'ClientException', message 'Invalid status filter value: INACTIVE', with the same template as cause 1 (fixed prefix 'Invalid status filter value: ' plus the request's offending value).
  Emulator: HTTP 200 with a successful listing - 'status: expected 400, got 200', '$.__type: missing (expected ClientException)', '$.message: missing'.
  Why: same client consequence as cause 1, and especially likely here because INACTIVE is a valid status elsewhere in ECS: a caller reusing it against ListGateways is told there are no such gateways instead of that the filter is invalid.
  Fix: ListGateways' input validation for the `status` list members.
  Traces: ecs-list-gateways-status-filter-item-ceiling#task#4.

Related open issue: 20261229T184926Z-ecs-registertaskdefinition-and-gateway-listing-enum-validation-diverges.md describes the same fault class, but its Issue-Keys and its cause 5 cover ListGatewayClusterAssociations only; the replay marks neither of the two clusters above as owned by it, so ListGatewayRoutes and ListGateways are not covered there and must be closed here.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up true, score 96.0%, 91/2308 steps mismatched). Both clusters report owned_by [] and stub_path "".

[mismatch] ListGatewayRoutes - fixture ecs-gateway-route-listing-refusals, step task#9, expected 400 / actual 200 (2 affected steps: ecs-gateway-route-listing-refusals#task#9, ecs-list-gateway-routes-status-item-ceiling#task#4):
  status: expected 400, got 200
  $.__type: missing (expected 'ClientException', got None)
  $.message: missing (expected 'Invalid status filter value: RUNNING', got None)

[mismatch] ListGateways - fixture ecs-list-gateways-status-filter-item-ceiling, step task#4, expected 400 / actual 200:
  status: expected 400, got 200
  $.__type: missing (expected 'ClientException', got None)
  $.message: missing (expected 'Invalid status filter value: INACTIVE', got None)

Model basis: smithy_query on the ECS model - ListGatewayRoutes.status -> GatewayRouteStatusList (max 7, uniqueItems) over GatewayRouteStatus [ACTIVE, CREATE_IN_PROGRESS, CREATE_FAILED, UPDATE_IN_PROGRESS, UPDATE_FAILED, DELETE_IN_PROGRESS, DELETE_FAILED]; ListGateways.status -> GatewayStatusList (max 5, uniqueItems) over GatewayStatus [ACTIVE, UPDATE_IN_PROGRESS, UPDATE_COMPLETE, UPDATE_FAILED, DELETED]. Both operations model ClientException at httpError 400. 'RUNNING' is not a GatewayRouteStatus and 'INACTIVE' is not a GatewayStatus.

## Steps to Reproduce
1. Replay fixture ecs-gateway-route-listing-refusals, step task#9: ListGatewayRoutes with status=['RUNNING'] returns HTTP 200 with a listing instead of HTTP 400 ClientException 'Invalid status filter value: RUNNING'.
2. Replay fixture ecs-list-gateways-status-filter-item-ceiling, step task#4: ListGateways with status=['INACTIVE'] returns HTTP 200 with a listing instead of HTTP 400 ClientException 'Invalid status filter value: INACTIVE'.
3. Also re-run ecs-list-gateway-routes-status-item-ceiling#task#4, the other member of cause 1's cluster.
4. By hand: call ListGatewayRoutes(status=[<any value not in GatewayRouteStatus>]) and ListGateways(status=[<any value not in GatewayStatus>]) and confirm each is refused 400 ClientException with 'Invalid status filter value: <the value sent>'.
