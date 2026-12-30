Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.traverse-glue-table-returns-its-ingested-columns
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context.traverse-glue-table-returns-its-ingested-columns|_until#30|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# context Glue catalog ingestion projects table→column edges and node reachability with non-AWS names: edgeType `HAS_COLUMN` instead of `AWS::CONTEXT::HAS_COLUMN`, and `connectionArns` instead of `aws:context:connection-arns` (2 causes)

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TraverseAgentContext

## Description
Two net-new causes in the AWS Glue Data Catalog ingestion projection of the context service. Both are grounded in behavioral check context.traverse-glue-table-returns-its-ingested-columns; the check fails on cause 1 (it never reaches the assertions that cause 2 breaks, which is visible in the replayed response bodies).

Cause 1 of 2: the catalog-sync projection writes the table→column edge with the bare edge type `HAS_COLUMN`, not AWS's reserved, namespaced `AWS::CONTEXT::HAS_COLUMN`.
AWS: recorded behavior only — the Smithy model documents `HAS_COLUMN` solely as a generic example of a well-formed *customer* edge type (PutOperation: "up to 128 characters in one or more segments separated by ::, each segment starts with an uppercase letter … for example HAS_COLUMN"), and says nothing about the type AWS's own ingestion writes. The recording shows that AWS's ingestion projection namespaces its reserved types exactly as its node types are namespaced (AWS::CONTEXT::DATABASE / AWS::CONTEXT::TABLE / AWS::CONTEXT::COLUMN): ListChangeSetOperations on the published DATA_SOURCE_INGESTION change sets returns one put per column whose entity.edgeId is {from: the table node, to: the column node} and whose properties.edgeType.stringValue is `AWS::CONTEXT::HAS_COLUMN`, and TraverseAgentContext with traversalStrategy={edgeTypes:["AWS::CONTEXT::HAS_COLUMN"], direction: OUTGOING, maxDepth: 1} from the table node returns exactly that table's column nodes at depth 1, each with one pathEdge of that same type.
Emulator: the ingestion projection writes the edge type unprefixed. Every table→column edge therefore carries properties.edgeType.stringValue = "HAS_COLUMN", so a reader filtering on the AWS type finds none, and the depth-1 traversal filtered on `AWS::CONTEXT::HAS_COLUMN` returns no items. The check times out after 1200 s waiting for the ingested HAS_COLUMN edges; the replayed ListChangeSetOperations body shows the database node, the table node and a `HAS_TABLE` edge put (also unprefixed) instead.
Why: a client that selects or filters edges by AWS's documented reserved type — the only way to walk a table's columns — sees an empty graph, even though the nodes were ingested; a client that round-trips the type it reads back writes a customer edge type into a reserved namespace.
Hypothesis: the same constant table also writes the database→table edge bare (`HAS_TABLE`), so the correct form is very likely `AWS::CONTEXT::HAS_TABLE`; only `HAS_COLUMN` is covered by the recording.
Fix: the catalog-ingestion projection's edge-type constants and everything that matches on them (the context service's ingestion state module that builds the change-set operations, and the traversal filter that compares traversalStrategy.edgeTypes against stored edges).
Failing check ids: context.traverse-glue-table-returns-its-ingested-columns.

Cause 2 of 2: a projected node reports which connections reach it under the property key `connectionArns` as a stringListValue, not under AWS's reserved key `aws:context:connection-arns` as a JSON-encoded stringValue.
AWS: recorded behavior only — the recording reads a column node's properties["aws:context:connection-arns"]["stringValue"], JSON-parses it, and expects the list of connection ARNs that reach the resource (here exactly the one connection's ARN). The key is in the reserved `aws:context:` namespace and its value is a JSON array serialized into a single string value.
Emulator: every projected node (database, table and column alike) instead carries properties["connectionArns"] = {"stringListValue": [<connection arn>, …]}; there is no `aws:context:connection-arns` key at all. This is visible in the replayed ListChangeSetOperations body for the database and table node puts, and the same property builder is used for column nodes.
Why: a client reading reachability from the reserved key gets nothing (a missing-key failure), and a client that enumerates properties sees a customer-looking key where AWS publishes a reserved, service-owned one — so ontology/property validation and anything keyed on the reserved namespace diverges.
Fix: the catalog-ingestion projection's node-property builders (the key name and the value encoding of the connection-reachability property) in the context service's ingestion state module.
Failing check ids: context.traverse-glue-table-returns-its-ingested-columns.

## Evidence
Cause 1 — Expected: ListChangeSetOperations over the PUBLISHED DATA_SOURCE_INGESTION change sets contains, for each column of the ingested Glue table, a put with entity.edgeId {from: "glueTable:<url-encoded table ARN>", to: the column node} and properties.edgeType.stringValue == "AWS::CONTEXT::HAS_COLUMN"; TraverseAgentContext(nodeId=<table node>, maxResults=50, traversalStrategy={edgeTypes:["AWS::CONTEXT::HAS_COLUMN"], direction:"OUTGOING", maxDepth:1}) returns one item per column, each depth 1 with a single pathEdge of that type.
Actual: AssertionError: timed out waiting for ingested HAS_COLUMN edges from the table node; last read shows puts for {'nodeId': 'glueDatabase:…'} (nodeType AWS::CONTEXT::DATABASE), {'nodeId': 'glueTable:…'} (nodeType AWS::CONTEXT::TABLE), an edge put with properties {'edgeType': {'stringValue': 'HAS_TABLE'}} and 'glueCol…' nodes — no edge carries edgeType "AWS::CONTEXT::HAS_COLUMN". (Database/table/column names, ARNs, account and region in that body are per-run values, not requirements; the diverging value is the edgeType string.)

Cause 2 — Expected: each projected node's properties carry "aws:context:connection-arns" with a stringValue that JSON-parses to the list of connection ARNs reaching the resource.
Actual: the node puts carry 'connectionArns': {'stringListValue': ['arn:aws:context:<region>:<account>:connection/<connection id>']} and no "aws:context:connection-arns" key. (The ARN itself is a per-run value; the divergence is the property key and the stringListValue-vs-JSON-stringValue encoding.)

## Steps to Reproduce
1. Opt the Glue catalog into discovery (glue PutCatalogDiscovery Mode=OPTED_IN) and create an ingestion role.
2. glue CreateDatabase <db>.
3. context CreateConnection with dataSource GLUE_DATA_CATALOG scoped to {glueCatalog: <catalog arn>, glueDatabase: <db>} and ingestionConfig.roleArn.
4. context CreateAgentContext over that connection with pathSegments [{level: glueDatabase, id: <db>}]; wait for ACTIVE.
5. glue CreateTable <db>.orders with columns order_ref:string, amount_cents:bigint.
6. Poll ListChangeSets(status=PUBLISHED, generatedBy=DATA_SOURCE_INGESTION) and ListChangeSetOperations for each change set.
   Cause 1: no put has properties.edgeType.stringValue == "AWS::CONTEXT::HAS_COLUMN" from the table node (the emulator writes "HAS_COLUMN"), so the wait never completes.
   Cause 2: the node puts carry "connectionArns" (stringListValue) instead of "aws:context:connection-arns" (JSON stringValue).
7. Call TraverseAgentContext(nodeId="glueTable:<url-encoded table arn>", maxResults=50, traversalStrategy={edgeTypes:["AWS::CONTEXT::HAS_COLUMN"], direction:"OUTGOING", maxDepth:1}) and observe no column neighbours are returned.

Replay: behavioral check context.traverse-glue-table-returns-its-ingested-columns.
