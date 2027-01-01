Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-list-gateway-cluster-associations-status-item-ceiling
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-list-gateway-cluster-associations-status-item-ceiling
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|ListGatewayClusterAssociations|2xx->4xx|$.gatewayClusterAssociations
Issue-Key: ecs|ListGatewayClusterAssociations|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8

# ECS ListGatewayClusterAssociations refuses a status filter at the modelled three-item ceiling

> _Note: this issue was identified against the code base at commit `5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayClusterAssociations

## Resolution
Cause 1 FIXED. The recorded request of this step carries FOUR status entries — the three the
association enum publishes and one the gateway enum publishes — and AWS serves it, while the
recording of the sibling fixture refuses that same foreign entry sent ALONE. So a gateway
listing's `status` filter is not held entry by entry to its own enum: an entry naming no status
the listed resource is ever in selects none of them, so a filter naming at least ONE status that
resource can be in is served and filtered by the statuses the listing read, and only a filter in
which NO entry names one leaves the listing nothing to filter by and is refused
(`ClientException`, HTTP 400, `Invalid status filter value: <the first entry it could not read>`).
`state::gateway_status_filter_violation`, which all three gateway listings read their filter
through, now implements that; the suites that pinned the stricter reading of a mixed filter were
re-pinned to it.

## Description
ONE net-new cause: a ListGatewayClusterAssociations request whose status filter is within the modelled item ceiling is refused with HTTP 400 instead of being served.

Cause 1 of 1: ListGatewayClusterAssociations answers 400 where AWS answers 200 with an (empty) listing (fixture ecs-list-gateway-cluster-associations-status-item-ceiling, step task#4).
AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): ListGatewayClusterAssociations.status -> GatewayClusterAssociationStatusList, a list with @length max 3 and uniqueItems whose member is the GatewayClusterAssociationStatus enum [ACTIVE, DISASSOCIATING, INACTIVE]. A status filter carrying up to three distinct enum values is therefore inside the modelled bound, and the recording shows AWS accepting it: HTTP 200 with output member gatewayClusterAssociations present as an empty list (no association matches the filter) and no nextToken. The operation's modelled errors (ClientException 400, InvalidParameterException 400, AccessDeniedException 403, UnsupportedFeatureException 400, ServerException 500) apply only outside that bound — nothing in the model refuses a filter at the ceiling.
Emulator: answers HTTP 400 and serves no listing. Replay detail verbatim: 'status: expected 200, got 400' and '$.gatewayClusterAssociations: missing (expected [], got None)'. The refusal's __type and message are not reported as diverging keys by the comparator, so the only established facts are the status and the absent output member.
Why: a client enumerating gateway/cluster associations across all association states — the normal way to list everything, since the filter is an allow-list of up to all three enum values — gets a hard client error instead of a page. Pagination loops and inventory sweeps abort with a 400 that AWS never returns, and because the emulator refuses at the boundary rather than beyond it, the usable filter width is narrower than the API contract.
Fix: the ListGatewayClusterAssociations handler's input validation of the status member — the item-count bound must follow the modelled @length max 3 (and uniqueItems) and serve the listing at the ceiling instead of refusing it; the empty result must be the empty gatewayClusterAssociations list, not an error.
Traces: ecs-list-gateway-cluster-associations-status-item-ceiling#task#4 and #task#5 (one cluster, affected_count 2).

NOTE on the nearest open issue: 20261219T053758Z-ecs-request-validation-diverges-createservice-strategy-limit-message.md also touches ListGatewayClusterAssociations, but in the opposite direction — it reports the emulator ACCEPTING (200) a status token outside the enum where AWS refuses with 400. Replay reports owned_by EMPTY for this cluster, so that issue does not carry this replay key and closing it will not exercise these two steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (193 fixtures, 2138 steps, 67 mismatched, score 96.9%).

Fixture ecs-list-gateway-cluster-associations-status-item-ceiling, step task#4, operation ListGatewayClusterAssociations:
  expected_status 200, actual_status 400
  '$.gatewayClusterAssociations: missing (expected [], got None)'
  Divergence key: service=ecs|ListGatewayClusterAssociations|status=200->400|keys=$.gatewayClusterAssociations,status; affected_count 2 (also step task#5 of the same fixture).
  verdict mismatch, owned_by empty, stub_path empty.

Smithy cited: ListGatewayClusterAssociations input status -> GatewayClusterAssociationStatusList (@length max 3, uniqueItems) of GatewayClusterAssociationStatus [ACTIVE, DISASSOCIATING, INACTIVE]; output gatewayClusterAssociations -> GatewayClusterAssociationSummaryList, nextToken; paginated (inputToken/outputToken nextToken, pageSize maxResults, items gatewayClusterAssociations); errors ClientException 400, InvalidParameterException 400, UnsupportedFeatureException 400, AccessDeniedException 403, ServerException 500.

Requirement: a status filter of up to three distinct enum values is accepted and answered 200 with gatewayClusterAssociations present (empty when nothing matches). The emulator's 400 error code and message were not surfaced by the comparator and are therefore not asserted here.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Call replay_wire_corpus() for trace set simparity-wire-aws-v1.
3. Inspect fixture ecs-list-gateway-cluster-associations-status-item-ceiling, steps task#4 and task#5: ListGatewayClusterAssociations with a status filter at the modelled ceiling (up to three distinct GatewayClusterAssociationStatus values).
4. AWS answers HTTP 200 with gatewayClusterAssociations = [] ; the emulator answers HTTP 400 with no gatewayClusterAssociations member.
5. Re-replay both steps after the fix: each must answer 200 with the gatewayClusterAssociations list present.
