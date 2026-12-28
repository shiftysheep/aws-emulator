Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-create-service-sixth-placement-strategy-rule-rejected
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-create-service-sixth-placement-strategy-rule-rejected ecs-service-awsvpc-subnet-count-limit ecs-gateway-cluster-association-listing-refusals
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|CreateService|4xx->4xx|$.message
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->2xx|$.__type
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->2xx|$.message
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: d9015e5ed28d54d74ffee430ba4f9065c5b3eb85

# ECS request validation diverges: CreateService strategy-limit message and ListGatewayClusterAssociations status filter

> _Note: this issue was identified against the code base at commit `d9015e5ed28d54d74ffee430ba4f9065c5b3eb85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
2 net-new causes in the ECS request-validation layer: a refusal that AWS words differently, and a refusal AWS makes that the emulator does not make at all. Both are input validation of a single ECS request, before any state change.

Cause 1 of 2 — CreateService over-length placementStrategy is refused with an emulator-authored message (fixture ecs-create-service-sixth-placement-strategy-rule-rejected, step task#4).
AWS: CreateService accepts placementStrategy (Smithy: CreateService.placementStrategy -> PlacementStrategies, a list of PlacementStrategy with no modelled @length; the limit is a service quota, not a model constraint, so this is recorded behavior for the message). A request carrying more placement-strategy rules than the per-service maximum is refused with HTTP 400 and __type InvalidParameterException, whose message is the fixed sentence 'Maximum number of strategies is <N>.' — fixed text 'Maximum number of strategies is ' plus the limit value and a trailing period; the recording shows the limit as 5. Nothing else in the message varies with the request.
Emulator: answers HTTP 400 and the correct __type, but the message body is 'placement strategy rules can have at most 5 items.' — a generic emulator-authored list-length sentence, not AWS's wording.
Why: a client that branches on, logs, or asserts the refusal text (and ECS console/CLI surfaces this message verbatim) sees a message that never appears in AWS, so the error is unrecognisable and quota-limit detection by message match fails even though the status and error code are right.
Fix: the CreateService handler's placementStrategy validation — the message template for the strategy-count limit must be AWS's fixed sentence with the limit interpolated, not the shared list-length message used for generic @length refusals.
Traces: ecs-create-service-sixth-placement-strategy-rule-rejected#task#4; ecs-service-awsvpc-subnet-count-limit#task#4.

Cause 2 of 2 — ListGatewayClusterAssociations accepts a status filter value outside the modelled enum instead of refusing it (fixture ecs-gateway-cluster-association-listing-refusals, step task#7).
AWS: ListGatewayClusterAssociations.status is a GatewayClusterAssociationStatusList whose member is the GatewayClusterAssociationStatus enum (Smithy values: ACTIVE, DISASSOCIATING, INACTIVE; list @length max 3, uniqueItems). A status filter carrying any other token is refused with HTTP 400 and __type ClientException, message 'Invalid status filter value: <value>' — fixed text 'Invalid status filter value: ' plus the offending token copied verbatim from the request (the recording exercises DELETED). Errors modelled on the operation include ClientException (httpError 400) and InvalidParameterException.
Emulator: answers HTTP 200 with a normal listing body; no __type and no message are emitted at all, so the unknown filter token is silently ignored rather than refused.
Why: a client passing a mistyped or deprecated status (a value from a newer or older enum) gets a successful page back whose contents were filtered by nothing, so it concludes the filter was applied and acts on a result set that is actually unfiltered — a silently wrong answer instead of the 400 AWS returns.
Fix: the ListGatewayClusterAssociations handler's input validation — reject any status member outside the GatewayClusterAssociationStatus enum with ClientException/400 and the message above before serving the listing, rather than dropping unknown members.
Traces: ecs-gateway-cluster-association-listing-refusals#task#7.

Neither cause is covered by an existing open issue: the replay marked both with an empty owned_by. The nearest open issues are '20261216T235015Z-ecs-parameter-refusals-answer-aws-s-error-class.md' (refusals answering with emulator-authored messages, but keyed to DescribeCapacityProviders' MaxResults wording) and '20261216T235015Z-ecs-operations-accept-parameter-combinations-aws-refuses-with.md' (operations accepting combinations AWS refuses); neither carries these two replay keys, so they do not cover these steps.

## Evidence
Cause 1 — fixture ecs-create-service-sixth-placement-strategy-rule-rejected, step task#4, CreateService:
  expected status 400, actual status 400 (status agrees)
  $.message: value_mismatch — expected 'Maximum number of strategies is 5.', got 'placement strategy rules can have at most 5 items.'
  Same cluster: ecs-service-awsvpc-subnet-count-limit#task#4.
  Fixed text of the AWS message: 'Maximum number of strategies is ' + <limit> + '.'; the only variable part is the limit.

Cause 2 — fixture ecs-gateway-cluster-association-listing-refusals, step task#7, ListGatewayClusterAssociations:
  status: expected 400, got 200
  $.__type: missing — expected 'ClientException', got None
  $.message: missing — expected 'Invalid status filter value: DELETED', got None
  Fixed text of the AWS message: 'Invalid status filter value: ' + <the rejected token from the request>; the recording's token is DELETED.
  Smithy: GatewayClusterAssociationStatus enum = [ACTIVE, DISASSOCIATING, INACTIVE]; ListGatewayClusterAssociations errors include ClientException (400) and InvalidParameterException (400).

## Steps to Reproduce
Cause 1: replay fixture ecs-create-service-sixth-placement-strategy-rule-rejected and inspect step task#4 — CreateService with six placementStrategy rules on an otherwise valid service; compare $.message with AWS's 'Maximum number of strategies is 5.' (also reproduced by ecs-service-awsvpc-subnet-count-limit#task#4).

Cause 2: replay fixture ecs-gateway-cluster-association-listing-refusals and inspect step task#7 — ListGatewayClusterAssociations with status=[DELETED] (a token outside the GatewayClusterAssociationStatus enum); AWS answers 400 ClientException 'Invalid status filter value: DELETED', the emulator answers 200 with a listing body.
