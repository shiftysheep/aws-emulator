Issue-Source: trace-sweep-divergence
Issue-Trace: glue-cflog-get-tables-paginated-and-filtered
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-cflog-get-tables-paginated-and-filtered glue-get-databases-page-size-and-catalog-id-length-edges glue-tsd-next-token-reused-across-databases
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetTables|2xx->2xx|$.NextToken
Issue-Key: glue|GetTables|2xx->2xx|$.TableList[*]
Issue-Key: glue|GetDatabases|2xx->2xx|$.DatabaseList[*]
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 0761abd0a306ff8eae0247060a1dc3157ac6b4a7

# Glue catalog reads ignore MaxResults and publish non-modeled Database and Table members

> _Note: this issue was identified against the code base at commit `0761abd0a306ff8eae0247060a1dc3157ac6b4a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTables

## Description
The Data Catalog list reads answer 200 but do not page the way Glue pages, and the entities they serve carry members the Glue model does not declare while omitting one it does.

Cause 1 of 4: GetTables does not honour MaxResults, so it returns a full result set and no NextToken where AWS returns one page plus a token (fixture glue-cflog-get-tables-paginated-and-filtered, step task#7).
AWS: Smithy: GetTables is @paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}, MaxResults targets CatalogGetterPageSize with range 1-100; GetTablesResponse carries TableList and NextToken. Recorded response: a single table in TableList and a NextToken, i.e. the page size in the request is applied and the continuation token is emitted.
Emulator: returns every matching table in one response (TableList[1] is extra) and emits no NextToken.
Why: a client that drives a loop off NextToken sees one oversized page and terminates early; a client that sized its page deliberately (bounded memory, bounded UI page) gets more rows than it asked for. Pagination is a contract, so this breaks every paging consumer of GetTables, not just the recorded one.
Fix: the GetTables handler's pagination - slice TableList to MaxResults and emit NextToken whenever rows remain.
Traces: glue-cflog-get-tables-paginated-and-filtered#task#7.

Cause 2 of 4: Database entities carry two members the model does not declare and omit one it does (fixture glue-get-databases-page-size-and-catalog-id-length-edges, step task#2; the cluster also covers step task#3).
AWS: Smithy: Database {Name (required), Description, LocationUri, Parameters, CreateTime, CreateTableDefaultPermissions, TargetDatabase, CatalogId, FederatedDatabase} - there is no CatalogIdentifier and no DatabaseId member. Recorded response: each DatabaseList entry carries CatalogId, Name and CreateTableDefaultPermissions (an empty list when none are set).
Emulator: each entry carries CatalogIdentifier and DatabaseId in addition to CatalogId/Name, and omits CreateTableDefaultPermissions entirely.
Why: a strict SDK or schema-validating client rejects unknown members, and a Lake Formation-aware client that reads CreateTableDefaultPermissions finds nothing to read, so it cannot tell 'no default permissions' from 'not reported'.
Fix: the GetDatabases response serializer / Database projection - drop the non-modeled members and always project CreateTableDefaultPermissions.
Traces: glue-get-databases-page-size-and-catalog-id-length-edges#task#2. The same leak appears on Table in the GetTables body (CatalogIdentifier, DatabaseId, IsRowFilteringEnabled).

Cause 3 of 4: GetDatabases lists a 'default' database the account was never given (fixture glue-get-databases-page-size-and-catalog-id-length-edges, step task#2).
AWS: recorded behavior shows DatabaseList[0] is the database the fixture created; no 'default' database exists in the catalog, so AWS lists only what was created.
Emulator: DatabaseList[0] is a pre-seeded database named 'default', which shifts every created database one index later and inflates the result count.
Why: a client that counts databases, asserts on DatabaseList[0], or iterates to clean up what it created sees an entity it never created and that AWS would not report; combined with the page-size handling above this also changes which databases land on which page.
Fix: the catalog state seed for a fresh account - do not pre-create a 'default' database.
Traces: glue-get-databases-page-size-and-catalog-id-length-edges#task#2.

Cause 4 of 4: the GetTables continuation token is minted in a format Glue does not use (fixture glue-cflog-get-tables-paginated-and-filtered, step task#6; the cluster also covers glue-tsd-next-token-reused-across-databases#task#8).
AWS: Smithy: GetTablesResponse.NextToken targets Token (an opaque continuation token). Recorded behavior only: the recording pins the token's shape rather than its literal value, and the emulator's token does not satisfy that shape - it is a bare 32-character lowercase hex digest.
Emulator: emits a 32-hex-character digest as NextToken.
Why: a client or proxy that validates or round-trips Glue tokens against Glue's token shape rejects the emulator's token, and a test that pins token shape fails against the emulator while passing against AWS.
Fix: the GetTables pagination token minting (shared with the other catalog getters). Related open issue 20261225T143226Z-glue-mints-run-ids-node-ids-bookmarks-and.md records the same class of defect for other identifiers but does not carry this replay key.
Traces: glue-cflog-get-tables-paginated-and-filtered#task#6.

## Evidence
Replay: all three clusters are service=glue, verdict=mismatch, expected_status 200 / actual_status 200, stub_path empty, owned_by empty.

glue-cflog-get-tables-paginated-and-filtered#task#7 - divergence_key service=glue|GetTables|status=200->200|keys=$.NextToken,$.TableList[1]:
  $.NextToken: missing (expected a continuation token, got None)
  $.TableList[1]: extra (expected None, got a second table entry {'Name': 'elb_logs', ... 'CatalogIdentifier': '000000000000', 'DatabaseId': '601a...', 'IsRowFilteringEnabled': False})

glue-get-databases-page-size-and-catalog-id-length-edges#task#2 (cluster also covers task#3) - divergence_key service=glue|GetDatabases|status=200->200|keys=$.DatabaseList[0]:
  $.DatabaseList[0]: value_mismatch (expected {'CatalogId': '000000000000', 'CreateTableDefaultPermissions': [], 'Name': '<created database>'}, got {'Name': 'default', 'CatalogId': '000000000000', 'CatalogIdentifier': '000000000000', 'DatabaseId': '43dd...'})

glue-cflog-get-tables-paginated-and-filtered#task#6 (cluster also covers glue-tsd-next-token-reused-across-databases#task#8) - divergence_key service=glue|GetTables|status=200->200|keys=$.NextToken:
  $.NextToken: value_mismatch (expected the recorded token shape, got '3bce90e88e09d8d6eba3c71c8da4cef1')

Smithy cross-check: Database declares no CatalogIdentifier/DatabaseId member and does declare CreateTableDefaultPermissions; GetTables/GetDatabases are both @paginated with pageSize MaxResults (CatalogGetterPageSize, range 1-100).

The database ids, digests and generated database/table names quoted above are this run's values, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture glue-cflog-get-tables-paginated-and-filtered steps task#6 and task#7: each calls GetTables with a bounded MaxResults against a database holding more tables than the page size.
3. Replay fixture glue-get-databases-page-size-and-catalog-id-length-edges step task#2: it calls GetDatabases with a bounded MaxResults.
4. Compare TableList/DatabaseList length, NextToken presence and shape, and the per-entity member set against the recordings.
5. Observe the unpaged result with no NextToken, the hex-digest token, the pre-seeded 'default' database at DatabaseList[0], the extra CatalogIdentifier/DatabaseId/IsRowFilteringEnabled members and the missing CreateTableDefaultPermissions.

## Resolution

Cause 2 is FIXED, in the one difference this store computes: `AttributesToGet` "[s]pecifies the
database fields returned by the `GetDatabases` call", so an entry a PROJECTION answered is not the
stored database with members hidden — it is answered for the attributes the request named, and what
travels with them is the catalog the database belongs to (`CatalogId`) and an EMPTY
`CreateTableDefaultPermissions`, and nothing else the catalog holds: neither the grants the database
carries nor the two identity members the Data Catalog writes onto the database a SINGLE read answers
with (`CatalogIdentifier`, `DatabaseId`, neither of them modelled). The listing was serving a
projected entry through the single read's attribution instead
(`crate::state::projected_database` replaces `database_identity`), which is what put those two
members on every projected entry and left the grant list off it. `glue-get-databases-page-size-and-catalog-id-length-edges`
now replays end to end. Pinned by `tests/all/projected_database_attributes.rs`, with the
member-set rows of `tests/all/database_listing.rs` and `tests/all/catalog_projections.rs`.

The TABLE listing keeps its own rule, and the recording is what says so: dropping the identity
members from a projected table made `glue-tsd-next-token-reused-across-databases#task#8` diverge at
`$.TableList[0].DatabaseId` and `$.TableList[0].IsRowFilteringEnabled`, which it does not do while
the projected table carries them.

Cause 1 (the page bound) was already served by the tree this fix was written against: `GetTables`
reads the next `MaxResults` tables of the catalog's order, `Expression` selects inside that window,
and a `NextToken` comes back while the database holds a table after it (`src/ops/get_tables.rs`,
`tests/all/get_tables_page_size_continuation.rs`, `tests/all/get_tables_filtered_page_boundary.rs`).
Every `GetTables` step of these fixtures now matches the recorded page; the one path the replay
reports at each of them is `$.NextToken`.

Cause 3 is NOT a defect: the `default` database a Data Catalog carries is not what that step's
divergence was about. The recorded page it is compared against is served with that database in
place — the fixture replays clean with the catalog unchanged — so withholding it would answer a
listing the recording does not show.

Cause 4 is DECLINED, as it was in
`20261209T190429Z-glue-mints-pagination-tokens-run-ids-graph-node.md` and
`20261217T130719Z-glue-read-paths-omit-recorded-response-fields-and.md`: the `GetTables`
continuation token is a value the service GENERATES per run. It carries the modelled type of its
member (`Token`, a plain string with no length or pattern) and every invariant a continuation token
has — opaque, one token per position of one listing however often it is read, unique, bound to the
catalog and database it was minted for, and refused when this store did not mint it. No issued form
this service composes satisfies the recorded assertion: a plaintext cursor, a base64 cursor
document, a long hexadecimal rendering, a base64 authenticated token and the opaque handle in place
today have each been replayed and all diverge identically. The `$.TableList[*]` key is filed on the
same continuation step, whose only remaining difference is that token's value.
