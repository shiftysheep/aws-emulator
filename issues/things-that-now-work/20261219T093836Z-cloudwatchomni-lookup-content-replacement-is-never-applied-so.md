Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-lookup-content-replacement
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-lookup-content-replacement
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|GetLookupData|2xx->2xx|$.rows
Issue-Key: cloudwatchomni|GetLookup|2xx->2xx|$.columns[*]
Issue-Key: cloudwatchomni|GetLookup|2xx->2xx|$.rowCount
Issue-Key: cloudwatchomni|GetLookup|2xx->2xx|$.sizeBytes
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 3e810eaf742efa623d720ec9437c18f415caef2c

# cloudwatchomni lookup content replacement is never applied, so reads serve the originally written CSV

> _Note: this issue was identified against the code base at commit `3e810eaf742efa623d720ec9437c18f415caef2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLookupData

## Description
A lookup table whose content has been replaced still reads back as the content it was first written from. Both read surfaces of a lookup table — the CSV body and the table metadata derived from it — are frozen at creation, so every read after a content replacement is silently stale. 2 causes.

Cause 1 of 2 — GetLookupData returns the pre-replacement CSV body (fixture cloudwatchomni-lookup-content-replacement, step task#5; same cluster also at task#8).
  AWS: UpdateLookup "Replaces a lookup table's content, its description, or both. Only the fields you provide are changed. Replacing the content replaces every row: there is no partial row update." (Smithy: UpdateLookup doc; input member `body` (LookupBody, len 1..10485760) "The replacement CSV content of the lookup table. Omit to leave the content unchanged."). GetLookupData then returns, in `rows` (LookupBody, @required, @sensitive), "The content of the lookup table in CSV: a header record of the column names, then one record per row" (Smithy: GetLookupDataResponse$rows). After a successful content replacement, the whole body a GetLookupData returns is the replacement body, header record included — the previous rows are gone, not merged.
  Emulator: HTTP 200, but `$.rows` is still the CSV the table was created from — the recording shows the pre-replacement header and rows served where the post-replacement header and rows are expected (expected a three-column, three-row body; got the two-column, two-row body the table was created with). The replacement body is accepted and then dropped.
  Why: a client that writes a lookup table and reads it back gets the old table with no error to distinguish the two. Any enrichment or join driven by that table resolves against superseded rows and against columns that no longer exist (or misses columns that now do), and a write-then-verify loop can never converge because the verify step never observes the write.
  Fix: UpdateLookup's handler and the lookup entry in this service's state — the replacement `body` must overwrite the stored CSV content (whole-body replace, not merge) and GetLookupData must read that stored content. Note UpdateLookup is still a scaffolded stub in this crate (services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/update_lookup.rs answers 501 NotImplemented), which is why no replacement is ever recorded; implementing it is the root of both causes here.
  Traces: cloudwatchomni-lookup-content-replacement#task#5, cloudwatchomni-lookup-content-replacement#task#8.

Cause 2 of 2 — GetLookup's columns/rowCount/sizeBytes stay derived from the pre-replacement body (fixture cloudwatchomni-lookup-content-replacement, step task#6).
  AWS: GetLookup reports metadata derived from the content the table was LAST written from: `columns` (@required, LookupColumnList, max 100) is "The column names, in header order", `rowCount` (@required, Long) is "The number of data rows, excluding the CSV header record", and `sizeBytes` (@required, Long) is "The size in bytes of the CSV content the table was last written from" (Smithy: GetLookupResponse$columns/$rowCount/$sizeBytes); `updatedAt` is "The timestamp when the lookup table's content was last written". So after a replacement these three are recomputed from the replacement body: the header of the new CSV in order, its data-record count, and its byte length.
  Emulator: HTTP 200 with all three still computed from the creation body — a column the replacement header adds is absent from `$.columns` entirely, `$.rowCount` is the old data-record count, and `$.sizeBytes` is the byte length of the old CSV (in this recording, a third column missing, rowCount 2 instead of 3, sizeBytes 45 — the length of the creation body — instead of the replacement body's length). The counts are not wrong arithmetic; they are correct arithmetic over the wrong body.
  Why: a client sizing a read, paging rows, or checking which columns a table exposes before querying it is told the table has a shape it no longer has. Column-presence checks fail for columns that exist, and a row-count-driven read stops short of the rows that are actually there.
  Fix: the lookup state's derived metadata — columns, rowCount, sizeBytes and updatedAt must be recomputed from the stored CSV whenever the content is written (create or replace), rather than captured once at create; GetLookup's handler should report those stored values.
  Traces: cloudwatchomni-lookup-content-replacement#task#6.

No open issue covers this: the open cloudwatchomni issues concern Domain endpoint URLs (20261216T072830Z, 20261127T011040Z), unrouted Experiments operations (20261217T140107Z), OmniSlo ARNs/messages (20261217T140107Z) and the CreateIntegration stub (20261029T175624Z). None of them mentions lookup tables.

## Evidence
Replay of fixture cloudwatchomni-lookup-content-replacement against the emulator:

Cause 1 — step task#5 (GetLookupData), verdict mismatch, status 200 expected / 200 actual:
  $.rows: value_mismatch
    expected 'region_code,owner,tier\ngamma,compute,gold\ndelta,billing,silver\nepsilon,search,bronze\n'
    got      'region_code,owner\nalpha,storage\nbeta,network\n'
  (the 'got' value is verbatim the body the table was created from; the 'expected' value is the replacement body). Cluster also covers step task#8 — i.e. the staleness persists on a later re-read, it is not a read-after-write race.

Cause 2 — step task#6 (GetLookup), verdict mismatch, status 200 expected / 200 actual:
  $.columns[2]: missing   (expected 'tier', got None)
  $.rowCount:   value_mismatch (expected 3, got 2)
  $.sizeBytes:  value_mismatch (expected 85, got 45)
  45 is exactly the byte length of the creation CSV above and 2 is exactly its data-record count, confirming the metadata is derived from the superseded body.

The concrete table name, column names, row values, byte counts and ids above are this recording's data filling the template; the requirement is that `rows` be the last-written CSV in full and that `columns`/`rowCount`/`sizeBytes` be recomputed from it.

Supporting: services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/update_lookup.rs:1-12 and :177 — the file still carries the '//! SCAFFOLDED, NOT IMPLEMENTED' marker and handle() returns Scaffolded::not_implemented("UpdateLookup"), so no content replacement is ever stored.

## Steps to Reproduce
1. Replay fixture cloudwatchomni-lookup-content-replacement against the emulator (replay_wire_corpus).
2. CreateLookup a lookup table with a CSV body (e.g. a two-column header plus two data rows).
3. UpdateLookup the same identifier with a different `body` — a different header (adding a column) and a different number of data rows.
4. Call GetLookupData on that identifier and compare `$.rows` to the body sent in step 3: step task#5 shows the step-2 body is returned instead. Re-read later (task#8) — still the step-2 body.
5. Call GetLookup on that identifier: step task#6 shows `$.columns` missing the column added in step 3, and `$.rowCount`/`$.sizeBytes` still describing the step-2 body.
