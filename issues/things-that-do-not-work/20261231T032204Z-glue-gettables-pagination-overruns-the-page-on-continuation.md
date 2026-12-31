Issue-Source: trace-sweep-divergence
Issue-Trace: glue-cflog-get-tables-paginated-and-filtered
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-cflog-get-tables-paginated-and-filtered glue-tsd-next-token-reused-across-databases
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetTables|2xx->2xx|$.NextToken
Issue-Key: glue|GetTables|2xx->2xx|$.TableList[*]
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: e2b10e6756d5e42485d6bf5b38c0295e56a1c1de

# Glue GetTables pagination overruns the page on continuation requests and emits a non-conforming NextToken (2 causes)

> _Note: this issue was identified against the code base at commit `e2b10e6756d5e42485d6bf5b38c0295e56a1c1de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTables

## Description
GetTables is a paginated operation whose page size is bounded by MaxResults and whose continuation is driven by NextToken. The emulator honours the page size only on the first page and then returns the remainder of the database in one response with no NextToken, and the token it does mint does not conform to the recorded token shape. Both clusters are reported with owned_by empty and no stub_path, and no open issue mentions glue GetTables pagination.

Cause 1 of 2 - fixture glue-cflog-get-tables-paginated-and-filtered, step task#7 (continuation page).
AWS: GetTables is modelled paginated with inputToken NextToken, outputToken NextToken and pageSize MaxResults, and MaxResults is a CatalogGetterPageSize in range 1..100 (Smithy: GetTables.paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}; GetTablesRequest.MaxResults @range min 1 max 100; GetTablesResponse {TableList, NextToken}). The requested page size therefore bounds every page, not just the first, and NextToken is returned for as long as more tables remain. The recording returns a single-entry TableList plus a NextToken at this step.
Emulator: ignores MaxResults on the continuation request - it returns TableList with an extra second table (the 'elb_logs' entry of the probe database) and omits NextToken, ending the iteration a page early.
Why: a client that sizes its buffers or its display from MaxResults receives more rows than it asked for, and a client that walks pages by NextToken is told the listing is complete when the service would have handed it another page - so the two implementations disagree about where the listing ends.
Fix: the GetTables handler's pagination (the token decode/limit path in the glue catalog listing code), not the serializer: the page limit must be applied to the continuation slice and NextToken emitted whenever the slice was truncated.

Cause 2 of 2 - fixture glue-cflog-get-tables-paginated-and-filtered, step task#6 (token minted on the first page; the cluster also covers glue-tsd-next-token-reused-across-databases#task#8).
AWS: recorded behavior only - GetTablesResponse.NextToken is a Token the service returns opaque, and the corpus asserts it by shape ('<shaped-not-asserted>') rather than by value.
Emulator: returns a token that does not conform to that shape - a bare 32-character hexadecimal digest ('7f91e0d145c13cc13b0640a1409f069c'), i.e. a plain content hash rather than an opaque continuation token of the recorded form. The second fixture in this cluster exercises reusing such a token across databases, where a digest-shaped token carries no scoping.
Why: clients and SDK paginators round-trip the token verbatim, so the value itself is not a requirement - but its form is, and a bare digest also makes a token from one database's listing indistinguishable from another's, so a cross-database replay of the token is not detectable as invalid.
Fix: the GetTables pagination token mint/encode (the same catalog listing code as cause 1) - emit a token of the recorded opaque form that encodes the request scope (catalog, database, expression) and the cursor position.

Traces: glue-cflog-get-tables-paginated-and-filtered#task#7; glue-cflog-get-tables-paginated-and-filtered#task#6 (shared with glue-tsd-next-token-reused-across-databases#task#8).

## Evidence
Both steps answered 200, matching the expected status; the bodies diverge.
- task#7: $.NextToken: missing (expected '<shaped-not-asserted>', got None) and $.TableList[1]: extra (expected None, got the table {'Name': 'elb_logs', 'DatabaseName': 'sim2real_probe_cflog_pg_418aa9e3', ...}). So the continuation page carried 2 tables instead of 1 and terminated the iteration.
- task#6: $.NextToken: value_mismatch (expected '<shaped-not-asserted>', got '7f91e0d145c13cc13b0640a1409f069c'); the same cluster covers glue-tsd-next-token-reused-across-databases#task#8.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture glue-cflog-get-tables-paginated-and-filtered: step task#6 lists the probe database's tables with MaxResults set and captures NextToken; step task#7 replays the continuation request with that token.
3. Observe that the continuation response contains more tables than MaxResults allows and carries no NextToken, and that the token minted at task#6 is a 32-hex digest rather than a token of the recorded shape.
4. glue-tsd-next-token-reused-across-databases step task#8 reproduces the token-shape half of this independently.
