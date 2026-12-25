Issue-Source: trace-sweep-divergence
Issue-Trace: s3tables-replica-table-disassociation
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3tables-replica-table-disassociation
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables|GetTable|2xx->2xx|$.managedTableInformation
Issue-Key: s3tables|GetTable|2xx->2xx|$.type
Issue-Key: s3tables|DisassociateTableReplication|4xx->4xx|$.message
Issue-Key: s3tables|DisassociateTableReplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: s3tables|DisassociateTableReplication|4xx->4xx|status
Issue-Key: s3tables|ListTables|2xx->2xx|$.tables[name="sim2real_probe_s3t_tbl_24d66298"].type
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 0a0168360f410b3220307851cbe83b73585dbe59

# s3tables: a replica table is reported type=aws with no managedTableInformation, and DisassociateTableReplication refuses a non-replica 409 instead of 400

> _Note: this issue was identified against the code base at commit `0a0168360f410b3220307851cbe83b73585dbe59`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTable

## Description
Three net-new root causes in the s3tables emulator's handling of REPLICA tables, all replayed from the wire fixture s3tables-replica-table-disassociation. They share one fault: the emulator models a replication-created table as an AWS-owned table instead of a customer table that replication manages, and it refuses the disassociation of a non-replica in the wrong error class.

Cause 1 of 3: GetTable/ListTables report a replica table's `type` as "aws" instead of "customer" (fixtures/steps: s3tables-replica-table-disassociation#task#9, #task#15, and ListTables #task#16).
AWS: Smithy: GetTableResponse.type -> TableType (enum {customer, aws}), @required, doc "The type of the table"; TableSummary.type is the same enum in ListTablesResponse.tables. The model does not enumerate which tables are which, so the mapping is recorded behavior only: the recording shows a table created in a customer's table bucket as a replication destination answering type "customer" both WHILE it is a replica (GetTable at task#9) and AFTER DisassociateTableReplication has made it standalone (GetTable at task#15, ListTables at task#16). Hypothesis: "aws" designates a table an AWS service owns in its own right, not a customer-owned table that an AWS service merely manages, and replication never changes a table's ownership.
Emulator: every read of the replica answers type "aws" — before disassociation (task#9), after it (task#15), and in the ListTables row for the same table (task#16). The value is read straight off the stored record (services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/get_table.rs line 241, `r#type: table.table_type.as_wire().to_string()`), so the record itself is created with the wrong table type by the replication path and nothing later corrects it.
Why: `type` is how a client decides whether a table is its own to write and to manage. A client that filters ListTables/GetTable for customer tables — a catalog sync, a maintenance or cost tool, a migration that must skip service-owned tables — never sees the replica at all, and after disassociation it still never sees it, even though the table is by then an ordinary writable customer table.
Fix: the s3tables table record's table_type as the replication/association path sets it, and the GetTable and ListTables handlers that report it.

Cause 2 of 3: GetTable never reports managedTableInformation for a replica table (fixture/step: s3tables-replica-table-disassociation#task#9, same cluster as Cause 1; also asserted at #task#13).
AWS: Smithy: GetTableResponse.managedTableInformation -> ManagedTableInformation, doc "If this table is managed by S3 Tables, contains additional information such as replication details"; ManagedTableInformation.replicationInformation -> ReplicationInformation, doc "If this table is a replica, contains information about the source table from which it is replicated", whose @required member sourceTableARN is "The Amazon Resource Name (ARN) of the source table from which this table is replicated". DisassociateTableReplication documents the complement: "GetTable no longer returns managedByService and managedTableInformation for the table". So while the table IS a replica, GetTable must return managedTableInformation.replicationInformation.sourceTableARN holding the ARN of the SOURCE table the replication was configured from (the recording's value is that run's source table ARN — the ARN is a value from state, the member structure is the requirement), and it must stop returning the member once the table is disassociated.
Emulator: managedTableInformation is absent from every GetTable response. The handler hardcodes it: services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/get_table.rs line 273, `managed_table_information: None`, with the comment "No table here is a replica" — so the member can never be populated for any table, replica or not.
Why: there is no way for a client to learn, from the API, which source table a replica is fed by. Replication tooling that resolves a destination back to its source (to report lag, to verify a pairing, or to decide a replica must not be written to directly) gets nothing and treats a live replica as an unrelated standalone table.
Fix: the GetTable handler's response construction, fed from the replica's stored replication record (source table ARN), and cleared when DisassociateTableReplication clears managedByService.

Cause 3 of 3: DisassociateTableReplication on a table that is not a replica is refused ConflictException 409 with a shortened message, instead of BadRequestException 400 (fixture/step: s3tables-replica-table-disassociation#task#10; the same refusal is asserted again at #task#17, after the table has already been disassociated).
AWS: Smithy: DisassociateTableReplication (PUT /table-replication/disassociate) models BadRequestException at HTTP 400 and ConflictException at HTTP 409, and documents "You can only disassociate a replica table. If you call this operation on a table that isn't a replica table, including a table that you have already disassociated, the request fails." The recorded refusal for a non-replica table is HTTP 400 with the message "The specified table is not a replica table, so it cannot be disassociated from replication." — that sentence is fixed text in its entirety for this error class; it carries no value from the request or from state. 400 is the right class because the condition is a property of the request's target, not a write conflict the caller can retry (the ConflictException the model carries is documented "there is a conflict with a previous write. You can retry the request").
Emulator: the refusal is HTTP 409 with x-amzn-errortype: ConflictException and the message "The specified table is not a replica table." — the trailing clause of AWS's sentence is dropped. Built by not_a_replica() in services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/disassociate_table_replication.rs lines 132-137, from crate::state::TABLE_IS_NOT_A_REPLICA_MESSAGE.
Why: 409 is a retryable write-conflict in this service's own vocabulary, so an SDK's retry policy and any client that distinguishes retryable from terminal failures will re-send a request that can never succeed — for every table that is not a replica, and for every repeat of a disassociation that already happened. A client matching the documented sentence also fails to match.
Fix: the DisassociateTableReplication handler's non-replica refusal (error class BadRequestException/400) and the s3tables state message constant TABLE_IS_NOT_A_REPLICA_MESSAGE.

Traces: s3tables-replica-table-disassociation#task#9 (Causes 1 and 2), #task#13, #task#15, #task#16 (Cause 1), #task#10 and #task#17 (Cause 3). No open issue names these: the nearest s3tables issues (20261216T192633Z-s3tables-3-net-new-causes-putrows-never-commits.md, 20261215T075507Z-s3tables-a-succeeded-table-migration-leaves-no-objects.md) cover the PutRows/migration commit paths and unrelated message wording, not replica table identity or the disassociation refusal.

## Evidence
Cause 1 — GetTable on the replica (step task#9): expected HTTP 200 with "type": "customer"; actual HTTP 200 with "type": "aws" ($.type: value_mismatch, expected 'customer', got 'aws'). After DisassociateTableReplication, GetTable (task#15) and the ListTables row for the same table (task#16, $.tables[name="<table>"].type) still answer "aws" where "customer" is expected.

Cause 2 — GetTable on the replica (step task#9): expected HTTP 200 carrying "managedTableInformation": {"replicationInformation": {"sourceTableARN": "<ARN of the source table of that run's replication>"}}; actual HTTP 200 with the member absent ($.managedTableInformation: missing, got None). Same at task#13.

Cause 3 — DisassociateTableReplication(tableArn=<non-replica table>) (step task#10): expected HTTP 400, BadRequestException, Message "The specified table is not a replica table, so it cannot be disassociated from replication."; actual HTTP 409 with header x-amzn-errortype: ConflictException and Message "The specified table is not a replica table." (status: expected 400, got 409). Replaying the already-disassociated case at task#17 diverges identically.

## Steps to Reproduce
Replay fixture s3tables-replica-table-disassociation against the emulator (steps task#9, task#10, task#13, task#15, task#16, task#17). Equivalently, by hand:
1) Create a table bucket and namespace, and set up table replication so a replica table exists in the destination bucket.
2) GetTable(tableArn=<replica ARN>) — the emulator answers type "aws" instead of "customer" and omits managedTableInformation, instead of returning managedTableInformation.replicationInformation.sourceTableARN = <source table ARN>.
3) DisassociateTableReplication(tableArn=<a table in the same bucket that is NOT a replica>) — the emulator answers 409 ConflictException "The specified table is not a replica table." instead of 400 BadRequestException "The specified table is not a replica table, so it cannot be disassociated from replication."
4) DisassociateTableReplication(tableArn=<replica ARN>) succeeds; GetTable and ListTables for that table still report type "aws" instead of "customer".
5) DisassociateTableReplication(tableArn=<the now-standalone table>) again — same wrong 409/message as step 3.
