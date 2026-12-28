Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-index-and-table-scan-consumed-capacity
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-index-and-table-scan-consumed-capacity dynamodb-index-query-and-scan-answers-and-capacity-over-large-items dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity dynamodb-scan-return-consumed-capacity dynamodb-scan-on-index-consumed-capacity-attributes-the-index
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.GlobalSecondaryIndexes.gsi1.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.LocalSecondaryIndexes.lsi1.CapacityUnits
Issue-Related: 20261219T030000Z-dynamodb-read-capacity-page-bytes-differ-from-the-recorded-totals.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# dynamodb: Scan under-reports ConsumedCapacity for table and index reads (8 causes)

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
Eight net-new wire causes with one shared fault: when Scan is asked for ConsumedCapacity, the figure the emulator bills a page at is a FRACTION of the figure AWS billed the same page at — the aggregate and the per-arm figure are equally wrong, and every case is an under-count, never an over-count. There are 8 causes to close.

Shared AWS reference for all eight: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810) models Scan.ReturnConsumedCapacity : ReturnConsumedCapacity @enum [INDEXES, TOTAL, NONE] — with INDEXES the response carries the aggregate ConsumedCapacity.CapacityUnits (double) together with ConsumedCapacity.Table / .LocalSecondaryIndexes.<name> / .GlobalSecondaryIndexes.<name> as Capacity.CapacityUnits (double). The model does not state how the number is computed; AWS's rule (Developer Guide, read capacity) is that a read is billed over the TOTAL size of everything the page EVALUATED — not of what it returned — rounded UP once to a 4 KB read unit, halved for an eventually consistent read, and billed on the arm that served the read. The exact figures below are recorded behavior only.

Shared emulator statement: in each cause the reported CapacityUnits is lower than the recorded one by a whole number of read units (and in the index cases it collapses to the 0.5/1.0 minimum), so the page is being billed over far fewer bytes than AWS metered for the same items — either the metered size of a stored item / index entry is too small, or only the projected/returned attributes of the page are summed instead of everything the page evaluated.

Shared why: ConsumedCapacity is the only signal a client has for throughput cost. A caller that sizes provisioned throughput, paces a sweep, or asserts on the billed units from the emulator computes a budget several times smaller than the one the same workload costs on AWS, so the workload throttles in production while it never throttles here.

Shared fix: the Scan handler's consumed-capacity accounting — the metered size of the rows/index entries a page evaluates and the per-arm aggregation that fills ConsumedCapacity — not the rounding rule (which the repo already pins with its own test).

Related, but NOT covering these: the open issue 20261219T030000Z-dynamodb-read-capacity-page-bytes-differ-from-the-recorded-totals.md describes the same shape of fault (the emulator's byte total for a page differing from the one AWS billed); this replay reports every cluster below as unowned, so they are filed here. That issue claims the emulator's total is up to one unit HIGHER than AWS's; the current replay shows the opposite direction on all eight, so the accounting has moved since.

Cause 1 of 8: Scan of a KEYS_ONLY local secondary index bills a quarter of the recorded units.
  AWS: aggregate CapacityUnits 4.0 and LocalSecondaryIndexes.<lsi>.CapacityUnits 4.0 for the page.
  Emulator: 1.0 on both.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#10 (cluster also covers #task#11).

Cause 2 of 8: Scan of an ALL-projected global secondary index bills 2.5 where AWS bills 4.0.
  AWS: aggregate CapacityUnits 4.0 and GlobalSecondaryIndexes.<gsi>.CapacityUnits 4.0.
  Emulator: 2.5 on both.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#12.

Cause 3 of 8: Scan of the base table bills 5.0 where AWS bills 8.0.
  AWS: aggregate CapacityUnits 8.0 and Table.CapacityUnits 8.0.
  Emulator: 5.0 on both.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#13.

Cause 4 of 8: Scan of an INCLUDE-projected local index over large items bills 1.0 where AWS bills 4.0.
  AWS: aggregate CapacityUnits 4.0 and LocalSecondaryIndexes.<lsi>.CapacityUnits 4.0.
  Emulator: 1.0 on both.
  Traces: dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13.

Cause 5 of 8: Scan of a KEYS_ONLY global index over large items bills the 0.5 minimum where AWS bills 2.0.
  AWS: aggregate CapacityUnits 2.0 and GlobalSecondaryIndexes.<gsi>.CapacityUnits 2.0.
  Emulator: 0.5 on both.
  Traces: dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#14.

Cause 6 of 8: a paged table Scan bills 1.0 where AWS bills 4.0 for the same page.
  AWS: aggregate CapacityUnits 4.0.
  Emulator: 1.0.
  Traces: dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity#task#8 (cluster also covers dynamodb-scan-return-consumed-capacity#task#7 and #task#8).

Cause 7 of 8: Scan on a global index with ReturnConsumedCapacity=INDEXES bills 0.5 where AWS bills 2.0.
  AWS: aggregate CapacityUnits 2.0 and GlobalSecondaryIndexes.gsi1.CapacityUnits 2.0.
  Emulator: 0.5 on both.
  Traces: dynamodb-scan-on-index-consumed-capacity-attributes-the-index#task#5.

Cause 8 of 8: the same Scan on a local index bills 0.5 where AWS bills 2.0.
  AWS: aggregate CapacityUnits 2.0 and LocalSecondaryIndexes.lsi1.CapacityUnits 2.0.
  Emulator: 0.5 on both.
  Traces: dynamodb-scan-on-index-consumed-capacity-attributes-the-index#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. All eight clusters are Scan, HTTP 200 vs 200, diverging only on capacity members.

Cause 1 (dynamodb-index-and-table-scan-consumed-capacity#task#10, cluster size 2):
  $.ConsumedCapacity.CapacityUnits: expected 4.0, got 1.0
  $.ConsumedCapacity.LocalSecondaryIndexes.by-n-keys.CapacityUnits: expected 4.0, got 1.0
Cause 2 (dynamodb-index-and-table-scan-consumed-capacity#task#12):
  $.ConsumedCapacity.CapacityUnits: expected 4.0, got 2.5
  $.ConsumedCapacity.GlobalSecondaryIndexes.by-g-all.CapacityUnits: expected 4.0, got 2.5
Cause 3 (dynamodb-index-and-table-scan-consumed-capacity#task#13):
  $.ConsumedCapacity.CapacityUnits: expected 8.0, got 5.0
  $.ConsumedCapacity.Table.CapacityUnits: expected 8.0, got 5.0
Cause 4 (dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13):
  $.ConsumedCapacity.CapacityUnits: expected 4.0, got 1.0
  $.ConsumedCapacity.LocalSecondaryIndexes.by-n-inc.CapacityUnits: expected 4.0, got 1.0
Cause 5 (dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#14):
  $.ConsumedCapacity.CapacityUnits: expected 2.0, got 0.5
  $.ConsumedCapacity.GlobalSecondaryIndexes.by-g-keys.CapacityUnits: expected 2.0, got 0.5
Cause 6 (dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity#task#8, cluster size 3):
  $.ConsumedCapacity.CapacityUnits: expected 4.0, got 1.0
Cause 7 (dynamodb-scan-on-index-consumed-capacity-attributes-the-index#task#5):
  $.ConsumedCapacity.CapacityUnits: expected 2.0, got 0.5
  $.ConsumedCapacity.GlobalSecondaryIndexes.gsi1.CapacityUnits: expected 2.0, got 0.5
Cause 8 (dynamodb-scan-on-index-consumed-capacity-attributes-the-index#task#6):
  $.ConsumedCapacity.CapacityUnits: expected 2.0, got 0.5
  $.ConsumedCapacity.LocalSecondaryIndexes.lsi1.CapacityUnits: expected 2.0, got 0.5

In every cause Count, ScannedCount and Items match the recording, so the page evaluated the right rows and only the billed size differs.

Model evidence: smithy_query operation Scan -> output ConsumedCapacity : ConsumedCapacity; shape ConsumedCapacity -> members CapacityUnits/ReadCapacityUnits/WriteCapacityUnits (double), Table : Capacity, LocalSecondaryIndexes / GlobalSecondaryIndexes : SecondaryIndexesCapacityMap; shape ReturnConsumedCapacity -> enum values [INDEXES, TOTAL, NONE] with the documented contract that INDEXES returns the aggregate together with the per-table and per-index figures.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters keyed service=dynamodb|Scan|status=200->200 whose detail names $.ConsumedCapacity.CapacityUnits.
3. Representative: fixture dynamodb-index-and-table-scan-consumed-capacity, step task#10 — create the table with its local and global secondary indexes, load the fixture's items, then Scan the KEYS_ONLY local index with ReturnConsumedCapacity=INDEXES and compare ConsumedCapacity.CapacityUnits and ConsumedCapacity.LocalSecondaryIndexes.<name>.CapacityUnits against the recording (4.0 / 4.0).
4. Repeat for #task#12 (ALL-projected GSI, 4.0), #task#13 (base table, 8.0), dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13 and #task#14, dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity#task#8, and dynamodb-scan-on-index-consumed-capacity-attributes-the-index#task#5 and #task#6.
5. Check the bytes the page is billed over (the metered size of each row/index entry the page evaluated) rather than the rounding, which the repo's read_capacity_aggregation test already pins.
