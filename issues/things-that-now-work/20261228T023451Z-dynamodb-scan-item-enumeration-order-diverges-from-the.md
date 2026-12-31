Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order dynamodb-scan-unfiltered-string-hash-key-returns-stable-order dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not dynamodb-scan-filter-count-paging-and-segments
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].l.L[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].n.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].ns
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].s.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*]
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4ad7a969d9285f934df58be0d4fb1ba64567b4ab

# dynamodb Scan item enumeration order diverges from the recorded partition-key order (4 causes)

> _Note: this issue was identified against the code base at commit `4ad7a969d9285f934df58be0d4fb1ba64567b4ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: all four causes are DECLINED, and the one place the rule behind them was still
> broken is FIXED. The shared fault this report names — "the emulator enumerates a table's items
> for Scan in the order the items were written (store/insertion order)" — is not what this
> checkout does: `src/ops/scan.rs` places every row by `crate::state::partition_hash` and walks
> the key space in `(hash, position)` order BEFORE the segment filter, the `ExclusiveStartKey`
> cut, the `Limit` and the `FilterExpression`, which `tests/all/scan_unfiltered_walk_order.rs`,
> `tests/all/scan_filtered_walk_order_and_limit.rs`, `tests/all/scan_parallel_paging_contract.rs`,
> `tests/all/scan_key_space_walk.rs` and `tests/all/scan_segment_partitions.rs` pin. What the four
> causes still ask for is WHICH POSITION a given partition key takes in that walk (causes 1 and 2
> as a sequence, cause 3 as which survivor is `Items[0]`, cause 4 as which rows a `Limit`-cut page
> holds), and that placement is the output of the service's own internal hash function over the
> partition key: published nowhere, stated by no trait of `Scan` -> `ScanOutput$Items : ItemList`,
> and derivable from neither the request nor the stored state, so the recorded sequence can be
> served only by fitting the recording. This is the seventh re-file of the same ask on the same
> four fixtures; the previous resolutions
> (`20261219T221849Z-dynamodb-scan-enumerates-items-in-an-order-other.md`,
> `20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md`,
> `20261204T135837Z-dynamodb-scan-serves-items-in-the-wrong-order.md`) record 576, 456 and 1380
> candidate placements — hash families over serializations of a key value and orderings of the
> digest, read in both directions — scored against the handful of positions these fixtures pin,
> with none reproducing either, so the placement was not re-derived here._
>
> _What this change DID fix is the other sweeping read of the same key space: a PartiQL `SELECT`
> whose `WHERE` pins no partition key of its source is a full scan of that source, yet
> `src/ops/execute_statement.rs` enumerated the store's own ASCENDING key order for it — the very
> kind of order the walk is not — so one table answered two different orders depending on whether
> a client read it with `Scan` or with a statement, and a paged statement cut its pages on that
> other order. It now places its rows by the same `(partition_hash, position in the source)` walk
> before the page is cut, which leaves a keyed statement (one partition) and an index's own
> entry order untouched, and `tests/all/partiql_select_reads_the_key_space_walk.rs` reads it over
> four sources, three clause forms and four page sizes._

## Operation
Scan

## Description
THIS BUNDLE CONTAINS 4 CAUSES (4 wire divergence clusters of service dynamodb that share one root fault). All 4 must be closed before this issue is submitted. None is stub-blocked and none is reported OWNED by an open issue in this run's replay report (each carries stub_path "" and owned_by []).

Shared fault: the emulator enumerates a table's items for Scan in the order the items were written (store/insertion order) rather than in the order AWS serves them, which the corpus records as a deterministic function of the item's partition key (the internal hash order), stable across repeated Scans of the same table. Every step below answers HTTP 200 with the right item COUNT; the divergence is in which position each item occupies in $.Items and, where a Limit/page boundary or a filter is in play, in which items the page contains at all.

Cause 1 of 4: an unfiltered Scan of a NUMBER partition-key table serves the rows in a different order.
AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json) models Scan output Items -> ItemList, Count/ScannedCount -> Integer, LastEvaluatedKey -> Key, and Scan is @paginated (inputToken ExclusiveStartKey, outputToken LastEvaluatedKey, items Items, pageSize Limit); the model states nothing about Scan item order, so the ordering requirement here is recorded behavior only. The recording shows a fixed, repeatable sequence of items for a given table that is a function of the partition-key VALUE, not of write order: two consecutive Scans of the same table return the identical sequence, and the sequence is not the sequence the items were PutItem'd in.
Emulator: the same Scan answers 200 but with the items permuted: $.Items[0].pk.N value_mismatch (expected '8', got '150'), $.Items[1].pk.N (expected '3', got '2'), $.Items[2].pk.N (expected '2', got '3'), $.Items[3].pk.N (expected '255', got '8'), $.Items[4].pk.N (expected '150', got '99'), $.Items[9].pk.N (expected '99', got '255'). The emulator's sequence is the insertion sequence. The specific key values are this recording's data filling the template; the requirement is the ordering property.
Why: a client that pages a Scan, checkpoints LastEvaluatedKey and resumes, or that compares two Scans of the same table, sees a row sequence that is a property of how the emulator happened to store the rows. Any consumer that asserts on positional content, or that dedupes/merges by assuming a stable AWS order, reads different rows than against AWS.
Fix: the table item-enumeration the Scan handler walks in the dynamodb service crate — items must be enumerated in the partition-key-derived order AWS serves, computed from the key value, not yielded in store/insertion order.
Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (representative; the same cluster also affects #task#5).

Cause 2 of 4: the same divergence for a STRING partition key, so the fault is not number-key-specific.
AWS: as Cause 1 (recorded behavior only). The recording serves the string-keyed rows in a fixed partition-key-derived sequence.
Emulator: 200 with $.Items[1].pk.S value_mismatch (expected 'pluto', got 'earth'), $.Items[2].pk.S (expected 'earth', got 'pluto'), $.Items[3].pk.S (expected 'mars', got 'mercury'), $.Items[6].pk.S (expected 'mercury', got 'mars'), $.Items[7].pk.S (expected 'jupiter', got 'saturn'), $.Items[9].pk.S (expected 'saturn', got 'jupiter') — again the insertion sequence.
Why / Fix: as Cause 1; the ordering must be derived from the key value for every key TYPE, so a fix that special-cases numeric keys does not close this.
Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (same cluster also affects #task#5).

Cause 3 of 4: a filtered Scan returns the surviving items in the wrong order, so positional reads see the wrong row.
AWS: as Cause 1. FilterExpression is applied after the read and does not change the relative order of the items that survive it, so the filtered result is the unfiltered sequence with non-matching rows removed.
Emulator: 200 with the two surviving rows transposed: $.Items[0].pk.S (expected 'b', got 'a'), $.Items[0].s.S (expected 'hi', got 'hello'), $.Items[0].n.N (expected '-3', got '7'), $.Items[0].l.L[0] / $.Items[0].l.L[1] extra, and the mirror-image mismatches at $.Items[1] plus $.Items[1].ns missing (expected {'NS': ['1','2']}). No attribute VALUE is wrong — the whole item at index 0 is the item AWS puts at index 1.
Why: a client reading Items[0] of a filtered Scan (the common "first match" pattern) gets a different item than AWS returns.
Fix: as Cause 1 — the filter must be applied over the key-ordered enumeration, preserving that order in the answered Items.
Traces: dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6.

Cause 4 of 4: because the enumeration order is wrong, a Limit/paged Scan's page CONTAINS the wrong rows, not merely rows in the wrong order.
AWS: as Cause 1, plus the @paginated contract: a page is the next slice of the ordered enumeration, so the rows a page carries are determined by that order. The recording's page carries the two rows AWS's order places in that slice.
Emulator: 200 with $.Items[0] missing (expected the row AWS places first in the page, got a different row of the same table) and $.Items[1] extra (expected the row AWS places second, got another row) — the page is a slice of the insertion-order enumeration instead, so it is populated with rows AWS puts on a different page (the recorded page's rows and the emulator's page's rows are disjoint).
Why: a client that pages a Scan to completion may still see every row eventually, but any per-page assertion, any per-page parallel dispatch, and any resume from a recorded LastEvaluatedKey lands on different rows than AWS. Combined with a filter the effect is visible as rows that should not be on this page appearing on it.
Fix: as Cause 1 — page boundaries (Limit / ExclusiveStartKey / LastEvaluatedKey) must be cut on the key-ordered enumeration. NOTE: this fixture also exercises Segment/TotalSegments; the segment-membership half of it is filed separately in this run as the parallel-Scan bundle (dynamodb parallel Scan segment membership is not derived from the partition key), so fixing only the segment filter will not close this cause and vice versa.
Traces: dynamodb-scan-filter-count-paging-and-segments#task#11.

Related but NOT covering these: several resolved issues describe Scan ordering (e.g. 20261219T221849Z-dynamodb-scan-enumerates-items-in-an-order-other.md, 20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md, 20261204T135837Z-dynamodb-scan-serves-items-in-the-wrong-order.md). They are in the RESOLVED folder, so they cover nothing: all four clusters reproduce at this checkout and the replay report records them with owned_by []. No OPEN issue carries any of these fixture#step keys.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 11427/11606 steps passed (score 98.5%), 28 divergence clusters, all on service dynamodb. Seven clusters carry stub_path "" AND owned_by [] — the four bundled here and the three in the parallel-Scan bundle.

Cluster index 24 — fixture dynamodb-scan-unfiltered-number-hash-key-returns-stable-order, step task#4, operation Scan, expected HTTP 200, actual HTTP 200, affected_count 2 (also #task#5):
  $.Items[0].pk.N: value_mismatch (expected '8', got '150')
  $.Items[1].pk.N: value_mismatch (expected '3', got '2')
  $.Items[2].pk.N: value_mismatch (expected '2', got '3')
  $.Items[3].pk.N: value_mismatch (expected '255', got '8')
  $.Items[4].pk.N: value_mismatch (expected '150', got '99')
  $.Items[9].pk.N: value_mismatch (expected '99', got '255')

Cluster index 25 — fixture dynamodb-scan-unfiltered-string-hash-key-returns-stable-order, step task#4, Scan, 200 -> 200, affected_count 2 (also #task#5):
  $.Items[1].pk.S: value_mismatch (expected 'pluto', got 'earth')
  $.Items[2].pk.S: value_mismatch (expected 'earth', got 'pluto')
  $.Items[3].pk.S: value_mismatch (expected 'mars', got 'mercury')
  $.Items[6].pk.S: value_mismatch (expected 'mercury', got 'mars')
  $.Items[7].pk.S: value_mismatch (expected 'jupiter', got 'saturn')
  $.Items[9].pk.S: value_mismatch (expected 'saturn', got 'jupiter')

Cluster index 22 — fixture dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not, step task#6, Scan, 200 -> 200:
  $.Items[0].s.S: value_mismatch (expected 'hi', got 'hello'); $.Items[0].pk.S (expected 'b', got 'a'); $.Items[0].n.N (expected '-3', got '7'); $.Items[0].l.L[0] extra ({'N':'1'}); $.Items[0].l.L[1] extra ({'S':'two'})
  $.Items[1].s.S: value_mismatch (expected 'hello', got 'hi'); $.Items[1].pk.S (expected 'a', got 'b'); $.Items[1].n.N (expected '7', got '-3'); $.Items[1].l.L[0] missing; $.Items[1].l.L[1] missing; $.Items[1].ns missing (expected {'NS': ['1','2']})

Cluster index 21 — fixture dynamodb-scan-filter-count-paging-and-segments, step task#11, Scan, 200 -> 200:
  $.Items[0]: missing (expected {'score': {'N': '1'}, 'pk': {'S': 'r3'}, 'state': {'S': 'open'}, 'label': {'S': 'L3'}}, got {'pk': {'S': 'r4'}, 'state': {'S': 'closed'}, 'label': {'S': 'L4'}, 'score': {'N': '3'}})
  $.Items[1]: extra (expected {'score': {'N': '5'}, 'pk': {'S': 'r0'}, 'label': {'S': 'L0'}, 'state': {'S': 'open'}}, got {'state': {'S': 'closed'}, 'pk': {'S': 'r1'}, 'label': {'S': 'L1'}, 'score': {'N': '7'}})

Model citation: Scan output Items -> ItemList, Count -> Integer (default 0), ScannedCount -> Integer (default 0), LastEvaluatedKey -> Key; @paginated {inputToken: ExclusiveStartKey, outputToken: LastEvaluatedKey, items: Items, pageSize: Limit}; input Limit -> PositiveIntegerObject @range(min 1). The model is silent on item order, so the ordering contract is taken from the recorded responses. The key values, labels and table names above are per-run data; the requirement is that the enumeration order is a stable function of the partition key and that pages are slices of it.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus. The four causes reproduce at: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (and #task#5), dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (and #task#5), dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6, dynamodb-scan-filter-count-paging-and-segments#task#11.
2. Causes 1/2 manually: CreateTable with a single HASH key (one table with pk type N, one with pk type S), wait ACTIVE, then PutItem ten items in an order deliberately different from the expected answer order (for the N table include 2, 3, 8, 99, 150, 255; for the S table include earth, mars, mercury, jupiter, saturn, pluto). Call Scan with no filter twice. Assert: both Scans return the identical sequence, that sequence is NOT the PutItem sequence, and it matches the sequence recorded in the fixture for the same key set.
3. Cause 3: on the S table, Scan with a FilterExpression that keeps exactly two items. Assert the two survivors appear in the same relative order as in the unfiltered Scan (i.e. Items[0] is whichever of them the unfiltered Scan listed first).
4. Cause 4: on a table of five rows (r0..r4) with a filter and Limit=2, Scan the page. Assert the page contains the two rows the key-ordered enumeration places in that slice and not two other rows of the table; then page with the returned LastEvaluatedKey and assert the union of the pages is every matching row exactly once.
5. Regression guard: Count and ScannedCount must be unchanged by the fix (they already match), and paging a Scan to completion must still return each item exactly once.
