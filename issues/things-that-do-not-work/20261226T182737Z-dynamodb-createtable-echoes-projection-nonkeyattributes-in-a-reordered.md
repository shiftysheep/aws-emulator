Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-create-table-answer-index-projected-attribute-order
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-create-table-answer-index-projected-attribute-order dynamodb-create-table-answer-with-local-index-and-include-projected-global-index
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|CreateTable|2xx->2xx|$.TableDescription.GlobalSecondaryIndexes[*].Projection.NonKeyAttributes[*]
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 301a78aae877f6df74ffbe85360f648b90bc8c27

# DynamoDB CreateTable echoes Projection.NonKeyAttributes in a reordered list (2 causes)

> _Note: this issue was identified against the code base at commit `301a78aae877f6df74ffbe85360f648b90bc8c27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
Two root causes with one shared fault: CreateTable's TableDescription echoes a secondary index's Projection.NonKeyAttributes in an order other than the one the request supplied, so the list a client reads back is a permutation of the one it sent. There is ONE cause to close beyond the representative; both must be closed before submitting.

AWS: Smithy: Projection.NonKeyAttributes targets NonKeyAttributeNameList, a LIST (@length min 1 max 20, member NonKeyAttributeName @length min 1 max 255) - not a set, so element order is part of the wire value and is round-tripped. The model carries no ordering trait, so this is recorded behavior only: the recordings show AWS echoing the projected attribute names back in the same order they appeared in the CreateTable request's Projection.NonKeyAttributes, for both global and local secondary indexes, and the order is NOT normalised (one recording expects a 4-element list in ascending order because that is how it was sent, another expects a 2-element list in a non-sorted order because that is how it was sent).
Emulator: answers 200 with the right table, the right indexes and the right set of attribute names, but with the list permuted - in the 4-attribute case the echoed order is a rotation/shuffle of the requested order, and in the 2-attribute case the two names come back swapped. Hypothesis: the projected attribute names are held in an unordered container (a hash set or map) in table state, so the serialized order is the container's iteration order rather than the insertion order.
Why: NonKeyAttributes is modeled as a list, so a client comparing the CreateTable (or a later DescribeTable) answer with the template it submitted sees a difference where AWS shows none. Infrastructure tools that diff desired vs actual state - CloudFormation/CDK drift detection, Terraform plans, idempotent re-apply logic - treat a reordered list member as a change, so the emulator makes a converged index look permanently drifted and can drive a spurious index replacement. The member values themselves are correct, so nothing downstream catches it.
Fix: the CreateTable handler's table-state representation of Projection.NonKeyAttributes and the TableDescription serializer - the requested order must be preserved in state and re-emitted, which means an order-preserving sequence rather than a set.

Cause 1 of 2 - a 4-attribute INCLUDE projection on a global secondary index.
The request's four projected attribute names come back as a permutation of the submitted order (positions 0..3 all differ). Traces: dynamodb-create-table-answer-index-projected-attribute-order#task#1, and the same divergence on #task#2, which shows the reordering is stable across the create and the immediately following describe rather than a one-off.

Cause 2 of 2 - a 2-attribute INCLUDE projection on a global secondary index alongside a local secondary index.
The two projected attribute names come back swapped. This is a separate fixture and a separate index layout (GSI with INCLUDE projection beside an LSI), confirming the reordering is not specific to one index shape or one list length. Traces: dynamodb-create-table-answer-with-local-index-and-include-projected-global-index#task#1.

## Evidence
Both from the simparity-wire-aws-v1 replay (emulator up, 35 divergence clusters; both carry an empty owned_by and an empty stub_path). Both are CreateTable, status 200 -> 200.

Cause 1 - dynamodb-create-table-answer-index-projected-attribute-order#task#1 (2 affected steps: #task#1 and #task#2):
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[0]: expected 'a', got 'c'
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[1]: expected 'b', got 'a'
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[2]: expected 'c', got 'd'
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[3]: expected 'd', got 'b'
  (the four names are all present - only their positions differ)

Cause 2 - dynamodb-create-table-answer-with-local-index-and-include-projected-global-index#task#1:
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[0]: expected 'y', got 'x'
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[1]: expected 'x', got 'y'
  (note the expected order here is NOT sorted, which rules out 'AWS sorts the list' and shows the request order is what is echoed)

Model grounding (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json):
- com.amazonaws.dynamodb#Projection.NonKeyAttributes -> NonKeyAttributeNameList, @length {min 1, max 20}.
- com.amazonaws.dynamodb#NonKeyAttributeNameList: type list, @length {min 1, max 20}, member -> NonKeyAttributeName @length {min 1, max 255}. It is a list and carries no @uniqueItems, so order is significant on the wire.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture dynamodb-create-table-answer-index-projected-attribute-order steps task#1 and task#2 - CreateTable with a GSI whose Projection is INCLUDE with four NonKeyAttributes. Compare $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes element-by-element with the list submitted in the request: all four positions differ.
4. Cause 2: replay fixture dynamodb-create-table-answer-with-local-index-and-include-projected-global-index step task#1 - CreateTable with an LSI plus a GSI whose Projection is INCLUDE with two NonKeyAttributes. The two echoed names are swapped relative to the request.
5. In both cases the set of names matches and only the order diverges, so the check must compare the list positionally.
