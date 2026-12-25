Issue-Source: trace-sweep-divergence
Issue-Trace: glue-cflog-get-tables-paginated-and-filtered
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-cflog-get-tables-paginated-and-filtered glue-database-list-lifecycle glue-get-databases-page-size-and-catalog-id-length-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetTables|2xx->2xx|$.NextToken
Issue-Key: glue|GetTables|2xx->2xx|$.TableList[*]
Issue-Key: glue|GetDatabases|2xx->2xx|$.DatabaseList[Name="sim2real-probe-glue-database-a-3e8851d9"].CatalogIdentifier
Issue-Key: glue|GetDatabases|2xx->2xx|$.DatabaseList[Name="sim2real-probe-glue-database-a-3e8851d9"].DatabaseId
Issue-Key: glue|GetDatabases|2xx->2xx|$.DatabaseList[Name="sim2real-probe-glue-database-b-3e8851d9"].CatalogIdentifier
Issue-Key: glue|GetDatabases|2xx->2xx|$.DatabaseList[Name="sim2real-probe-glue-database-b-3e8851d9"].DatabaseId
Issue-Key: glue|GetDatabases|2xx->2xx|$.DatabaseList[*]
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d8850de5734fb4a2af55cdac5f4dc1dd5d71932b

# Glue catalog list reads omit identifiers and ignore pagination bounds

> _Note: this issue was identified against the code base at commit `d8850de5734fb4a2af55cdac5f4dc1dd5d71932b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTables

## Description
Glue's catalog list readers do not page the way AWS does and drop per-entity identifiers from the listed records. Three causes, one service.

Cause 1 of 3 — GetTables ignores the page bound and never continues the page.
AWS: Smithy: GetTables is @paginated (inputToken NextToken, outputToken NextToken, pageSize MaxResults), MaxResults targets CatalogGetterPageSize with range 1..100. A page request therefore returns at most MaxResults entries in TableList and a non-null NextToken whenever more tables match the Expression filter; the token's value is opaque and not part of the contract.
Emulator: answers 200 with an over-full TableList (an extra table beyond the requested bound) and no NextToken at all, presenting a truncated-looking first page as a terminal one.
Why: a client that loops on NextToken sees the listing end after one call and silently loses every table past the first page, while a client that trusts MaxResults for buffer sizing gets more rows than it asked for.
Fix: the GetTables handler's pagination (apply MaxResults as a hard page bound and emit NextToken whenever the filtered result set is not exhausted).
Traces: glue-cflog-get-tables-paginated-and-filtered#task#7.

Cause 2 of 3 — GetDatabases omits DatabaseId and CatalogIdentifier from every listed database.
AWS: recorded behavior only — the on-disk Smithy Database shape names Name, Description, LocationUri, Parameters, CreateTime, CreateTableDefaultPermissions, TargetDatabase, CatalogId and FederatedDatabase and says nothing about these two members; the recording shows the live service returning, for each entry in DatabaseList, a `DatabaseId` (the catalog's opaque per-database identifier) and a `CatalogIdentifier` (the owning catalog's id, equal to the account id for the default catalog).
Emulator: answers 200 with both members absent from every DatabaseList entry.
Why: a client that addresses databases by DatabaseId (or that routes by CatalogIdentifier when several catalogs are listed together) has nothing to key on and must fall back to names, which is not the identity AWS hands out.
Fix: the GetDatabases handler's response projection / the database record in state, which must carry and emit the database id and owning catalog identifier.
Traces: glue-database-list-lifecycle#task#3.

Cause 3 of 3 — GetDatabases returns the wrong page content under a page bound.
AWS: Smithy: GetDatabases is @paginated with MaxResults range 1..100 and DatabaseList required. The recording shows the first page beginning with the catalog's user-created database and each entry carrying CatalogId, Name and CreateTableDefaultPermissions (an empty list when no Lake Formation defaults are set).
Emulator: answers 200 whose DatabaseList[0] is the built-in `default` database and carries only Name and CatalogId — CreateTableDefaultPermissions is absent, and the probe's own database is displaced out of the bounded page.
Why: a bounded listing returns a different first page than AWS, so a client that reads only page one never sees the database it just created, and a client that reads CreateTableDefaultPermissions to decide Lake Formation behavior finds the member missing rather than empty.
Fix: the GetDatabases handler's ordering/page assembly and its Database projection.
Traces: glue-get-databases-page-size-and-catalog-id-length-edges#task#2 (also #task#3).

No open issue is reported as owning any of these three clusters.

## Evidence
Replay of simparity-wire-aws-v1, verdict=mismatch, all three clusters unowned.

Cause 1 (glue-cflog-get-tables-paginated-and-filtered#task#7, 200->200): $.NextToken missing — expected a token (value shape-asserted only), got None; $.TableList[1] extra — the emulator returned a second table ('elb_logs') the recorded page does not contain.
Cause 2 (glue-database-list-lifecycle#task#3, 200->200): $.DatabaseList[Name="...-database-a-..."].DatabaseId missing, .CatalogIdentifier missing (expected the account id '000000000000'); same two members missing for database-b.
Cause 3 (glue-get-databases-page-size-and-catalog-id-length-edges#task#2, 200->200): $.DatabaseList[0] expected {'CatalogId': '000000000000', 'CreateTableDefaultPermissions': [], 'Name': '<probe database>'}, got {'Name': 'default', 'CatalogId': '000000000000'}.

(Database names and ids above are this run's generated values; the requirements are the member set, the page bound and the presence of a continuation token.)

## Steps to Reproduce
1. Replay fixture glue-cflog-get-tables-paginated-and-filtered and stop at step task#7: GetTables with an Expression filter and a MaxResults bound. Compare TableList length and the presence of NextToken against the recording.
2. Replay glue-database-list-lifecycle step task#3: GetDatabases after creating two databases, and look for DatabaseId / CatalogIdentifier on each DatabaseList entry.
3. Replay glue-get-databases-page-size-and-catalog-id-length-edges step task#2: GetDatabases with a page size, and compare DatabaseList[0] against the recording.
