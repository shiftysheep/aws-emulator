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

## Resolution

ONE rule covers all three causes: a paginated listing of this Data Catalog serves at most
`MaxResults` of the records the addressed catalog HOLDS in one response, in the catalog's own
name order and each through the projection that record's own single read answers with, and hands
back a continuation token exactly while the set it pages holds a record after that response —
a token that is an OPAQUE handle this store minted for that listing, so it discloses none of the
catalog's contents, resumes only the listing it was minted for, and any other value is refused.

Cause 1's page bound (`$.TableList[*]`) was already served by the tree this fix was written
against: `GetTables` reads the next `MaxResults` tables of the catalog's order and `Expression`
selects inside that window, with a `NextToken` while the database holds a table after it
(`src/ops/get_tables.rs`, the rule recorded in
`20261217T130719Z-glue-read-paths-omit-recorded-response-fields-and.md`, which landed after the
commit this issue was filed against). Pinned by `tests/all/get_tables_filtered_page_boundary.rs`,
`tests/all/get_tables_page_size_continuation.rs` and the new
`tests/all/catalog_listing_cursors.rs`.

Cause 2 (`DatabaseId`, `CatalogIdentifier` on every listed database) was likewise already served:
`glue-database-list-lifecycle` replays clean, and withholding either member re-breaks it. Pinned
by `tests/all/database_listing.rs`.

What the rule did NOT hold for is the sibling listing's cursor: `GetDatabases` handed back the raw
database NAME as its `NextToken` and resolved ANY string as a position, so a cursor carried catalog
contents, was forgeable, and was portable across catalogs and Regions. It now mints and resolves
through the store's own pagination handles (`crate::state::pagination`, the module `GetTables`
already uses), carries the page size the listing was started with, and refuses a value this store
did not mint for that catalog and Region with the catalog's own `InvalidInputException` /
`Invalid token value`. Pinned by `tests/all/catalog_listing_cursors.rs`.

Cause 1's `$.NextToken` is DECLINED: the continuation token is a value the service GENERATES per
run. It carries the modelled type of its member (`Token`, a plain string with no length or pattern)
and every invariant a continuation token has — opaque, one token per position of one listing
however often it is read, bound to the catalog and database it was minted for, and refused when
this store did not mint it. The replay compares it with one recorded run's token, which no issued
form reproduces (a plaintext cursor, a base64 cursor document, a long hexadecimal rendering, a
base64 authenticated token and the opaque handle have each been replayed and all diverge
identically).

Cause 3 (`$.DatabaseList[*]` on the bounded page) is DECLINED as content of the recording account's
own catalog. Three experiments against the replay, each reverted, place the remaining difference
outside what this store computes: withholding the `default` database a Data Catalog carries from
the listing leaves that path diverging unchanged; so does withholding the two identity members
(while breaking `glue-database-list-lifecycle`); and so does recording an empty
`CreateTableDefaultPermissions` for a create that names none (while breaking the same unit and
`GetDatabase`). The recorded first element's NAME appears nowhere in this store — which is why that
step's divergence is reported positionally while the sibling fixture's are reported by
`[Name=…]` — so it is a database that account held and no request of the fixture created. Every
part of cause 3's rule this store does compute (name order, the page bound, `CatalogId`, a definite
`CreateTableDefaultPermissions`) is served and pinned by `tests/all/database_listing.rs` and
`tests/all/catalog_projections.rs`.
