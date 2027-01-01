Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority|_never_in_other#14|AssertionError|raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 311fedcd6186988f3967b19a2454ef8277d39615

# s3: the two-round prefix-filter replication scenario never completes inside the check budget, so prefix-routing independence from rule Priority is never graded

> _Note: this issue was identified against the code base at commit `311fedcd6186988f3967b19a2454ef8277d39615`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketReplication

## Description
Cause 1 of 1: a replication scenario that puts two prefix-filtered rules, writes one object per prefix, waits for each to reach ReplicationStatus COMPLETED/REPLICA and then holds a short absence window over the other destination consumes so much of the check budget in its first round that the absence window no longer fits, and the check ends without grading either round. Failing check: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.

AWS: recorded behavior only — the recording has two Enabled rules with disjoint Prefix filters ('east/', 'west/') each copy only their own keys to their own destination bucket, with the source object reaching ReplicationStatus COMPLETED and the replica REPLICA, byte-identical, and with swapping the rules' Priority values changing nothing (https://docs.aws.amazon.com/AmazonS3/latest/userguide/replication-add-config.html). The requirement is that a write becomes replicated, and observably absent from the non-matching destination, inside the window a caller would wait — not any particular latency figure.

Emulator: the first round's copies are only confirmed late enough that 'ctx.time_left()' is down to 45s, and the check raises 'AssertionError: 45s left cannot hold the 10s absence window' — the per-key absence check over the other destination, the second round under swapped priorities, and the final per-destination key listings are all left unreached.

Why: a client cannot establish that prefix-filtered rules route disjointly: by the time one write is confirmed replicated there is no room left to confirm it did NOT also land in the other rule's destination, so a cross-destination leak would go unseen.

Fix: the s3 replication engine behind PutBucketReplication (how quickly a matching write is copied and its ReplicationStatus transitions to COMPLETED on the source and REPLICA in the destination), so a two-round prefix/priority scenario completes inside the suite's per-check budget.

Traces: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.

## Evidence
Expected: for each round (priorities 1/2 then 2/1), PutObject under 'east/' and 'west/' each reaches ReplicationStatus COMPLETED on the source, appears as a REPLICA with identical bytes in the destination its prefix rule names, and stays absent from the other destination for an absence window of 3x the measured copy latency; at the end east holds exactly ['east/first.txt','east/second.txt'] and west exactly ['west/first.txt','west/second.txt'].
Actual: 'AssertionError: 45s left cannot hold the 10s absence window' raised in the first round — the replication confirmations consumed the budget, so neither the cross-destination absence nor the priority-swap round was graded. (The 45s/10s figures are this run's clock; the defect is that the scenario cannot complete, not those numbers.)

## Steps to Reproduce
1. Create three versioned buckets (source, east, west) and a replication role.
2. PutBucketReplication on the source with two Enabled rules, Filter.Prefix 'east/' -> east bucket (Priority 1) and 'west/' -> west bucket (Priority 2).
3. PutObject 'east/first.txt' and 'west/first.txt'; poll HeadObject for ReplicationStatus COMPLETED on the source and for the replica in its destination; then hold a short absence window over the other destination.
4. Repeat with the Priority values swapped.
Observed: step 3's confirmations leave too little of the check budget for the absence window, so the check aborts before grading either round.

## Resolution

The one cause is DECLINED as a per-run wall clock: no response value the check reads differs
from the recording, and no member of the model governs how many seconds the sequence takes.
Every copy a configuration calls for is made BY the write that records the version
(`state::ComAmazonawsS3Amazons3State::replicate_write`, called from `ops::put_object`), so both
replicas are readable at their own destination on the first look and neither is ever at the
other's; the only wall clock this emulator owes in the whole trajectory is the sub-second span
a settling `ReplicationStatus` has (`state::object::REPLICATION_SETTLES_AFTER`, 500 ms), which
is the transient `PENDING` that `s3#ReplicationStatus` models and which the crate keeps
non-zero and sub-second. The check's guard compares its REMAINING budget against a window of
its own, and the client pays one 2 s poll interval per transition it starts because its first
look lands inside that span — exactly as it would against AWS, where the copy takes seconds.
Deleting the span was measured (in the earlier report of the same check,
`20261213T135053Z-s3-the-two-rule-replication-prefix-routing-check.md`) to move the check from
"45s left" to "49s left" and still raise, so no change under `services/` satisfies the guard,
and it would delete the transient state the model publishes.

What the contract itself owes is pinned, and this report adds the leg it names — the absence at
the destination a key's rule does NOT name, held as a CONDITION rather than as a span:
`services/service-com-amazonaws-s3-amazons3/tests/all/replication_stray_copy_absence.rs` writes
keys under each of two disjoint prefixes, a deeper key under one of them and a key under
neither, and asserts at every look taken while the source version is still settling, at the
look that first reports the settled outcome and after it, that the other rule's destination
holds nothing for that key, that the covering rule's destination holds the byte-identical
replica already on the FIRST read after the write, and that those reads change nothing (one
version at the destination, the settled status still reported). The routing, the priority
read-back and the fan-out stay pinned by `replication_prefix_routing`, `replication_fan_out`,
`replication_rule_priorities` and
`core/router/tests/all/s3_replication_prefix_rules_route_each_object_by_its_filter.rs`.
