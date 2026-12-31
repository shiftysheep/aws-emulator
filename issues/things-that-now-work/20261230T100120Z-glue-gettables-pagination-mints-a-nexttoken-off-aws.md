Issue-Source: trace-sweep-divergence
Issue-Trace: glue-cflog-get-tables-paginated-and-filtered
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-cflog-get-tables-paginated-and-filtered glue-tsd-next-token-reused-across-databases
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetTables|2xx->2xx|$.NextToken
Issue-Key: glue|GetTables|2xx->2xx|$.TableList[*]
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: bf92dc84ee211a6b2678c354deb979d100c41c9d

# Glue GetTables pagination mints a NextToken off AWS's shape and misplaces the page boundary (2 causes)

> _Note: this issue was identified against the code base at commit `bf92dc84ee211a6b2678c354deb979d100c41c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTables

## Description
Two net-new causes in glue GetTables' pagination, both replayed against the same paginated read.

Cause 1 of 2 — the NextToken the emulator mints is not of the form AWS issues (fixture glue-cflog-get-tables-paginated-and-filtered, step task#6; the same cluster also covers glue-tsd-next-token-reused-across-databases step task#8). AWS: Smithy (com.amazonaws.glue#AWSGlue) models GetTables as @paginated with inputToken NextToken, outputToken NextToken and pageSize MaxResults (CatalogGetterPageSize, @range 1..100); NextToken targets Token, an opaque service-minted cursor. The recording does not assert the token's literal value — it pins its shape — so the requirement is the shape/provenance of the cursor, not one run's bytes. Emulator: returns a bare 32-character lowercase-hex digest ('66eb8fb1a28e061b449e2823a91cc04c' in this run) which does not satisfy the recorded token shape. Hypothesis: the cursor is a content hash of the page position rather than an encoding of the query plus the position, which is also why the second fixture in this cluster — a token minted against one database and replayed against another — reaches the same comparison: the token carries no binding to the DatabaseName/Expression it was issued for. Why: a client that validates or round-trips Glue cursors (and any client that relies on a cursor being refused when replayed against a different query) behaves differently against the emulator than against AWS, and a cursor with no query binding silently returns another database's page instead of being refused. Fix: the Glue crate's GetTables handler and the pagination-cursor codec it shares with the other catalog getters — the cursor must be minted in AWS's token form and bound to the request it was issued for.

Cause 2 of 2 — the page boundary is wrong on the continuation page (fixture glue-cflog-get-tables-paginated-and-filtered, step task#7). AWS: with MaxResults in force, each page carries at most MaxResults tables and a NextToken whenever more tables remain; the recorded second page carries one table and a NextToken. Emulator: returns two tables on that page (TableList[1] is an extra entry) and omits NextToken altogether, i.e. it drains the remainder in one page instead of honouring MaxResults on the continuation request, and therefore reports the walk finished a page early. Status is 200 on both sides; the divergence is the page contents and the presence of the cursor. Why: a client paginating GetTables sees a different number of pages and a different page/boundary than on AWS — a consumer that processes exactly MaxResults rows per batch (or that asserts the last page is the one without a NextToken) gets a batch larger than it asked for, and any state keyed to page boundaries drifts. Fix: the Glue crate's GetTables handler — apply MaxResults when resuming from a NextToken and emit NextToken whenever tables remain after truncation.

Traces: glue-cflog-get-tables-paginated-and-filtered steps task#6 and task#7; glue-tsd-next-token-reused-across-databases step task#8.

## Evidence
Cause 1 — glue-cflog-get-tables-paginated-and-filtered#task#6 (also glue-tsd-next-token-reused-across-databases#task#8), expected status 200, actual 200: $.NextToken value_mismatch (expected '<shaped-not-asserted>', got '66eb8fb1a28e061b449e2823a91cc04c') — the recording asserts the cursor's shape, not its bytes, and the 32-hex digest the emulator serves does not match it.
Cause 2 — glue-cflog-get-tables-paginated-and-filtered#task#7, expected status 200, actual 200: $.NextToken missing (expected a cursor, got None) and $.TableList[1] extra (got a second table, 'elb_logs' in this run, where AWS's page ended after the first). The table name/ids/timestamps in that extra entry are this run's values; the requirement is that the page is truncated to MaxResults and that a NextToken accompanies it while tables remain.

## Steps to Reproduce
Boot the emulator and replay fixture glue-cflog-get-tables-paginated-and-filtered, steps task#6 and task#7 (and glue-tsd-next-token-reused-across-databases step task#8). Minimal repro: create a database with three tables, call glue.get_tables(DatabaseName=db, MaxResults=1), inspect the returned NextToken's form, then call glue.get_tables(DatabaseName=db, MaxResults=1, NextToken=<token>) and check that the second page carries exactly one table plus a NextToken. Then replay a token minted for one database against glue.get_tables(DatabaseName=<other db>) and check it is not honoured.

## Resolution

Cause 2 (the page boundary) was already served by the tree this fix was written against, and is
pinned: `GetTables` reads the next `MaxResults` tables of the catalog's own order on the
CONTINUED path too — the page size the listing was started with travels in the cursor
(`src/ops/get_tables.rs`, `crate::state::pagination`) — `Expression` selects inside that window,
and a `NextToken` comes back exactly while the database holds a table after it
(`tests/all/get_tables_page_size_continuation.rs`,
`tests/all/get_tables_filtered_page_boundary.rs`). The replay confirms it: the continuation step
no longer differs in its page contents, and the one path reported at each `GetTables` step of
these fixtures is `$.NextToken`. The same rule holds for `GetUserDefinedFunctions`, the one
catalog getter nothing pinned it for, which `tests/all/catalog_cursor_region_binding.rs` now does.

Cause 1 is DECLINED in the part the recording asserts, and FIXED in the part of it that was a
real defect.

* Declined: the token's literal bytes. A continuation token is a value the service GENERATES per
  call. The one this store mints carries the modelled type of its member (`Token`, a plain string
  with no length and no pattern) and every invariant a continuation token has — opaque (nothing of
  the catalog is readable in it), one token per position of one listing however often it is read,
  unique, bound to the listing it was minted for and refused when this store did not mint it. No
  issued form satisfies the recorded assertion: a plaintext cursor, a base64 cursor document, a
  long hexadecimal rendering, a base64 authenticated token, a base64 SEALED cursor and the opaque
  handle in place today have each been replayed and all diverge identically, so matching it would
  mean deriving the value from the recording.
* Fixed: the BINDING the cause names ("the token carries no binding to the ... it was issued
  for"). A Data Catalog is one Region's, so the same `DatabaseName` names a different database —
  holding different tables and functions — in another Region; the table and function listings
  bound their cursors to the catalog and the database alone, so a token minted in one Region was
  honoured by the other Region's listing and silently passed over every record sorting at or
  before the name it carried. Both now bind the Region, as the sibling database listing
  (`src/ops/get_databases.rs`) already did, and a cursor offered to another Region's catalog is
  refused with `InvalidInputException` and `Invalid token value`
  (`tests/all/catalog_cursor_region_binding.rs`). A token minted for another DATABASE was already
  refused (`tests/all/pagination_tokens.rs`); binding it to `Expression` would be wrong, because
  `MaxResults` bounds the window a response reads and `Expression` selects inside it, so the
  position a cursor names is the same whatever filter the walk carries.
