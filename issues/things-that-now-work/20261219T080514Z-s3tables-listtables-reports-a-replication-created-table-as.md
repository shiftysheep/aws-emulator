Issue-Source: trace-sweep-divergence
Issue-Trace: s3tables-replica-table-disassociation
Issue-Step: task#16
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3tables-replica-table-disassociation
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables|ListTables|2xx->2xx|$.tables[name="sim2real_probe_s3t_tbl_4045938f"].type
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: cdea92216d5926b18e09da166cf40a4877909201

# s3tables: ListTables reports a replication-created table as type=aws instead of customer

> _Note: this issue was identified against the code base at commit `cdea92216d5926b18e09da166cf40a4877909201`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTables

## Description
One net-new root cause in the s3tables emulator, replayed from the wire fixture s3tables-replica-table-disassociation. The replay reports this cluster as UNOWNED (owned_by empty): the existing issues for this fault carry replay keys bound to a *different* per-run table name, so none of them would re-exercise this step.

Cause 1 of 1: the ListTables summary row for a table that was created in a customer table bucket as a replication destination reports `type` as "aws" where AWS reports "customer" (fixture/step: s3tables-replica-table-disassociation#task#16).

AWS: Smithy (com-amazonaws-s3tables-s3tablebuckets.json): ListTables -> ListTablesResponse.tables -> TableSummaryList of TableSummary; TableSummary.type -> TableType, @required, enum values {customer, aws}, doc "The type of the table". TableSummary.managedByService is a SEPARATE optional member, documented "The Amazon Web Services service managing this table, if applicable. For example, a replicated table is managed by the S3 Tables replication service." The model therefore draws the distinction explicitly: the MANAGING service is reported by managedByService, while `type` reports OWNERSHIP. The model does not enumerate which tables take which type, so the mapping itself is recorded behavior only: the recording shows a table living in the customer's own table bucket — created there as a replication destination and then made standalone by DisassociateTableReplication — enumerated with "type": "customer". Hypothesis: "aws" designates a table an AWS service owns in its own right, while a table in a customer bucket that a service merely manages (or used to manage) stays "customer" for its whole life, so neither establishing nor removing replication changes ownership.

Emulator: the ListTables row for that table answers "type": "aws" where "customer" is expected, at HTTP 200, with every other member of the row matching. No status, error code or error message diverges — this is a success response carrying a wrong enum value. The value is copied straight off the stored table record (services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/list_tables.rs line 235, `r#type: table.table_type.as_wire().to_string()`), so the listing faithfully echoes a record that the replication/association path created with the wrong table_type and that the disassociation path never corrects; the same wrong value shows up on GetTable for the same table in this fixture (task#9/#13/#15).

Why: `type` is how a client decides whether a table is its own to read, write, compact and manage. A client that filters a listing for customer-owned tables — a catalog sync, a maintenance/compaction or cost tool, a migration that must skip service-owned tables — never sees this table, even though it is an ordinary customer-owned table in the caller's own bucket (and by this step a standalone one with no managing service at all). The omission is silent, because the response is a plausible 200.

Fix: the s3tables table record's table_type as the replication/association path sets it and as the disassociation path leaves it, plus the ListTables handler's TableSummary construction that reports it.

Traces: s3tables-replica-table-disassociation#task#16.

Related open issues that do NOT carry this cluster's replay key: 20261217T022347Z-s3tables-a-replica-table-is-reported-type-aws.md (its keys cover the GetTable reads at task#9/#13/#15, the DisassociateTableReplication refusal at task#10/#17, and a ListTables row keyed on table sim2real_probe_s3t_tbl_24d66298), 20261217T031936Z-s3tables-listtables-reports-a-disassociated-replica-table-as.md (keyed on sim2real_probe_s3t_tbl_81dd2e8f) and 20261217T201120Z-s3tables-a-replication-created-table-keeps-table-type.md (keyed on sim2real_probe_s3t_tbl_3d61a711). Each of those keys the row by the recording's per-run generated table name, so the replay's owner matching does not bind this run's cluster to any of them. Fixing table_type at its source is expected to close all of them together.

## Evidence
Step s3tables-replica-table-disassociation#task#16, ListTables on the table bucket after DisassociateTableReplication: expected HTTP 200 with the summary row for the table carrying "type": "customer"; actual HTTP 200 with that row carrying "type": "aws".

Replay detail, verbatim: `$.tables[name="sim2real_probe_s3t_tbl_4045938f"].type: value_mismatch (expected 'customer', got 'aws')` (expected_status 200, actual_status 200, verdict mismatch, divergence_key `service=s3tables|ListTables|status=200->200|keys=$.tables[name="sim2real_probe_s3t_tbl_4045938f"].type`, affected_count 1, owned_by empty).

The table name inside that JSON path is a per-run generated name from the recording and is not part of the requirement; the requirement is that the summary row for a table created by replication in a customer table bucket reports type "customer", both while it is still a replica and after it has been disassociated. Model citation: TableSummary.type @required enum TableType {customer, aws}; TableSummary.managedByService is the separate member that names a managing service.

## Steps to Reproduce
Replay fixture s3tables-replica-table-disassociation against the emulator and observe step task#16. By hand:
1) CreateTableBucket and CreateNamespace for a destination table bucket.
2) Set up table replication so a replica table is created in that destination bucket.
3) DisassociateTableReplication(tableArn=<the replica table's ARN>) — succeeds, leaving the table standalone.
4) ListTables(tableBucketARN=<destination bucket ARN>) — the summary row for that table reports "type": "aws"; AWS reports "type": "customer".
The same wrong value is observable on the row while the table is still a replica, and via GetTable on the same table.
