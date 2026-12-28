Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-index-and-table-scan-consumed-capacity
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-index-and-table-scan-consumed-capacity dynamodb-index-query-and-scan-answers-and-capacity-over-large-items dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.LocalSecondaryIndexes.by-n-keys.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.GlobalSecondaryIndexes.by-g-all.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.Table.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.LocalSecondaryIndexes.by-n-inc.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.GlobalSecondaryIndexes.by-g-keys.CapacityUnits
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.ConsumedCapacity.CapacityUnits
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.ConsumedCapacity.Table.CapacityUnits
Issue-Related: 20261219T221849Z-dynamodb-scan-under-reports-consumedcapacity-for-table-and.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 65f9840d127f127052b583d54e90442f09c744a6

# dynamodb: ConsumedCapacity is under-reported for index, table and PartiQL reads (6 causes)

> _Note: this issue was identified against the code base at commit `65f9840d127f127052b583d54e90442f09c744a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
Six net-new wire causes with one shared fault: when a read operation is asked for ConsumedCapacity, the figure the emulator bills the page at is a FRACTION of the figure AWS billed the same page at. The aggregate ConsumedCapacity.CapacityUnits and the per-arm figure (Table / LocalSecondaryIndexes.<name> / GlobalSecondaryIndexes.<name>) are wrong by the same amount, and every case is an under-count, never an over-count. The fault is not confined to Scan: the same under-count appears on a PartiQL ExecuteStatement read. There are 6 causes to close.

Shared AWS reference (all six): Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810) models ConsumedCapacity with CapacityUnits/ReadCapacityUnits/WriteCapacityUnits as double, Table : Capacity, and LocalSecondaryIndexes / GlobalSecondaryIndexes : SecondaryIndexesCapacityMap of Capacity; ReturnConsumedCapacity is an @enum [INDEXES, TOTAL, NONE], and with INDEXES the response carries the aggregate together with the per-table and per-index figures. The model does not state how the number is computed; AWS's documented rule is that a read is billed over the total size of everything the page EVALUATED (not of what it returned), rounded UP once to a 4 KB read unit, halved for an eventually consistent read, and attributed to the arm that served the read. The individual figures quoted per cause below are recorded behavior only.

Shared emulator statement: in each cause the reported CapacityUnits is lower than the recorded one by a whole number of read units, collapsing in the index cases to the 0.5/1.0 minimum, so the page is being billed over far fewer bytes than AWS metered for the same items — either the metered size of a stored item / index entry is too small, or only the projected/returned attributes of the page are summed instead of everything the page evaluated. In every cause Count, ScannedCount and Items match the recording, so the page evaluated the right rows and only the billed size differs.

Shared why: ConsumedCapacity is the only throughput-cost signal a client has. A caller that sizes provisioned throughput, paces a sweep, or asserts on billed units against the emulator computes a budget several times smaller than the same workload costs on AWS, so the workload throttles in production while it never throttles here.

Shared fix: the consumed-capacity accounting shared by the Scan handler and the PartiQL ExecuteStatement handler — the metered size of the rows/index entries a page evaluates and the per-arm aggregation that fills ConsumedCapacity — not the rounding rule, which the repo already pins with its own test.

Related, but NOT carrying these: the open issue 20261219T221849Z-dynamodb-scan-under-reports-consumedcapacity-for-table-and.md describes this same fault in prose and even names several of these fixtures, but its recorded replay keys cover only the generic $.ConsumedCapacity.CapacityUnits and the gsi1/lsi1 arms; this replay reports all six clusters below as UNOWNED, so a fixer closing that issue re-runs none of them. They are filed here so the replay pointer actually covers them. Causes 1-5 overlap that issue's prose; cause 6 (ExecuteStatement) is outside it entirely.

Cause 1 of 6: Scan of a KEYS_ONLY local secondary index bills a quarter of the recorded units.
  AWS: aggregate CapacityUnits 4.0 and LocalSecondaryIndexes.<lsi>.CapacityUnits 4.0 for the page (recorded behavior only; Smithy: ConsumedCapacity.LocalSecondaryIndexes : SecondaryIndexesCapacityMap -> Capacity.CapacityUnits double).
  Emulator: 1.0 on both, HTTP 200 like AWS.
  Why: a caller budgeting index reads under-provisions by 4x.
  Fix: the Scan handler's consumed-capacity accounting for an index arm.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#10 (cluster also covers #task#11).

Cause 2 of 6: Scan of an ALL-projected global secondary index bills 2.5 where AWS bills 4.0.
  AWS: aggregate CapacityUnits 4.0 and GlobalSecondaryIndexes.<gsi>.CapacityUnits 4.0 (recorded behavior only).
  Emulator: 2.5 on both.
  Why: as above; the shortfall is a whole read unit plus the rounding.
  Fix: the Scan handler's consumed-capacity accounting for a GSI arm.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#12.

Cause 3 of 6: Scan of the base table bills 5.0 where AWS bills 8.0.
  AWS: aggregate CapacityUnits 8.0 and Table.CapacityUnits 8.0 (recorded behavior only).
  Emulator: 5.0 on both.
  Why: base-table sweeps are budgeted at ~60% of their real cost.
  Fix: the Scan handler's metered item size for the base table.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#13.

Cause 4 of 6: Scan of an INCLUDE-projected local index over large items bills 1.0 where AWS bills 4.0.
  AWS: aggregate CapacityUnits 4.0 and LocalSecondaryIndexes.<lsi>.CapacityUnits 4.0 (recorded behavior only).
  Emulator: 1.0 on both.
  Why: the INCLUDE projection's stored size is evidently not metered.
  Fix: the metered size of an INCLUDE-projected index entry.
  Traces: dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13.

Cause 5 of 6: Scan of a KEYS_ONLY global index over large items bills the 0.5 minimum where AWS bills 2.0.
  AWS: aggregate CapacityUnits 2.0 and GlobalSecondaryIndexes.<gsi>.CapacityUnits 2.0 (recorded behavior only).
  Emulator: 0.5 on both — the eventually-consistent minimum, i.e. nothing above one sub-4 KB read is being counted.
  Fix: the metered size of a KEYS_ONLY index entry.
  Traces: dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#14.

Cause 6 of 6: a PartiQL ExecuteStatement read bills 1.0 where AWS bills 2.5, on the aggregate and on the Table arm.
  AWS: aggregate CapacityUnits 2.5 and Table.CapacityUnits 2.5 for the statement (recorded behavior only; Smithy: ExecuteStatement input ReturnConsumedCapacity : ReturnConsumedCapacity, output ConsumedCapacity : ConsumedCapacity).
  Emulator: 1.0 on both, HTTP 200 like AWS.
  Why: PartiQL callers get the same under-count as Scan callers, and this path is not covered by the open Scan capacity issue at all.
  Fix: the ExecuteStatement handler's consumed-capacity accounting (it should share the read-metering path with Scan rather than billing the returned rows).
  Traces: dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. All six clusters answer the correct HTTP status (200 vs 200) and diverge only on capacity members. All six are reported with an EMPTY owned_by and an empty stub_path, i.e. net-new.

Cause 1 — dynamodb-index-and-table-scan-consumed-capacity#task#10 (Scan, cluster size 2, also #task#11):
  $.ConsumedCapacity.CapacityUnits: expected 4.0, got 1.0
  $.ConsumedCapacity.LocalSecondaryIndexes.by-n-keys.CapacityUnits: expected 4.0, got 1.0
Cause 2 — dynamodb-index-and-table-scan-consumed-capacity#task#12 (Scan):
  $.ConsumedCapacity.CapacityUnits: expected 4.0, got 2.5
  $.ConsumedCapacity.GlobalSecondaryIndexes.by-g-all.CapacityUnits: expected 4.0, got 2.5
Cause 3 — dynamodb-index-and-table-scan-consumed-capacity#task#13 (Scan):
  $.ConsumedCapacity.CapacityUnits: expected 8.0, got 5.0
  $.ConsumedCapacity.Table.CapacityUnits: expected 8.0, got 5.0
Cause 4 — dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13 (Scan):
  $.ConsumedCapacity.CapacityUnits: expected 4.0, got 1.0
  $.ConsumedCapacity.LocalSecondaryIndexes.by-n-inc.CapacityUnits: expected 4.0, got 1.0
Cause 5 — dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#14 (Scan):
  $.ConsumedCapacity.CapacityUnits: expected 2.0, got 0.5
  $.ConsumedCapacity.GlobalSecondaryIndexes.by-g-keys.CapacityUnits: expected 2.0, got 0.5
Cause 6 — dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions#task#12 (ExecuteStatement):
  $.ConsumedCapacity.CapacityUnits: expected 2.5, got 1.0
  $.ConsumedCapacity.Table.CapacityUnits: expected 2.5, got 1.0

The index names (by-n-keys, by-g-all, by-n-inc, by-g-keys) are the fixtures' own index names and are not part of the requirement; the requirement is that the per-arm figure for whichever arm served the read equals the aggregate and equals what AWS metered for the evaluated bytes.

Model evidence: smithy_query shape ConsumedCapacity -> {CapacityUnits, ReadCapacityUnits, WriteCapacityUnits : double; Table : Capacity; LocalSecondaryIndexes, GlobalSecondaryIndexes : SecondaryIndexesCapacityMap}; shape Capacity -> {ReadCapacityUnits, WriteCapacityUnits, CapacityUnits : double}.

## Resolution

All six causes are fixed, by one rule rather than six figures: a read that NAMES a partition
of its source (a `Query`, a `GetItem`, a PartiQL statement whose clause pins the source's
partition key) reads that one partition and is charged one rounding over what the source held
for the rows it read there, while a read that names none (a `Scan`, and the statement planned
as one) has to read EVERY partition the source is spread over — each of those reads rounded to
the 4 KB read unit on its own, never under the one unit a read takes, so a partition the sweep
found nothing in carries that unit too. How many partitions a source has follows the throughput
it serves (3,000 read / 1,000 write units a partition; an on-demand source is pre-warmed for
12,000 read and 4,000 write request units, so it is spread over four). The accounting lives in
`src/state/swept_capacity.rs` and is used by `Scan` and by the PartiQL `SELECT` whose plan is a
scan; `Query`, `GetItem`, the batched and transactional reads and the per-item base-table fetch
of an index read are unchanged, because each of them names what it reads.

The rule is pinned by `tests/all/swept_read_capacity.rs` over the capacity mode and throughput
of the source, the source itself (table, all-projected index, keys-only index), what the swept
partition holds, the consistency asked for, the reader and the segment count; the suites that
pinned the old page-wide rounding for scans were updated to it.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters whose divergence_key is service=dynamodb|Scan|status=200->200 or service=dynamodb|ExecuteStatement|status=200->200 and whose detail names $.ConsumedCapacity.CapacityUnits.
3. Representative: fixture dynamodb-index-and-table-scan-consumed-capacity, step task#10 — create the fixture's table with its local and global secondary indexes, load its items, Scan the KEYS_ONLY local index with ReturnConsumedCapacity=INDEXES, and compare ConsumedCapacity.CapacityUnits and ConsumedCapacity.LocalSecondaryIndexes.<name>.CapacityUnits against the recorded 4.0 / 4.0.
4. Repeat for #task#12 (ALL-projected GSI, 4.0) and #task#13 (base table, 8.0); then dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13 (4.0) and #task#14 (2.0); then dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions#task#12 (ExecuteStatement, 2.5).
5. Inspect the bytes each page is billed over (the metered size of every row/index entry the page EVALUATED, including non-projected attributes where AWS meters them) rather than the rounding step, which the repo's existing read-capacity test already pins.
