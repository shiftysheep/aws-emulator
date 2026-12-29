Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.change-set-operations-page-back-what-was-written
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context.change-set-operations-page-back-what-was-written|run#41|AssertionError|assert entity == {"nodeId": node_ids[index]}, (
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 55c77899d8bd4010bdd665bdc94c69b945951989

# context ListChangeSetOperations reports a published node put's entity.nodeId as the ~operations/<index> placeholder instead of the ontology-derived node ID

> _Note: this issue was identified against the code base at commit `55c77899d8bd4010bdd665bdc94c69b945951989`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChangeSetOperations

## Description
One net-new root cause on the change-set read path.

Cause 1 of 1: ListChangeSetOperations serves the synthetic placeholder for a node put's `entity.nodeId` on a change set that has already reached PUBLISHED, where AWS serves the node ID the node type's ontology derives from the item's identity properties.
Failing check: context.change-set-operations-page-back-what-was-written

AWS: Smithy documents the read as "Returns what one change set wrote: every operation it holds (the nodes and relationships it adds, updates, or deletes), one page at a time, in order", with `items` (ChangeSetOperationList, len 0..1000) required. PutOperation.entity: "Omit it to write a node: a node's ID comes from its properties, so AWS Context ignores entity.nodeId. ListChangeSetOperations returns a node put's entity.nodeId as a placeholder of the form ~operations/<index>, which isn't the node's ID in the agent context." Entity.nodeId: "The ID of the node." The recorded behavior the check replays shows that for a change set whose status has settled at PUBLISHED, each node put is paged back under the node ID the Data ontology builds from the node type's identity property — a put of nodeType AWS::CONTEXT::CONCEPT with conceptId=<id> is reported as entity {"nodeId": "concept:<id>"}, and a put of nodeType AWS::CONTEXT::METRIC with metricId=<id> as entity {"nodeId": "metric:<id>"}; the general rule is `<lowercased ontology type token>:<value of that type's identity property>`, taken from the request's own properties. Hypothesis: the documented `~operations/<index>` placeholder describes a change set whose puts have not yet been applied (DRAFT/PENDING), and once the change set is PUBLISHED the read reports the ID the write actually created; the model does not state that qualification, so this part is recorded behavior only.

Emulator: for every put whose `entity` is absent or carries a `nodeId` (i.e. every node put), the read unconditionally substitutes `Entity::nodeId("~operations/<index>")`, regardless of the change set's status. Replay of a two-item PUBLISHED change set (operations[0] = put of AWS::CONTEXT::CONCEPT/conceptId=active-customer, operations[1] = put of AWS::CONTEXT::METRIC/metricId=monthly-revenue), paged at maxResults=1, came back as operation 0 with entity {'nodeId': '~operations/0'} where AWS reports {'nodeId': 'concept:active-customer'}. HTTP status is 200 in both cases; this is a response-body representation divergence, not a refusal.

Why: a client reads a change set back to learn the IDs of the nodes it just created — those IDs are what every later call addresses (an update or delete naming `entity.nodeId`, a graph traversal from the node, an edge put naming it as `from`/`to`). Against the emulator every node a change set wrote is reported under a per-item placeholder that "isn't the node's ID in the agent context", so the IDs are never discoverable and any client that chains a write to a subsequent read-or-address step gets a nonexistent node id and fails or silently addresses nothing.

Fix: the change-set state projection — the node-put reporting path that chooses the entity a read answers with, and the node-ID derivation it should consult for a change set that has been applied. It needs the ontology's ID rule for the node type (identity property per type) and the change set's status, instead of an index-only placeholder. See Traces for file and line citations.

Traces: failing check context.change-set-operations-page-back-what-was-written (assertion at check_context_change_set_operations_page_back_what_was_written.py:232: "operation 0 listed entity {'nodeId': '~operations/0'}, not node 'concept:active-customer'"). Emulator code: services/service-com-amazonaws-context-context/src/state/change_set_operations.rs lines 257-287 (`node_put_placeholder` / `reported_operation`) and lines 309-348 (`change_set_operation_page`), reached from services/service-com-amazonaws-context-context/src/ops/list_change_set_operations.rs lines 224-235. The in-crate unit test at change_set_operations.rs:467-513 asserts the placeholder, so it encodes the same divergence and will need updating with the fix.

Related open issues, none of which cover this cause: 20261227T131502Z-context-a-glue-data-catalog-connection-never-ingests.md (ingestion-sourced change sets are never published — this check creates its change set explicitly via CreateChangeSet and does reach PUBLISHED), 20261227T173705Z-context-change-set-refusals-are-emulator-worded-missing.md (CreateChangeSet refusal wording), 20261228T160445Z-context-updatechangeset-stub.md (UpdateChangeSet unimplemented).

## Evidence
Request sequence: CreateChangeSet(agentContextId=<ac>, operations=[{put:{properties:{nodeType:{stringValue:'AWS::CONTEXT::CONCEPT'}, conceptId:{stringValue:'active-customer'}, canonicalName:{...}, definition:{...}}}}, {put:{properties:{nodeType:{stringValue:'AWS::CONTEXT::METRIC'}, metricId:{stringValue:'monthly-revenue'}, name:{...}, unit:{...}}}}]) -> change set reaches status PUBLISHED; then ListChangeSetOperations(agentContextId=<ac>, changeSetId=<cs>, maxResults=1) paged to exhaustion.

Expected (AWS, recorded): two pages, items[0].put.entity == {'nodeId': 'concept:active-customer'} and items[1].put.entity == {'nodeId': 'metric:monthly-revenue'} — the node ID the node type's ontology derives from that item's identity property — with items[i].put.properties equal to the properties as written.

Actual (emulator): HTTP 200, items[0].put.entity == {'nodeId': '~operations/0'} (and by the same code path items[1].put.entity == {'nodeId': '~operations/1'}). AssertionError: "operation 0 listed entity {'nodeId': '~operations/0'}, not node 'concept:active-customer'".

The placeholder text `~operations/` and the index are the emulator's fixed template (change_set_operations.rs:258,262); the expected value's fixed part is the `<type-token>:<identity-value>` shape, with the type token coming from the put's nodeType and the identity value from the put's own identity property — not from any one recording.

## Steps to Reproduce
1. Create a GLUE_DATA_CATALOG connection and an agent context mapped to the Data ontology; wait for the agent context to reach ACTIVE.
2. CreateChangeSet with two node puts and no `entity`: one with properties nodeType=AWS::CONTEXT::CONCEPT, conceptId=active-customer; one with nodeType=AWS::CONTEXT::METRIC, metricId=monthly-revenue.
3. Poll GetChangeSet until status == PUBLISHED.
4. Call ListChangeSetOperations(agentContextId, changeSetId, maxResults=1) and follow nextToken to collect both items.
5. Observe each item's put.entity: the emulator returns {'nodeId': '~operations/0'} and {'nodeId': '~operations/1'}; AWS returns {'nodeId': 'concept:active-customer'} and {'nodeId': 'metric:monthly-revenue'}.
Equivalently: re-replay check context.change-set-operations-page-back-what-was-written.
