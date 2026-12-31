Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order dynamodb-scan-unfiltered-string-hash-key-returns-stable-order dynamodb-scan-filter-count-paging-and-segments dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not dynamodb-scan-total-segments-4096-pins-number-partition-keys dynamodb-trajwf-parallel-scan-segment-contract
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].l.L[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].n.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].ns
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].s.S
Issue-Related: 20261226T204307Z-dynamodb-parallel-scan-segment-totalsegments-does-not-partition.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: b038ce979634d338b50673141d245512f70379ac

# DynamoDB Scan item order and parallel-segment membership ignore partition-key hash order

> _Note: this issue was identified against the code base at commit `b038ce979634d338b50673141d245512f70379ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
THIS BUNDLE CONTAINS 7 CAUSES (7 wire divergence clusters that share one root fault). All 7 must be closed before this issue is submitted. Every one of them is reported in this run's wire replay with stub_path "" AND owned_by [] — none is stub-blocked and none is carried as a bound replay key by any open issue.

Shared fault: the emulator enumerates a table's items in its own store order (insertion order) instead of DynamoDB's partition-key hash order, and it derives a parallel Scan's segment membership from that enumeration position rather than from the item's partition key. HTTP status is 200 and correct in every cause below; the divergence is entirely in the composition and ORDER of Items, and in Count/ScannedCount for the segmented cases.

Cause 1 of 7: an unfiltered Scan of a table with a NUMBER partition key returns the items in the wrong order.
AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json) models Scan output Items -> ItemList, Count/ScannedCount -> Integer (default 0), LastEvaluatedKey -> Key; the model does not state the ordering, so this is recorded behavior only. The recording shows an unfiltered Scan returning every item of the table exactly once in a deterministic, repeatable order that is a function of the item's PARTITION KEY (DynamoDB's internal hash order), NOT of the order the items were written: for a numeric hash key the recorded order interleaves small and large numbers (it is a hash order, not a numeric sort), and the same order is produced again on a repeat Scan and when the Scan is paged. The concrete key values in the recording are per-run values filling that template; the requirement is that the order be a stable function of the partition key.
Emulator: answers 200 with the items in a different sequence — $.Items[0].pk.N: value_mismatch (expected '8', got '150'), $.Items[1].pk.N (expected '3', got '2'), $.Items[2].pk.N (expected '2', got '3'), $.Items[3].pk.N (expected '255', got '8'), $.Items[4].pk.N (expected '150', got '99'), $.Items[9].pk.N (expected '99', got '255'). The multiset of items is right; the order is the store's own enumeration.
Why: a client that pages a Scan with LastEvaluatedKey/ExclusiveStartKey, or that compares two Scans of an unchanged table, sees rows in a different sequence than AWS gives and cannot reproduce page boundaries; anything that asserts on positional results (test fixtures, snapshot comparisons, resumable exports) reads different rows at the same offset.
Fix: the item-enumeration used by the Scan handler in the dynamodb service crate (the table's item store iteration order feeding the scan operation) — items must be enumerated in a deterministic order derived from the partition key's hash, not from insertion order.
Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (representative; same cluster also affects #task#5).

Cause 2 of 7: the same wrong order for a table with a STRING partition key.
AWS: as Cause 1 — recorded behavior only; the recording's unfiltered Scan order over string hash keys is again a stable hash order, not lexicographic and not insertion order.
Emulator: 200 with $.Items[1].pk.S: value_mismatch (expected 'pluto', got 'earth'), $.Items[2].pk.S (expected 'earth', got 'pluto'), $.Items[3].pk.S (expected 'mars', got 'mercury'), $.Items[6].pk.S (expected 'mercury', got 'mars'), $.Items[7].pk.S (expected 'jupiter', got 'saturn'), $.Items[9].pk.S (expected 'saturn', got 'jupiter').
Why / Fix: as Cause 1 — the ordering must hold for every partition-key type, so the fix cannot be a type-specific sort.
Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (same cluster also affects #task#5).

Cause 3 of 7: a Scan carrying a FilterExpression returns the surviving items in the wrong order, so the page the filter produces is composed of different rows than AWS's.
AWS: Smithy models Scan input FilterExpression -> ConditionExpression, Limit -> PositiveIntegerObject (@range min 1), Select -> Select, Segment/TotalSegments -> ScanSegment/ScanTotalSegments; AWS applies the filter AFTER reading items in the table's scan order, so for a given Limit the page contains the filter survivors drawn in that same partition-key order. Recorded behavior: the page in question contains the items AWS's order places there.
Emulator: 200 with a page built from the emulator's own order — $.Items[0]: missing (expected {'score': {'N': '1'}, 'pk': {'S': 'r3'}, 'state': {'S': 'open'}, 'label': {'S': 'L3'}}, got {'pk': {'S': 'r4'}, ...}) and $.Items[1]: extra (expected the 'r0' item, got the 'r1' item). The filter itself evaluates correctly; the rows it is applied to arrive in the wrong sequence.
Why: filtered paging is how clients walk a large table. With the wrong underlying order, a client reading page N gets rows AWS puts on another page, and a resumed scan can skip or repeat rows.
Fix: as Cause 1 — the enumeration order the Scan handler's filter and Limit are applied over, in the dynamodb service crate's scan handler.
Traces: dynamodb-scan-filter-count-paging-and-segments#task#11.

Cause 4 of 7: the same wrong order on a Scan whose FilterExpression uses size/IN/BETWEEN/contains/attribute_type/NOT, so the two returned items are transposed and one item's attribute set differs at each position.
AWS: as Cause 3 (recorded behavior for the ordering; the filter functions themselves are modeled through FilterExpression -> ConditionExpression).
Emulator: 200 with the two items swapped — $.Items[0].pk.S: value_mismatch (expected 'b', got 'a'), $.Items[1].pk.S (expected 'a', got 'b'), and consequently every scalar and the list/number-set members under each position diverge ($.Items[0].s.S expected 'hi' got 'hello', $.Items[0].n.N expected '-3' got '7', $.Items[0].l.L[0]/[1] extra, $.Items[1].ns missing). The set of items returned is correct; only their positions are not.
Why / Fix: as Cause 3.
Traces: dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6.

Cause 5 of 7: with TotalSegments=4096 and a NUMBER partition key, the segment AWS pins an item to comes back empty.
AWS: Smithy models Segment -> ScanSegment (@range 0..999999) and TotalSegments -> ScanTotalSegments (@range 1..1000000), and documents Segment as identifying "an individual segment to be scanned by an application worker", zero-based, greater than or equal to 0 and less than TotalSegments, with LastEvaluatedKey to be resumed "with the same segment ID". The partitioning itself is recorded behavior only: each item belongs to EXACTLY ONE segment as a deterministic function of its partition key, so a segment's Scan is a fixed repeatable subset, the union over all segments is the whole table, and no item appears twice. The recording has the owning segment answering 200 with Count 1 / ScannedCount 1 and the single item.
Emulator: 200 with $.Count: value_mismatch (expected 1, got 0), $.Items[0]: missing (expected the item whose partition key the fixture stored, got None), $.ScannedCount: value_mismatch (expected 1, got 0) — the item is assigned to some other segment than the one AWS pins it to.
Why: a client that shards a table scan across workers by Segment reads a different partitioning than AWS's; a worker that checkpoints (Segment, LastEvaluatedKey) and resumes, or that asserts "this segment owns these keys", is wrong, and rows move between workers between runs.
Fix: the Segment/TotalSegments membership test in the Scan handler of the dynamodb service crate — an item's segment must be a deterministic function of its partition key, never of its position in the store's enumeration.
Traces: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (same cluster also affects #task#8 and #task#9).

Cause 6 of 7: with TotalSegments=2, one segment returns nothing where AWS returns the two items it owns.
AWS: as Cause 5; the recording has that segment answering 200 with Count 2 / ScannedCount 2 and the two items that hash into it.
Emulator: 200 with $.Count: value_mismatch (expected 2, got 0), $.Items[0] and $.Items[1] missing, $.ScannedCount: value_mismatch (expected 2, got 0).
Why / Fix: as Cause 5 — a worker assigned this segment reads an empty table and reports nothing to merge.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#6.

Cause 7 of 7: the complementary segment of that same two-way split returns the WHOLE table, so items are duplicated across segments.
AWS: as Cause 5 — exactly one segment owns each item, so this segment answers 200 with Count 1 / ScannedCount 1 and only the item it owns.
Emulator: 200 with $.Count: value_mismatch (expected 1, got 3) and $.ScannedCount: value_mismatch (expected 1, got 3): every item of the table comes back, with the wrong item in position 0 ($.Items[0].workflowId.S expected 'wf-beta' got 'wf-alpha'; $.Items[0].id.S expected 'web-002' got 'web-001'; $.Items[0].status.S expected 'processing' got 'completed'; $.Items[0].timestamp.S expected '2024-01-15T11:30:00Z' got '2024-01-15T10:00:00Z') and $.Items[1] / $.Items[2] extra. Taken with Cause 6, every item funnels into one segment: the Segment filter is not applied for that segment and fully suppressive for the other.
Why: a client merging the per-segment results of a parallel Scan gets each row TotalSegments times (duplicated writes/aggregations downstream) and a summed ScannedCount of TotalSegments x table size, while the other workers idle.
Fix: as Cause 5 — the per-segment results must be disjoint AND exhaustive, not merely non-empty.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#7.

Related but NOT covering these: the open issues 20261226T204307Z-dynamodb-parallel-scan-segment-totalsegments-does-not-partition.md and 20261225T043803Z-dynamodb-scan-ignores-partition-key-hash-order-so.md describe the same family of faults and name some of these fixtures in prose, but this run's replay report records all seven clusters with owned_by [] — no open issue carries them as a bound fixture#step replay key, so a fixer replaying those issues never exercises these steps. They all still reproduce at this checkout and are filed here with full fixture#step bindings for every cause.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 11541/11656 steps passed (score_pct 99.0), 27 divergence clusters, all on service dynamodb. Ten clusters carry stub_path "" AND owned_by []; the seven Scan-composition clusters are bundled here.

Cluster index 23 — fixture dynamodb-scan-unfiltered-number-hash-key-returns-stable-order, step task#4, operation Scan, expected 200, actual 200:
  $.Items[0].pk.N: value_mismatch (expected '8', got '150')
  $.Items[1].pk.N: value_mismatch (expected '3', got '2')
  $.Items[2].pk.N: value_mismatch (expected '2', got '3')
  $.Items[3].pk.N: value_mismatch (expected '255', got '8')
  $.Items[4].pk.N: value_mismatch (expected '150', got '99')
  $.Items[9].pk.N: value_mismatch (expected '99', got '255')
  affected_count 2 — also #task#5.

Cluster index 24 — fixture dynamodb-scan-unfiltered-string-hash-key-returns-stable-order, step task#4, operation Scan, expected 200, actual 200:
  $.Items[1].pk.S: value_mismatch (expected 'pluto', got 'earth')
  $.Items[2].pk.S: value_mismatch (expected 'earth', got 'pluto')
  $.Items[3].pk.S: value_mismatch (expected 'mars', got 'mercury')
  $.Items[6].pk.S: value_mismatch (expected 'mercury', got 'mars')
  $.Items[7].pk.S: value_mismatch (expected 'jupiter', got 'saturn')
  $.Items[9].pk.S: value_mismatch (expected 'saturn', got 'jupiter')
  affected_count 2 — also #task#5.

Cluster index 20 — fixture dynamodb-scan-filter-count-paging-and-segments, step task#11, operation Scan, expected 200, actual 200:
  $.Items[0]: missing (expected {'score': {'N': '1'}, 'pk': {'S': 'r3'}, 'state': {'S': 'open'}, 'label': {'S': 'L3'}}, got {'pk': {'S': 'r4'}, 'score': {'N': '3'}, 'state': {'S': 'closed'}, 'label': {'S': 'L4'}})
  $.Items[1]: extra (expected {'score': {'N': '5'}, 'pk': {'S': 'r0'}, 'label': {'S': 'L0'}, 'state': {'S': 'open'}}, got {'score': {'N': '7'}, 'state': {'S': 'closed'}, 'pk': {'S': 'r1'}, 'label': {'S': 'L1'}})

Cluster index 21 — fixture dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not, step task#6, operation Scan, expected 200, actual 200:
  $.Items[0].s.S: value_mismatch (expected 'hi', got 'hello')
  $.Items[0].l.L[0]: extra (expected None, got {'N': '1'})
  $.Items[0].l.L[1]: extra (expected None, got {'S': 'two'})
  $.Items[0].pk.S: value_mismatch (expected 'b', got 'a')
  $.Items[0].n.N: value_mismatch (expected '-3', got '7')
  $.Items[1].s.S: value_mismatch (expected 'hello', got 'hi')
  $.Items[1].l.L[0]: missing (expected {'N': '1'}, got None)
  $.Items[1].l.L[1]: missing (expected {'S': 'two'}, got None)
  $.Items[1].pk.S: value_mismatch (expected 'a', got 'b')
  $.Items[1].n.N: value_mismatch (expected '7', got '-3')
  $.Items[1].ns: missing (expected {'NS': ['1', '2']}, got None)

Cluster index 22 — fixture dynamodb-scan-total-segments-4096-pins-number-partition-keys, step task#6, operation Scan, expected 200, actual 200:
  $.Count: value_mismatch (expected 1, got 0)
  $.Items[0]: missing (expected {'pk': {'N': '300300'}}, got None)
  $.ScannedCount: value_mismatch (expected 1, got 0)
  affected_count 3 — also #task#8 and #task#9.

Cluster index 25 — fixture dynamodb-trajwf-parallel-scan-segment-contract, step task#6, operation Scan, expected 200, actual 200:
  $.Count: value_mismatch (expected 2, got 0)
  $.Items[0]: missing (expected the wf-alpha/web-003 item, got None)
  $.Items[1]: missing (expected the wf-alpha/web-001 item, got None)
  $.ScannedCount: value_mismatch (expected 2, got 0)

Cluster index 26 — fixture dynamodb-trajwf-parallel-scan-segment-contract, step task#7, operation Scan, expected 200, actual 200:
  $.Count: value_mismatch (expected 1, got 3)
  $.Items[0].workflowId.S: value_mismatch (expected 'wf-beta', got 'wf-alpha')
  $.Items[0].id.S: value_mismatch (expected 'web-002', got 'web-001')
  $.Items[0].status.S: value_mismatch (expected 'processing', got 'completed')
  $.Items[0].timestamp.S: value_mismatch (expected '2024-01-15T11:30:00Z', got '2024-01-15T10:00:00Z')
  $.Items[1]: extra (the wf-alpha/web-003 item)
  $.Items[2]: extra (the wf-beta/web-002 item)
  $.ScannedCount: value_mismatch (expected 1, got 3)

Model citation: Scan input Segment -> ScanSegment (@range 0..999999), TotalSegments -> ScanTotalSegments (@range 1..1000000), Limit -> PositiveIntegerObject (@range min 1), FilterExpression -> ConditionExpression, ExclusiveStartKey -> Key; output Items -> ItemList, Count/ScannedCount -> Integer (default 0), LastEvaluatedKey -> Key; Scan is @paginated (inputToken ExclusiveStartKey, outputToken LastEvaluatedKey, items Items, pageSize Limit). Segment documentation: "For a parallel Scan request, Segment identifies an individual segment to be scanned by an application worker... Segment IDs are zero-based... The value of LastEvaluatedKey returned from a parallel Scan request must be used as ExclusiveStartKey with the same segment ID in a subsequent Scan operation... must be greater than or equal to 0, and less than the value provided for TotalSegments." The table names, item ids, timestamps and key values in the recordings are per-run values; the requirement is the property — the enumeration order is a stable function of the partition key, and per-segment results are disjoint, stable across repeats, and their union equals the unsegmented Scan.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout, and replay the simparity-wire-aws-v1 wire corpus. The six fixtures named under Traces reproduce all seven causes: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (also #task#5), dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (also #task#5), dynamodb-scan-filter-count-paging-and-segments#task#11, dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6, dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (also #task#8, #task#9), dynamodb-trajwf-parallel-scan-segment-contract#task#6 and #task#7.
2. Causes 1/2 manually: CreateTable (PAY_PER_REQUEST, HASH key 'pk' of type N), wait ACTIVE, PutItem ten items with distinct numeric keys in a scrambled write order, then Scan with no filter. Assert the returned order is NOT the write order and is the same order AWS records; repeat the Scan and assert the order is identical. Repeat the whole step with a HASH key of type S.
3. Causes 3/4: on a table with a few items, Scan with a FilterExpression and a Limit smaller than the number of survivors; assert the page contains the survivors in the table's scan order (the same order step 2 established), and that paging with LastEvaluatedKey/ExclusiveStartKey walks the remaining survivors without repeats or gaps.
4. Causes 6/7: CreateTable with key schema (workflowId HASH, id RANGE), PAY_PER_REQUEST, wait ACTIVE. PutItem three items: (wf-alpha, web-001, completed), (wf-alpha, web-003, completed), (wf-beta, web-002, processing). Call Scan(TotalSegments=2, Segment=0) and Scan(TotalSegments=2, Segment=1). Assert each of the three items appears in EXACTLY ONE result, Count and ScannedCount sum to 3 across the two segments, neither segment returns all three, and neither returns zero given the recorded 2/1 split. Repeat both scans and assert each segment returns the identical key set.
5. Cause 5: CreateTable with a NUMBER partition key (pk HASH), PutItem an item with pk={'N':'300300'}, Scan with TotalSegments=4096 sweeping Segment over 0..4095. Assert exactly ONE segment answers Count 1 / ScannedCount 1 with that item, all others Count 0, and the owning segment is the same on a repeated sweep.
6. Regression guard: an unsegmented Scan of each table must return every item exactly once with Count/ScannedCount equal to the sum over all segments, and paging a single segment with LastEvaluatedKey/ExclusiveStartKey must stay within that segment.
