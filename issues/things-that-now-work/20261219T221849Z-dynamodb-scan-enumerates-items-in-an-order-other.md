Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order
Issue-Step: task#4
Issue-Severity: HIGH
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
Issue-Related: 20261219T221849Z-dynamodb-scan-under-reports-consumedcapacity-for-table-and.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# dynamodb: Scan enumerates items in an order other than AWS's, changing which rows a page contains (4 causes)

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: all four causes are DECLINED — the sixth re-file of the same ask on the same
> fixtures, after `20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md`,
> `20261204T135837Z-dynamodb-scan-serves-items-in-the-wrong-order.md`,
> `20261120T225636Z-dynamodb-scan-partition-ordering-and-parallel-scan-segment.md`,
> `20261119T004805Z-dynamodb-parallel-scan-ignores-segment-totalsegments-partitioning-so.md` and
> `20261115T115757Z-dynamodb-scan-parallel-scan-segments-and-index-consumedcapacity.md`. Every one of
> the four asks for the POSITION a given partition key takes in the walk: cause 1 and cause 2 read it
> as the sequence of an unfiltered page, cause 3 as which of two surviving rows is `Items[0]`, and
> cause 4 as which rows a `Limit`-cut page holds. That placement is the output of the service's own
> internal hash function over the partition key — published nowhere, and derivable from neither the
> request, the model (`Scan` -> `ScanOutput$Items : ItemList`, no ordering trait) nor the stored
> state — so the recorded sequence can be served only by fitting the recording, which is no rule a
> client can hold the service to. This change searched for it once more rather than asserting it
> cannot be found: 576 candidate placements — nine hash families (md5, sha1, sha256, sha512, crc32,
> an fnv word hash, a java-style word hash, murmur3 and siphash) over eight serializations of a key
> value and four orderings of the resulting digest, each read both ascending and descending — were
> scored against the relative positions these fixtures pin (eight of the ten string keys and six of
> the ten number keys), and not one reproduced the pinned order of either, matching the 456 and 1380
> candidates the two previous resolutions report. What a client CAN hold the walk to is implemented
> and unchanged (`src/ops/scan.rs`: the key-space walk ordered by `partition_hash`, with
> `Segmentation::owns` dividing that space into one contiguous block per segment, applied to the
> scanned set BEFORE `Limit`, the filter and the projection) and is pinned by
> `tests/all/scan_unfiltered_walk_order.rs`, `tests/all/scan_parallel_paging_contract.rs`,
> `tests/all/scan_segment_partitions.rs`, `tests/all/scan_key_space_walk.rs` and
> `tests/all/scan_segment_key_types_and_fan_out.rs`. The dimension THIS re-file adds — causes 3 and
> 4, the walk read through a `FilterExpression` and cut by a `Limit` — is now read by
> `tests/all/scan_filtered_walk_order_and_limit.rs`: over nine filter forms and four page sizes it
> pins that a filter removes rows and reorders none (a filtered scan answers the table's own
> unfiltered walk restricted to the rows the filter keeps), that a `Limit` bounds what a page
> EVALUATES and not what it answers (a page evaluates at most that many rows, answers at most the
> ones of them the filter kept, and still reports where it stopped, so a page that answered none of
> what it read hands the client a token to page on), and that paging a filtered scan carries along
> that same restricted order while the pages together evaluate every row exactly once. The
> `ConsumedCapacity` figure cause 4 also names is the separate capacity issue this one links. A later
> sweep that re-files these Scan steps should read this paragraph and close the re-file instead of
> re-deriving the placement._

## Operation
Scan

## Description
Four net-new wire causes with one root cause: the order in which Scan walks a table's items is not the order AWS walks it in. AWS returns items in storage order — ascending order of the internal hash of the partition key, which is neither the key's lexical nor its numeric order — and the emulator returns them in an order derived from the key value itself. On an unfiltered Scan this shows up as a permuted Items list; on a Limit-ed Scan it changes WHICH rows land on the page. There are 4 causes to close.

Shared AWS reference: recorded behavior only — Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810) models Scan output as Items : ItemList with Count/ScannedCount (Integer, default 0) and LastEvaluatedKey : Key, and states no ordering, but the recordings pin a specific, repeatable sequence for each staged table, and AWS's Scan contract is that a page is the next contiguous run of that same storage order (with LastEvaluatedKey/ExclusiveStartKey resuming it).

Shared why: every client that pages a Scan with Limit/ExclusiveStartKey, or that asserts on a scan snapshot, depends on this order. Because the emulator's order differs, a Limit-ed page returns rows AWS would have put on a LATER page (cause 4), so a paging sweep sees rows in a different sequence, de-duplication and resume-token logic exercised against the emulator is never exercised against AWS's real ordering, and a fixed-order assertion fails even though the full table content is identical.

Shared fix: the item enumeration order of a table in the service's state (the key ordering the Scan handler iterates), not the filter evaluation or the projection — the filtering itself is correct in every cause, only the sequence is not.

Related, but not covering these: 20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md names the same enumeration-order fault; the replay reports all four clusters below as unowned, so they are filed here.

Cause 1 of 4: an unfiltered Scan over NUMBER partition keys returns the rows in a different sequence.
  AWS: Items[0..] for the staged 10-key table run pk.N = 8, 3, 2, 255, 150, ... , 99.
  Emulator: 150, 2, 3, 8, 99, ... , 255 — i.e. the rows sorted by the numeric value of pk, not by its stored hash order.
  Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (cluster also covers #task#5).

Cause 2 of 4: the same for STRING partition keys.
  AWS: Items[1..] run pk.S = pluto, earth, mars, ... , mercury, jupiter, saturn.
  Emulator: earth, pluto, mercury, ... , mars, saturn, jupiter — a different permutation of the same 10 rows.
  Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (cluster also covers #task#5).

Cause 3 of 4: a filtered Scan returns the two matching items in the opposite order.
  AWS: Items[0] is the pk='b' row (s='hi', n='-3') and Items[1] the pk='a' row (s='hello', n='7', with its l and ns attributes).
  Emulator: the same two rows with the slots swapped, so every leaf under Items[0]/Items[1] is reported mismatched and the second row's ns member reads as missing at the index AWS put it.
  Traces: dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6.

Cause 4 of 4: a filtered, Limit-ed Scan page contains different rows, not merely the same rows reordered.
  AWS: the page holds the r3 and r0 rows.
  Emulator: the page holds r4 and r1 — rows AWS puts further along the same scan.
  (The ConsumedCapacity 1.0 vs 0.5 reported in the same cluster is the separate capacity under-count filed as "dynamodb: Scan under-reports ConsumedCapacity for table and index reads".)
  Traces: dynamodb-scan-filter-count-paging-and-segments#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. All four clusters are Scan, HTTP 200 vs 200.

Cause 1 (dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4, cluster size 2):
  $.Items[0].pk.N: expected '8', got '150'
  $.Items[1].pk.N: expected '3', got '2'
  $.Items[2].pk.N: expected '2', got '3'
  $.Items[3].pk.N: expected '255', got '8'
  $.Items[4].pk.N: expected '150', got '99'
  $.Items[9].pk.N: expected '99', got '255'

Cause 2 (dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4, cluster size 2):
  $.Items[1].pk.S: expected 'pluto', got 'earth'
  $.Items[2].pk.S: expected 'earth', got 'pluto'
  $.Items[3].pk.S: expected 'mars', got 'mercury'
  $.Items[6].pk.S: expected 'mercury', got 'mars'
  $.Items[7].pk.S: expected 'jupiter', got 'saturn'
  $.Items[9].pk.S: expected 'saturn', got 'jupiter'

Cause 3 (dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6):
  $.Items[0].pk.S: expected 'b', got 'a'; $.Items[0].s.S: expected 'hi', got 'hello'; $.Items[0].n.N: expected '-3', got '7'; $.Items[0].l.L[0]/[1]: extra
  $.Items[1].pk.S: expected 'a', got 'b'; $.Items[1].s.S: expected 'hello', got 'hi'; $.Items[1].l.L[0]/[1]: missing; $.Items[1].ns: missing (expected {'NS': ['1','2']})

Cause 4 (dynamodb-scan-filter-count-paging-and-segments#task#11):
  $.Items[0]: missing (expected {'pk': {'S': 'r3'}, 'score': {'N': '1'}, 'state': {'S': 'open'}, 'label': {'S': 'L3'}}, got the r4 row)
  $.Items[1]: extra (expected the r0 row, got the r1 row)
  $.ConsumedCapacity.CapacityUnits: expected 1.0, got 0.5 (separate capacity cause, filed separately)

Model evidence: smithy_query operation Scan -> output Items : ItemList, Count : Integer (default 0), ScannedCount : Integer (default 0), LastEvaluatedKey : Key; paginated {inputToken ExclusiveStartKey, outputToken LastEvaluatedKey, items Items, pageSize Limit}. The model states no ordering, so the recorded sequence is the requirement.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters keyed service=dynamodb|Scan|status=200->200 whose detail names $.Items[*].pk.
3. Representative: fixture dynamodb-scan-unfiltered-number-hash-key-returns-stable-order, step task#4 — create the table with a single NUMBER partition key, put the fixture's 10 items, Scan with no filter and compare the Items sequence (not the set) against the recording.
4. Repeat for dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (STRING keys), dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6 (two-row filtered scan, slots swapped), and dynamodb-scan-filter-count-paging-and-segments#task#11 (filtered Scan with Limit — the page must hold r3 and r0).
5. Verify the fix by replaying all four and confirming both the sequence AND, for step 4's last fixture, the page membership match.
