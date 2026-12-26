Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-transact-get-items-list-index-and-nested-projection
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-transact-get-items-list-index-and-nested-projection dynamodb-transact-get-items-top-level-vs-cancellation-error-class dynamodb-transact-get-items-no-matching-projection-item-presence dynamodb-transactional-operations
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$.Responses[*].Item
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$.Responses[*]
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4c8bd76a8aae71cb9993e997b70c7f7eb3b90815

# TransactGetItems emits Item for slots resolving to nothing

> _Note: this issue was identified against the code base at commit `4c8bd76a8aae71cb9993e997b70c7f7eb3b90815`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactGetItems

## Description
THIS BUNDLE CONTAINS 4 CAUSES (4 wire divergence clusters sharing one root fault). All 4 must be closed before submitting. None of them is marked stub-blocked or OWNED in the wire replay report.

Shared fault: every TransactGetItems slot that resolves to no attributes is serialized as an ItemResponse carrying a PRESENT but EMPTY Item map, where AWS serializes the empty ItemResponse with the Item member absent.

Cause 1 of 4: a Get whose ProjectionExpression (including list-index and nested paths) selects nothing from an existing item.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810, awsJson1_0): TransactGetItems output member Responses -> ItemResponseList (@length min 1 max 100) of ItemResponse; ItemResponse is a structure whose single member Item -> AttributeMap is OPTIONAL (no @required, no @default). ItemResponse doc: "Details for the requested item."; Item doc: "Map of attribute data consisting of the data type and attribute value." The response list is positional: one slot per submitted Get, in request order, HTTP 200. A slot that resolves to no attributes is therefore the EMPTY JSON structure {} — the Item member is omitted, not present-and-empty. Recorded behavior for the exact JSON shape: the fixture's recorded response body is {"Responses": [{}]}.
Emulator: the same call answers 200 with {"Responses": [{"Item": {}}]} — the Item member is always emitted with an empty attribute map, so the structure is never empty. Replay diff: `$: value_mismatch (expected {'Responses': [{}]}, got {'Responses': [{'Item': {}}]})`. Slot order, slot count and status are correct; only Item's presence diverges.
Why: `'Item' in Responses[i]` is the only way a client (and every AWS SDK, which models Item as an optional member) can tell "this slot resolved to nothing" from "this slot resolved to an item". Against the emulator that test is true for every slot, so a found/not-found branch takes the found path for keys that are absent or projections that matched nothing: a read-before-write guard skips a needed insert, a cache fill stores an empty record under a real key, and code that then indexes into the empty map raises a client-side KeyError where AWS returns a clean miss.
Fix: the TransactGetItems response serializer in the dynamodb service crate (the component that builds ItemResponseList from resolved Get slots) — omit the Item member when the slot resolved to no attributes. Slot ordering, slot count, the 200 status and the per-slot read billing must be preserved.
Traces: dynamodb-transact-get-items-list-index-and-nested-projection#task#7 (representative), and in the same cluster dynamodb-transact-get-items-list-index-and-nested-projection#task#8 and dynamodb-transact-get-items-top-level-vs-cancellation-error-class#task#8.

Cause 2 of 4: a single-slot transaction whose Get matches no item at all — the slot must be absent of Item.
AWS: as Cause 1 (optional Item member); recorded response has Responses[0] with NO Item member.
Emulator: `$.Responses[0].Item: unexpected_present (expected None, got {})`, HTTP 200.
Why / Fix: as Cause 1.
Traces: dynamodb-transact-get-items-no-matching-projection-item-presence#task#5 (and #task#6 in the same cluster).

Cause 3 of 4: a multi-slot transaction in which SEVERAL Gets resolve to nothing — every such slot is wrongly populated, not just the first.
AWS: as Cause 1; recorded response has no Item member on either slot.
Emulator: `$.Responses[0].Item: unexpected_present (expected None, got {})` and `$.Responses[1].Item: unexpected_present (expected None, got {})`, HTTP 200.
Why / Fix: as Cause 1.
Traces: dynamodb-transact-get-items-no-matching-projection-item-presence#task#7.

Cause 4 of 4: the same defect inside the general transactional-operations flow, where a Get issued after the item was removed must come back as the empty slot.
AWS: as Cause 1; recorded Responses[0] == {}.
Emulator: `$.Responses[0]: value_mismatch (expected {}, got {'Item': {}})`, HTTP 200.
Why / Fix: as Cause 1.
Traces: dynamodb-transactional-operations#task#8 (and #task#10 in the same cluster).

Related but NOT covering these: open issue 20261221T183429Z-dynamodb-2-net-new-causes-transactgetitems-returns-item.md describes the same serialization fault from the BEHAVIORAL suite, but carries only behavioral check ids and none of these wire fixture/step keys, so the wire replay reports all four clusters unowned. The two should be closed together.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 11368/11606 steps passed (97.9%), bootstrap_signal false, emulator_up true, 39 divergence clusters, all on service dynamodb — so this is a fidelity defect, not a service that is down. The four clusters below carry stub_path "" and owned_by [].

Cluster 1 (index 35) fixture dynamodb-transact-get-items-list-index-and-nested-projection step task#7, operation TransactGetItems, expected status 200, actual status 200:
  $: value_mismatch (expected {'Responses': [{}]}, got {'Responses': [{'Item': {}}]})
  Other members of the cluster: dynamodb-transact-get-items-list-index-and-nested-projection#task#8, dynamodb-transact-get-items-top-level-vs-cancellation-error-class#task#8.

Cluster 2 (index 36) fixture dynamodb-transact-get-items-no-matching-projection-item-presence step task#5, expected 200, actual 200:
  $.Responses[0].Item: unexpected_present (expected None, got {})
  Also affected: dynamodb-transact-get-items-no-matching-projection-item-presence#task#6.

Cluster 3 (index 37) fixture dynamodb-transact-get-items-no-matching-projection-item-presence step task#7, expected 200, actual 200:
  $.Responses[0].Item: unexpected_present (expected None, got {})
  $.Responses[1].Item: unexpected_present (expected None, got {})

Cluster 4 (index 38) fixture dynamodb-transactional-operations step task#8, expected 200, actual 200:
  $.Responses[0]: value_mismatch (expected {}, got {'Item': {}})
  Also affected: dynamodb-transactional-operations#task#10.

Model citation (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): TransactGetItemsOutput.Responses -> ItemResponseList @length 1..100 of ItemResponse; ItemResponse = structure { Item -> AttributeMap } with Item OPTIONAL — the empty structure is the required serialization for a slot that resolved to nothing. Table names, key values and request ids in the recordings are per-run values filling a template and are not part of the requirement.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 corpus; the four fixtures named in Traces reproduce it directly.
2. Manually: CreateTable(TableName=<t>, KeySchema=[{pk,HASH}] (or pk/sk for the projection fixtures), BillingMode='PAY_PER_REQUEST'); wait table_exists; PutItem {pk:{S:'present'}, v:{S:'x'}}.
3. TransactGetItems(TransactItems=[{'Get': {'TableName': <t>, 'Key': {'pk': {'S':'missing'}}}}]). Assert HTTP 200 and the body is exactly {"Responses": [{}]} — no 'Item' key in the slot. The emulator returns {"Responses": [{"Item": {}}]}.
4. TransactGetItems a Get on the EXISTING item with a ProjectionExpression naming only attributes the item does not carry (including nested/list-index paths such as 'a.b[0]'). Assert HTTP 200 and 'Item' not in Responses[0].
5. TransactGetItems with two Gets that both resolve to nothing. Assert 'Item' is absent from BOTH Responses[0] and Responses[1].
6. PutItem a key, delete it, then TransactGetItems that key inside a mixed transaction. Assert Responses[0] == {}.
7. Regression guards that currently pass and must keep passing: slot ordering follows request order, the slot count equals the Get count, status stays 200, and present items still serialize their full Item map.
