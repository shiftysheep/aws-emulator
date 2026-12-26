Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-transaction-failure-class-discrimination
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-transaction-failure-class-discrimination
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$.Responses[*].Item
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: d6b79342021b0963a6f8431c5124b35c616838c3

# dynamodb: TransactGetItems omits the Item member for a slot the wire corpus records as an empty Item map

> _Note: this issue was identified against the code base at commit `d6b79342021b0963a6f8431c5124b35c616838c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactGetItems

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: a TransactGetItems response slot comes back as the EMPTY ItemResponse structure, with no Item member at all, where the wire recording of this step carries the Item member present and holding an empty attribute map. Fixture dynamodb-transaction-failure-class-discrimination, step task#14.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810, awsJson1_0): TransactGetItems output member Responses -> ItemResponseList (@length min 1 max 100) of ItemResponse; ItemResponse is a structure with exactly ONE member, Item -> AttributeMap, and that member is OPTIONAL (no @required, no @default) -- doc "Details for the requested item." / "Map of attribute data consisting of the data type and attribute value." The model therefore permits BOTH serializations, and the model says nothing about which one a given slot takes: recorded behavior only. For the slot this step reads, the recording is the Item-present form -- the response is HTTP 200 and Responses[0] carries an "Item" key whose value is an empty map ({}), one slot per submitted Get, in request order.
Emulator: answers HTTP 200 with the right slot count and the right slot ordering, but Responses[0] has no "Item" key at all -- the ItemResponse is serialized as the empty structure. Replay detail, verbatim: $.Responses[0].Item: missing (expected {}, got None).
Why: `"Item" in response["Responses"][i]` is the only test a client has for a slot's outcome, and the SDKs expose it exactly that way (absent optional member versus present map). A client written against the recorded response reads Responses[0]["Item"] and raises a KeyError against the emulator, or takes the not-found branch for a slot the recording reports as present, so a read-before-write guard or a cache fill behaves differently against the emulator than against the recording.
Fix: the TransactGetItems response serializer in the dynamodb service crate -- the component that builds ItemResponseList from the resolved Get slots and decides whether the Item member is emitted. This is NOT a free flip: open behavioural issue 20261221T183429Z-dynamodb-2-net-new-causes-transactgetitems-returns-item.md (its Cause 1, five failing checks) requires the OPPOSITE serialization -- a slot that resolves to nothing must omit Item entirely -- so the two corpora currently record two different shapes for an empty slot, exactly as the open TransactWriteItems issue 20261226T090000Z describes for a refusal message. Whoever takes this must first establish which slot condition this wire step exercises (the recorded request for task#14 of this fixture) and whether it differs from the resolves-to-nothing cases that behavioural issue covers, then settle one serialization per condition rather than satisfying one corpus and re-breaking the other. Nothing else about the response needs to change: the 200, the slot count, the positional ordering and the per-slot billing all match the recording.
Traces: dynamodb-transaction-failure-class-discrimination#task#14.

The key values and table names in the recorded response are that run's values filling the template; they are not part of the requirement, which is purely the presence of the Item member.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 11401/11606 steps passed (98.2%), emulator_up true, bootstrap_signal false, 38 divergence clusters. The dynamodb service answers the corpus, so this is a fidelity defect, not a service that is down. 35 of the 38 clusters are marked OWNED; this one carries an empty owned_by and an empty stub_path.

Cluster key service=dynamodb|TransactGetItems|status=200->200|keys=$.Responses[0].Item, verdict mismatch, affected_count 1 (dynamodb-transaction-failure-class-discrimination#task#14). Expected status 200, actual status 200 -- the status, the slot count, the slot order and every other key of the response match. The only diverging key, verbatim from the replay detail:
  $.Responses[0].Item: missing (expected {}, got None)
That is: the recording has Responses[0] == {"Item": {}} and the emulator returns Responses[0] == {}.

Model used (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): TransactGetItemsOutput.Responses -> ItemResponseList @length 1..100 of ItemResponse; ItemResponse = structure { Item -> AttributeMap } with Item OPTIONAL. Both shapes are legal under the model, so the recording is the only authority for which one this slot takes -- and the behavioural corpus records the other one for a resolves-to-nothing slot (open issue 20261221T183429Z, Cause 1: five checks assert `Responses == [{}]`, i.e. Item ABSENT). The conflict is stated here rather than resolved, because neither corpus can be satisfied by flipping the serializer alone.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the wire corpus (simparity-wire-aws-v1); the cluster is dynamodb-transaction-failure-class-discrimination#task#14.
1. Read the recorded request for step task#14 of fixture dynamodb-transaction-failure-class-discrimination and reproduce its staging (CreateTable, wait for table_exists, and the PutItem/DeleteItem sequence the earlier steps of the fixture perform), then issue that step's TransactGetItems unchanged.
2. Assert HTTP 200 and that Responses has one slot per submitted Get, in request order (already correct).
3. Assert Responses[0] == {"Item": {}} -- the Item member PRESENT with an empty attribute map. The emulator returns Responses[0] == {} with no Item member.
4. Before changing the serializer, reconcile this with open issue 20261221T183429Z-dynamodb-2-net-new-causes-transactgetitems-returns-item.md, whose five behavioural checks require `Responses == [{}]` (Item absent) for a slot that resolves to nothing: establish whether this wire step's slot is a different condition (e.g. an item that exists but projects to no attributes, versus a key that is absent or deleted) and serialize per condition, rather than flipping the member on for every slot.
5. Regression guards: a slot whose Get resolves to attributes must still carry them under Item; the slot count, the positional ordering and the per-Get ConsumedCapacity (2 read units per Get, missing or not) must be unchanged; and the error-class legs of this fixture (top-level ResourceNotFoundException / ValidationException versus TransactionCanceledException with CancellationReasons) must keep passing.
6. Re-replay dynamodb-transaction-failure-class-discrimination#task#14 to confirm.
