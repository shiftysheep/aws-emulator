Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-gateway-route-listing-refusals
Issue-Step: task#9
Issue-Severity: HIGH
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
Issue-Commit: 197bd17188aa05c32f66cde91859fb986581c53f

# ecs gateway listing operations accept status filter values outside the modelled enum instead of refusing them

> _Note: this issue was identified against the code base at commit `197bd17188aa05c32f66cde91859fb986581c53f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayRoutes

## Description
2 net-new causes, both in the input validation of an ECS gateway listing read: a `status` filter member whose token is outside the operation's modelled status enum is silently ignored and the listing is served, where AWS refuses the request. Both are request-only validation, before any state is read or returned.

Cause 1 of 2 — ListGatewayRoutes accepts a status filter value outside GatewayRouteStatus (fixture ecs-gateway-route-listing-refusals, step task#9).
AWS: ListGatewayRoutes.status is a GatewayRouteStatusList (Smithy: list @length max 7, uniqueItems) whose member targets the GatewayRouteStatus enum, whose complete value set is ACTIVE, CREATE_IN_PROGRESS, CREATE_FAILED, UPDATE_IN_PROGRESS, UPDATE_FAILED, DELETE_IN_PROGRESS, DELETE_FAILED. A filter member carrying any other token is refused with HTTP 400 and __type ClientException (Smithy: ListGatewayRoutes errors include ClientException httpError 400, InvalidParameterException, GatewayNotFoundException, AccessDeniedException, UnsupportedFeatureException). The message is the fixed sentence 'Invalid status filter value: ' followed by the offending token copied verbatim from the request — the fixed text is 'Invalid status filter value: ' and the only variable part is that request-supplied token (the recording exercises RUNNING, which is a task status, not a gateway-route status). Status, error code and message text are recorded behavior for the wording; the enum itself is modelled.
Emulator: answers HTTP 200 with a normal gatewayRoutes listing body and emits no __type and no message at all, so the unrecognised filter token is dropped instead of refused.
Why: a client that passes a mistyped, deprecated or wrong-domain status token gets a successful page whose contents were filtered by nothing it asked for. It concludes its filter was honoured and acts on a result set that is in fact unfiltered — a silently wrong answer in place of the 400 AWS returns, which no retry or error branch can detect.
Fix: the ListGatewayRoutes handler's input validation — validate every `status` member against the GatewayRouteStatus enum and refuse the request with ClientException/400 and the message above before the listing is assembled, instead of discarding unknown members.
Traces: ecs-gateway-route-listing-refusals#task#9; ecs-list-gateway-routes-status-item-ceiling#task#4.

Cause 2 of 2 — ListGateways accepts a status filter value outside GatewayStatus (fixture ecs-list-gateways-status-filter-item-ceiling, step task#4).
AWS: ListGateways.status is a GatewayStatusList (Smithy: list @length max 5, uniqueItems) whose member targets the GatewayStatus enum, whose complete value set is ACTIVE, UPDATE_IN_PROGRESS, UPDATE_COMPLETE, UPDATE_FAILED, DELETED. A filter member outside that set is refused with HTTP 400 and __type ClientException (Smithy: ListGateways errors include ClientException httpError 400, InvalidParameterException, AccessDeniedException, UnsupportedFeatureException). The message is again the fixed sentence 'Invalid status filter value: ' plus the request's offending token verbatim; the recording exercises INACTIVE, which is a cluster/association status rather than a gateway status. Wording is recorded behavior; the enum is modelled.
Emulator: answers HTTP 200 with a gateways listing body, with no __type and no message, so the request AWS refuses succeeds.
Why: same client-visible defect as cause 1 on the gateway listing itself — an unfiltered page is mistaken for a filtered one, and the caller's enum-validation error surfaces as plausible data instead of a 400.
Fix: the ListGateways handler's input validation — validate every `status` member against the GatewayStatus enum and refuse with ClientException/400 and the message above before serving the page.

Neither cause is covered by an open issue: the replay reported both clusters with an empty owned_by. The nearest open issues are '20261219T053758Z-ecs-request-validation-diverges-createservice-strategy-limit-message.md', which carries the identical fault for the sibling operation ListGatewayClusterAssociations (that operation's replay key is owned by it, so it is excluded here), and '20261226T051024Z-ecs-listgatewayclusterassociations-refuses-a-status-filter-at-the.md', which concerns that operation's list-length ceiling. Neither carries the ListGatewayRoutes or ListGateways replay keys, so neither covers these steps; fixing all three together in a shared status-filter validator is likely the right shape.

## Evidence
Cause 1 — fixture ecs-gateway-route-listing-refusals, step task#9, ListGatewayRoutes:
  status: expected 400, got 200
  $.__type: missing — expected 'ClientException', got None
  $.message: missing — expected 'Invalid status filter value: RUNNING', got None
  Cluster members (affected_count 2): ecs-gateway-route-listing-refusals#task#9, ecs-list-gateway-routes-status-item-ceiling#task#4.
  Message template: fixed text 'Invalid status filter value: ' + <the rejected token taken verbatim from the request>; 'RUNNING' is this recording's value, not part of the template.
  Smithy: GatewayRouteStatus enum = [ACTIVE, CREATE_IN_PROGRESS, CREATE_FAILED, UPDATE_IN_PROGRESS, UPDATE_FAILED, DELETE_IN_PROGRESS, DELETE_FAILED]; ListGatewayRoutes.status -> GatewayRouteStatusList (@length max 7, uniqueItems); errors include ClientException (400).

Cause 2 — fixture ecs-list-gateways-status-filter-item-ceiling, step task#4, ListGateways:
  status: expected 400, got 200
  $.__type: missing — expected 'ClientException', got None
  $.message: missing — expected 'Invalid status filter value: INACTIVE', got None
  Cluster members (affected_count 1): ecs-list-gateways-status-filter-item-ceiling#task#4.
  Message template: fixed text 'Invalid status filter value: ' + <the rejected token from the request>; 'INACTIVE' is this recording's value.
  Smithy: GatewayStatus enum = [ACTIVE, UPDATE_IN_PROGRESS, UPDATE_COMPLETE, UPDATE_FAILED, DELETED]; ListGateways.status -> GatewayStatusList (@length max 5, uniqueItems); errors include ClientException (400).

Both clusters were reported by the replay with stub_path empty and owned_by empty, i.e. net-new and not blocked by an unimplemented operation.

## Steps to Reproduce
Cause 1: replay fixture ecs-gateway-route-listing-refusals and inspect step task#9 — ListGatewayRoutes with status=[RUNNING], a token outside the GatewayRouteStatus enum. AWS answers 400 with __type ClientException and message 'Invalid status filter value: RUNNING'; the emulator answers 200 with a gatewayRoutes listing and no error members. Also reproduced by ecs-list-gateway-routes-status-item-ceiling#task#4.

Cause 2: replay fixture ecs-list-gateways-status-filter-item-ceiling and inspect step task#4 — ListGateways with status=[INACTIVE], a token outside the GatewayStatus enum. AWS answers 400 with __type ClientException and message 'Invalid status filter value: INACTIVE'; the emulator answers 200 with a gateways listing and no error members.

After fixing, re-replay both fixtures above (ecs-gateway-route-listing-refusals#task#9 and ecs-list-gateways-status-filter-item-ceiling#task#4) to confirm both causes are closed.
