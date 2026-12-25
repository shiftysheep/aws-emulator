Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order dynamodb-scan-unfiltered-string-hash-key-returns-stable-order dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not dynamodb-scan-filter-count-paging-and-segments dynamodb-scan-total-segments-4096-pins-number-partition-keys dynamodb-trajwf-parallel-scan-segment-contract
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].l.L[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].n.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].ns
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].s.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*]
Issue-Related: 20261219T221849Z-dynamodb-scan-under-reports-consumedcapacity-for-table-and.md
Issue-Related: 20261222T065802Z-dynamodb-parallel-scan-segments-do-not-partition-the-table.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: de4e306bb8a187874b08586b9270a7a182c49f5f

# dynamodb: Scan ignores partition-key hash order, so item order and parallel-scan segment shares both diverge

> _Note: this issue was identified against the code base at commit `de4e306bb8a187874b08586b9270a7a182c49f5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
THIS BUNDLE CONTAINS 7 CAUSES (7 wire divergence clusters that share one root fault). All 7 must be closed before this issue is submitted. None of them is stub-blocked and none is reported OWNED by an open issue in the wire replay report (every one carries stub_path "" and owned_by []).

Shared fault: the emulator enumerates a table's items in the order it stored them (insertion order) instead of the order AWS's internal partition-key hash imposes, and it derives a parallel Scan's segment share from that same enumeration rather than from a deterministic function of the partition key. Both the order of Items inside one page and which Segment of a TotalSegments-way split owns an item therefore diverge. Every step below answers HTTP 200; the divergence is in Items / Count / ScannedCount.

Cause 1 of 7: an unfiltered Scan of a table with a NUMBER partition key returns the items in an order other than AWS's.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810) models Scan output Items -> ItemList with Count/ScannedCount and LastEvaluatedKey, and the operation is @paginated(inputToken: ExclusiveStartKey, outputToken: LastEvaluatedKey, items: Items, pageSize: Limit); the enumeration order itself is recorded behavior only. The recording shows a fixed, repeatable order for a given table and key set that is NOT insertion order and NOT numeric order: for partition keys {2,3,8,99,150,255,...} the recorded page begins pk.N '8' and places '150' at index 4 and '99' at index 9. The requirement is the property, not these values: the order is a deterministic function of the partition key (AWS's hash order), identical on a repeated scan and consistent with how pages are cut by Limit/LastEvaluatedKey.
Emulator: the same Scan answers 200 with the same item SET in a different sequence — `$.Items[0].pk.N: value_mismatch (expected '8', got '150')`, `$.Items[3].pk.N: (expected '255', got '8')`, `$.Items[9].pk.N: (expected '99', got '255')`.
Why: order determines which rows land on which page. A client that scans with Limit and checkpoints on LastEvaluatedKey reads a different row on page N than it would against AWS, and any assertion or downstream join keyed on scan position is wrong; a client comparing a page against a previously captured page sees spurious drift.
Fix: the item-enumeration component behind the Scan handler in the dynamodb service crate (services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/scan.rs and the table item store it iterates) — items must be enumerated in a stable order derived from the partition key, independent of insertion order, with paging cut over that order.
Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (representative), same cluster #task#5.

Cause 2 of 7: the same reordering on a STRING partition key.
AWS: as Cause 1; the recording has 'pluto' at index 1, 'earth' at 2, 'mars' at 3, 'mercury' at 6, 'jupiter' at 7 and 'saturn' at 9 — again neither insertion nor lexicographic order.
Emulator: 200 with the pairs transposed — `$.Items[1].pk.S: value_mismatch (expected 'pluto', got 'earth')`, `$.Items[7].pk.S: (expected 'jupiter', got 'saturn')`, `$.Items[9].pk.S: (expected 'saturn', got 'jupiter')`.
Why / Fix: as Cause 1 — the ordering rule must hold for every scalar key type, not just one.
Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (representative), same cluster #task#5.

Cause 3 of 7: a Scan carrying a FilterExpression returns the surviving items in the wrong order, so a projected/filtered page is shuffled.
AWS: as Cause 1 — filtering removes items but does not change the relative order of those that remain; the recording has the 'b'/n '-3' item at index 0 and the 'a'/n '7' item at index 1.
Emulator: 200 with those two items transposed — `$.Items[0].pk.S: value_mismatch (expected 'b', got 'a')`, `$.Items[0].n.N: (expected '-3', got '7')`, `$.Items[1].pk.S: (expected 'a', got 'b')`, plus the list/set members moving with them (`$.Items[0].l.L[0]: extra`, `$.Items[1].ns: missing`).
Why / Fix: as Cause 1. A client that filters and takes the first match gets a different item than AWS would hand it.
Traces: dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6.

Cause 4 of 7: with a filter plus paging, the reordering changes WHICH items the page contains, not merely their positions.
AWS: as Cause 1; the recorded page holds the pk 'r3' (score N '1') and pk 'r0' (score N '5') items.
Emulator: 200 with a page holding pk 'r4' and pk 'r1' instead — `$.Items[0]: missing (expected the r3 item, got the r4 item)`, `$.Items[1]: extra (expected the r0 item, got the r1 item)`. The same step also bills `$.ConsumedCapacity.CapacityUnits: value_mismatch (expected 1.0, got 0.5)`; the under-billing symptom is the subject of open issues 20261219T221849Z-dynamodb-scan-under-reports-consumedcapacity-for-table-and.md and 20261221T032017Z-dynamodb-consumedcapacity-on-scan-and-partiql-executestatement-reads.md, NEITHER of which carries this fixture/step (the replay report lists this cluster with owned_by []), so the capacity figure must be corrected here too: the page is charged over the bytes of the items actually read.
Why / Fix: as Cause 1 — this is the ordering fault made visible across a page boundary, where it drops rows a client paging the table never sees at all.
Traces: dynamodb-scan-filter-count-paging-and-segments#task#11.

Cause 5 of 7: with a large TotalSegments (4096) and a numeric partition key, the segment AWS pins an item to comes back EMPTY.
AWS: Smithy Scan input Segment -> ScanSegment @range 0..999999 and TotalSegments -> ScanTotalSegments @range 1..1000000; Segment is documented as identifying "an individual segment to be scanned by an application worker", zero-based and less than TotalSegments. The partitioning is recorded behavior: each item belongs to EXACTLY ONE segment by a deterministic function of its partition key, so one segment's scan is a fixed repeatable subset and the union over all segments is the whole table with no duplicates. The recording shows the queried segment returning the pk N '300300' item with Count 1 / ScannedCount 1.
Emulator: 200 with `$.Count: value_mismatch (expected 1, got 0)`, `$.Items[0]: missing (expected {'pk': {'N': '300300'}}, got None)`, `$.ScannedCount: value_mismatch (expected 1, got 0)` — the item was assigned to a different segment.
Why: a client that shards a scan by Segment across workers reads a different partitioning than AWS's; a worker that checkpoints (Segment, LastEvaluatedKey) and resumes, or validates per-segment counts, sees rows move between workers and any "this segment owns these keys" invariant is false.
Fix: the Segment/TotalSegments filter in the Scan handler — the segment of an item must be a deterministic function of its partition key (not of its position in the enumeration), with every item in exactly one segment and the union of all segments equal to the unsegmented scan.
Traces: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (representative), same cluster #task#8 and #task#9.

Cause 6 of 7: with TotalSegments=2 the first segment returns nothing where AWS returns its two items.
AWS: as Cause 5; the recording has that segment returning Count 2 / ScannedCount 2 with the two items it owns (the wf-alpha/web-003 and wf-alpha/web-001 items).
Emulator: 200 with `$.Count: value_mismatch (expected 2, got 0)`, both `$.Items[0]`/`$.Items[1]: missing`, `$.ScannedCount: (expected 2, got 0)`.
Why / Fix: as Cause 5.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#6.

Cause 7 of 7: the complementary segment of that same scan returns the WHOLE table, so items are duplicated across segments.
AWS: as Cause 5 — exactly one segment owns each item, so this segment returns Count 1 / ScannedCount 1.
Emulator: 200 with `$.Count: value_mismatch (expected 1, got 3)` and `$.ScannedCount: (expected 1, got 3)` — all three table items, i.e. the Segment filter is not applied for this segment (`$.Items[1]` and `$.Items[2]: extra`, and the wrong item in position 0). Taken with Cause 6, every item funnels into one segment: a parallel scan hands one worker the whole table and the others nothing, so a merged result duplicates rows and the summed ScannedCount is TotalSegments x table size.
Why / Fix: as Cause 5.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#7.

Related but NOT covering these: open issue 20261222T065802Z-dynamodb-parallel-scan-segments-do-not-partition-the-table.md describes the same segment-partitioning fault and even names these fixtures in its prose, but this run's replay report records Causes 5-7 with owned_by [] — they are not bound to it as its replay key, and they still reproduce at the current commit, so they are filed here together with the ordering causes they share a root with. Fixed issue 20261219T221849Z-dynamodb-scan-enumerates-items-in-an-order-other.md claimed the enumeration-order cause and Causes 1-4 reproduce, so that fix did not hold; a resolved issue covers nothing.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 11401/11606 steps passed (98.2%), bootstrap_signal false, emulator_up true, 38 divergence clusters, all on service dynamodb. The seven clusters below each carry stub_path "" and owned_by [].

Cluster index 33 — fixture dynamodb-scan-unfiltered-number-hash-key-returns-stable-order step task#4, operation Scan, expected 200, actual 200:
  $.Items[0].pk.N: value_mismatch (expected '8', got '150')
  $.Items[1].pk.N: value_mismatch (expected '3', got '2')
  $.Items[2].pk.N: value_mismatch (expected '2', got '3')
  $.Items[3].pk.N: value_mismatch (expected '255', got '8')
  $.Items[4].pk.N: value_mismatch (expected '150', got '99')
  $.Items[9].pk.N: value_mismatch (expected '99', got '255')
  Also affected: same fixture #task#5.

Cluster index 34 — fixture dynamodb-scan-unfiltered-string-hash-key-returns-stable-order step task#4, expected 200, actual 200:
  $.Items[1].pk.S: (expected 'pluto', got 'earth'); $.Items[2].pk.S: (expected 'earth', got 'pluto'); $.Items[3].pk.S: (expected 'mars', got 'mercury'); $.Items[6].pk.S: (expected 'mercury', got 'mars'); $.Items[7].pk.S: (expected 'jupiter', got 'saturn'); $.Items[9].pk.S: (expected 'saturn', got 'jupiter')
  Also affected: same fixture #task#5.

Cluster index 29 — fixture dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not step task#6, expected 200, actual 200:
  $.Items[0].s.S: (expected 'hi', got 'hello'); $.Items[0].pk.S: (expected 'b', got 'a'); $.Items[0].n.N: (expected '-3', got '7'); $.Items[1].pk.S: (expected 'a', got 'b'); $.Items[1].n.N: (expected '7', got '-3'); $.Items[0].l.L[0]/[1]: extra; $.Items[1].l.L[0]/[1]: missing; $.Items[1].ns: missing (expected {'NS': ['1','2']}).

Cluster index 28 — fixture dynamodb-scan-filter-count-paging-and-segments step task#11, expected 200, actual 200:
  $.ConsumedCapacity.CapacityUnits: (expected 1.0, got 0.5)
  $.Items[0]: missing (expected {'score': {'N': '1'}, 'pk': {'S': 'r3'}, 'state': {'S': 'open'}, 'label': {'S': 'L3'}}, got the r4 item)
  $.Items[1]: extra (expected the r0 item, got {'pk': {'S': 'r1'}, 'state': {'S': 'closed'}, 'score': {'N': '7'}, 'label': {'S': 'L1'}})

Cluster index 32 — fixture dynamodb-scan-total-segments-4096-pins-number-partition-keys step task#6, expected 200, actual 200:
  $.Count: (expected 1, got 0); $.Items[0]: missing (expected {'pk': {'N': '300300'}}); $.ScannedCount: (expected 1, got 0)
  Also affected: same fixture #task#8, #task#9.

Cluster index 35 — fixture dynamodb-trajwf-parallel-scan-segment-contract step task#6, expected 200, actual 200:
  $.Count: (expected 2, got 0); $.Items[0]: missing (wf-alpha/web-003 item); $.Items[1]: missing (wf-alpha/web-001 item); $.ScannedCount: (expected 2, got 0)

Cluster index 36 — fixture dynamodb-trajwf-parallel-scan-segment-contract step task#7, expected 200, actual 200:
  $.Count: (expected 1, got 3); $.Items[0].workflowId.S: (expected 'wf-beta', got 'wf-alpha'); $.Items[0].id.S: (expected 'web-002', got 'web-001'); $.Items[1]: extra; $.Items[2]: extra; $.ScannedCount: (expected 1, got 3)

Model citation (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): Scan input Segment -> ScanSegment @range 0..999999, TotalSegments -> ScanTotalSegments @range 1..1000000, Limit -> PositiveIntegerObject @range min 1; output Items -> ItemList, Count/ScannedCount Integer default 0, LastEvaluatedKey -> Key; @paginated(inputToken ExclusiveStartKey, outputToken LastEvaluatedKey, items Items, pageSize Limit). The concrete key values, item attributes, workflow ids and table names in the recordings are per-run values; the requirements are the two properties — a deterministic partition-key-derived enumeration order, and a segment assignment that is a partition of the table (exactly one segment per item, union over all segments equal to the unsegmented scan).

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-wire-aws-v1; the six fixtures named under Traces reproduce all seven causes.
2. Causes 1/2 manually: CreateTable keyed (pk HASH) PAY_PER_REQUEST, wait ACTIVE, PutItem ten items with numeric pk values {2,3,8,99,150,255,...} (and, for Cause 2, a second table with string pk values {earth, mars, mercury, jupiter, saturn, pluto, ...}). Scan the table with no filter and record the order of Items. Assert the order is NOT the insertion order, that it is identical on a repeated scan, and that it matches the recorded fixture order.
3. Cause 3: on a table holding items ('a', n 7, s 'hello', l [1,'two']) and ('b', n -3, s 'hi', ns {1,2}), Scan with the fixture's FilterExpression and assert the surviving items keep the same relative order as the unfiltered scan (the 'b' item first).
4. Cause 4: on the filtered/paged table of dynamodb-scan-filter-count-paging-and-segments, Scan with the same Limit/ExclusiveStartKey and assert the page contains the r3 and r0 items (not r4/r1), and that ConsumedCapacity.CapacityUnits is billed over the bytes actually read (1.0, not 0.5).
5. Causes 6/7: CreateTable keyed (workflowId HASH, id RANGE) PAY_PER_REQUEST, wait ACTIVE, put (wf-alpha, web-001), (wf-alpha, web-003), (wf-beta, web-002). Scan(TotalSegments=2, Segment=0) and Scan(TotalSegments=2, Segment=1); assert each item appears in EXACTLY ONE result, the Counts sum to 3, and neither segment returns the whole table. Repeat both scans and assert each segment returns the same key set (stability).
6. Cause 5: on a table with a numeric partition key holding pk={'N':'300300'}, Scan with TotalSegments=4096 over the segment that owns it (sweep segments if needed) and assert exactly one segment answers Count 1 / ScannedCount 1 with that item and that the union over all segments is the whole table with no duplicates.
7. Regression guard: an unsegmented Scan must still return every item exactly once with Count/ScannedCount equal to the union of the segmented scans, and paging a segment with LastEvaluatedKey/ExclusiveStartKey must stay inside that segment and follow the same enumeration order.
