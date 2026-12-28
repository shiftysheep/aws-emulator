Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.created-table-appears-as-lineage-node-fed-by-its-location
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.created-table-appears-as-lineage-node-fed-by-its-location|_node_when_recorded#15|AssertionError|raise AssertionError(f"no lineage node for the created table within {budget:.0f}s")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 077982bf9c848fcf6fec2bee51b304c4ab631621

# glue: CreateTable records no catalog lineage, so GetLineageNode never resolves the new table's dataset node

> _Note: this issue was identified against the code base at commit `077982bf9c848fcf6fec2bee51b304c4ab631621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLineageNode

## Description
Cause 1 of 1: creating a catalog table registers no lineage node at all, so GetLineageNode for the table's ARN answers EntityNotFoundException forever and the whole catalog-lineage graph for that table (its dataset node, the glue_manual job node that records the create, and the dataset node of its S3 location) does not exist. Failing check: glue.created-table-appears-as-lineage-node-fed-by-its-location.

Note on neighbouring issues: open issue 20261216T225108Z-glue-getlineagenode-stub.md was filed while GetLineageNode was an unimplemented scaffold answering HTTP 501; the operation now answers (the replay gets EntityNotFoundException, not NotImplemented), so that stub issue does not describe this divergence. Open issue 20261227T170335Z-glue-lineage-node-reads-omit-members-and-lineage.md covers the projection of nodes that DO exist (missing CreatedAt/UpdatedAt/FormsOutput, emulator-authored refusal texts) for nodes created by PostLineageEvent; it does not cover the fact that CreateTable itself records no node. Neither covers this cause.

AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): GetLineageNode {Identifier @required, @length 1..2150} -> GetLineageNodeResponse {Id @required, TypeName @required, SourceIdentifier, EventTimestamp, Name, Description, UpstreamNodes, DownstreamNodes, FormsOutput}; errors AccessDeniedException, EntityNotFoundException, InternalServiceException, InvalidInputException, ThrottlingException (all client, httpError 400). The model does not state which nodes are auto-recorded, so the graph shape below is recorded behavior only, per AWS's catalog-lineage documentation (https://docs.aws.amazon.com/glue/latest/dg/catalog-lineage-crawlers-mv.html) and the recording the check replays: after a CreateTable on an EXTERNAL_TABLE whose StorageDescriptor.Location is an s3:// prefix, AWS records (within a short settling window)
  - a DatasetLineageNode whose SourceIdentifier is the table ARN 'arn:<partition>:glue:<region>:<account>:table/<database>/<table>' and whose Name is '<database>/<table>'. Its FormsOutput carries a 'DatasetSchema' form whose Content is {"columns":[{"name":<column name>,"type":<column type>}, ...]} in the order the columns were submitted, and a 'DatasetLifecycleStateChange' form whose Content is {"lifecycleStateChange":"CREATE"}. DownstreamNodes is empty for a table nothing reads; UpstreamNodes holds exactly one reference.
  - that one upstream reference is a JobLineageNode whose SourceIdentifier is 'glue_manual.<database>.<table>', which lists the table node in its DownstreamNodes and itself has exactly one upstream.
  - that upstream is a DatasetLineageNode whose SourceIdentifier is the table's storage location with no trailing slash, 's3://<bucket>/<prefix>'.
  Each of these nodes is readable both by its SourceIdentifier and by the Id returned in the response, and a read of a table ARN that was never created is refused with EntityNotFoundException and an EMPTY Message (fixed: no message text; the only variable part of the request is the Identifier, which AWS does not echo).
Emulator: GetLineageNode for the ARN of a table just created by CreateTable answers EntityNotFoundException for the whole 20s settling budget the check allows ('no lineage node for the created table within 20s'). No dataset node, no glue_manual job node and no location dataset node is ever created, so the three-hop graph, both forms and the by-Id read are all unreachable.
Why: a client that discovers catalog provenance through the lineage graph — which table a dataset came from, which columns it carried at creation, and which S3 prefix fed it — gets a permanent not-found for every table the catalog holds. Code that polls GetLineageNode after a CreateTable (the documented way to observe catalog lineage) never converges, so it either loops to its own timeout or wrongly concludes the table has no provenance.
Fix: the CreateTable handler's lineage recording in the glue service state (the catalog write must also materialise the dataset/job/location lineage nodes and their edges), and the GetLineageNode handler's resolution of a table-ARN SourceIdentifier onto that state.
Traces: glue.created-table-appears-as-lineage-node-fed-by-its-location.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading '### glue', check glue.created-table-appears-as-lineage-node-fed-by-its-location, verdict mismatch (NOT marked ALREADY FILED and NOT marked OWNED by any open issue).

Replay output:
  File "check_glue_created_table_appears_as_lineage_node_fed_by_its_location.py", line 88, in run
    node = _node_when_recorded(ctx, glue, table_arn)
  File "check_glue_created_table_appears_as_lineage_node_fed_by_its_location.py", line 51, in _node_when_recorded
    raise AssertionError(f"no lineage node for the created table within {budget:.0f}s")
  AssertionError: no lineage node for the created table within 20s

_node_when_recorded loops on glue.get_lineage_node(Identifier=<table ARN>) and re-polls only while the refusal code is EntityNotFoundException, so the emulator answered EntityNotFoundException on every poll for the full budget — the operation is answering, it simply has no node.

Expected (recording / AWS): the first successful read yields TypeName 'DatasetLineageNode', SourceIdentifier equal to the table ARN, Name '<database>/<table>', FormsOutput containing DatasetSchema {"columns":[{"name":"shipment_id","type":"string"},{"name":"weight_kg","type":"double"}]} for the submitted columns and DatasetLifecycleStateChange {"lifecycleStateChange":"CREATE"}, DownstreamNodes [], exactly one UpstreamNodes entry; that upstream is TypeName 'JobLineageNode' with SourceIdentifier 'glue_manual.<database>.<table>' listing the table node downstream, whose own single upstream is a 'DatasetLineageNode' with SourceIdentifier 's3://<bucket>/<prefix>' (no trailing slash). A read of an ARN for a table never created is EntityNotFoundException with Message ''.
Actual (emulator): EntityNotFoundException for the created table's ARN, indefinitely; none of the above is ever served.

The database name, bucket name, table ARN, node Ids and the column names/types above are this run's request values filling the template — the requirement is the node types, the SourceIdentifier/Name derivation shown, the two form type names and their JSON key structure, and the empty not-found Message.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1.
2. Run check glue.created-table-appears-as-lineage-node-fed-by-its-location, or by hand:
   a. CreateBucket <bucket>; CreateDatabase Name=<database>.
   b. CreateTable DatabaseName=<database> TableInput={Name: 'shipments', TableType: 'EXTERNAL_TABLE', StorageDescriptor: {Columns: [{Name:'shipment_id',Type:'string'},{Name:'weight_kg',Type:'double'}], Location: 's3://<bucket>/shipments/'}}.
   c. Poll GetLineageNode Identifier='arn:aws:glue:<region>:<account>:table/<database>/shipments', re-trying while the refusal is EntityNotFoundException.
3. Observe the emulator refuses with EntityNotFoundException for the entire settling window instead of eventually returning the table's DatasetLineageNode.
4. Once a node is returned, walk UpstreamNodes[0] to the 'glue_manual.<database>.shipments' JobLineageNode and its UpstreamNodes[0] to the 's3://<bucket>/shipments' DatasetLineageNode, and confirm GetLineageNode also resolves each node by its returned Id.
