Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority|_never_in_other#14|AssertionError|raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: deeb0857dcc345907db5cf43876809bec3dd7baa

# s3: cross-bucket replication is so slow that the prefix-filter routing check cannot hold its absence window — the per-rule destination confinement is never graded

> _Note: this issue was identified against the code base at commit `deeb0857dcc345907db5cf43876809bec3dd7baa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketReplication

## Description
Cause 1 of 1: with two enabled replication rules whose prefix filters select disjoint keys, the positive leg (each key completing replication into the destination its own filter names) consumes so much of the check's wall-clock that only 45 s remain, which cannot hold the 10 s absence window the check needs to prove each key was NOT also copied to the other rule's destination. The check therefore aborts without grading the confinement. Failing check id: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.

AWS: recorded behavior only for the wall-clock. For the behaviour itself, AWS documents that each PutBucketReplication rule with a Filter.Prefix replicates only objects matching that prefix to its own Destination.Bucket; the source object's ReplicationStatus goes COMPLETED, the copy in the destination reads back as REPLICA and is byte-identical, and a key selected by one rule is never copied to the other rule's destination regardless of the rules' Priority values. In the recording both copies complete quickly enough that the check's absence window — three times the latency it just measured on the same rules, floored at 10 s — fits in the remaining budget.

Emulator: replication does complete (the positive leg passes: ReplicationStatus COMPLETED on the source, REPLICA and identical bytes in the destination), but it takes long enough that the check reaches its absence window with 45 s of budget left and raises "45s left cannot hold the 10s absence window" (it reserves 45 s for verified teardown). The negative space — no stray copy in the other rule's destination, under either Priority ordering — is therefore never observed.

Why: a client replicating two prefixes to two destinations sees each object eventually arrive, but the latency is far outside what AWS delivers, so anything built on replication timing (a consumer polling the destination, a test asserting a key is confined to one destination, a pipeline sized on replication lag) behaves differently here than on AWS, and the cross-destination confinement guarantee is unverifiable in practice.

Fix: the replication engine behind PutBucketReplication in the S3 service's state — a matching object's copy into its rule's destination (and the source/destination ReplicationStatus transitions) must be performed on the latency AWS performs it on, rather than consuming the whole budget of a caller that waits for it.

Traces: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.

## Evidence
Check s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority, verdict mismatch:

  File "check_s3_replication_prefix_rules_route_each_object_by_its_filter_whatever_the_priority.py", line 203, in _never_in_other
  raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
  AssertionError: 45s left cannot hold the 10s absence window

Expected (AWS): after PutBucketReplication installs rules "east-feed" (Filter.Prefix east/) and "west-feed" (Filter.Prefix west/) pointing at two different destination buckets, a key under each prefix completes replication (source ReplicationStatus COMPLETED, destination copy ReplicationStatus REPLICA with identical bytes) fast enough that the caller can then hold an absence window of 3x that measured latency (at least 10 s) and see the key never appear in the other rule's destination, with the same outcome when the two rules' Priority values are swapped.
Actual (emulator): the replication completes but consumes the caller's budget — only 45 s remain when the absence window begins, so the confinement leg aborts and no statement about cross-destination strays (or about Priority being irrelevant) is produced.

## Steps to Reproduce
1. Create a versioned source bucket and two versioned destination buckets, plus an IAM role S3 replication can assume.
2. PutBucketReplication on the source with two enabled rules: ID "east-feed", Filter.Prefix "east/", Destination the first bucket; ID "west-feed", Filter.Prefix "west/", Destination the second — each with DeleteMarkerReplication Disabled and distinct Priority values.
3. PutObject one key under east/ and one under west/.
4. Poll HeadObject on the source until ReplicationStatus is COMPLETED and on each destination until the copy appears; measure the elapsed time.
5. Hold an absence window of max(10 s, 3x that latency), sampling both destinations, asserting neither key appears in the other rule's destination; then swap the two Priority values and repeat.
6. Observe step 4 consumes the caller's time budget so step 5 cannot run.
7. Equivalently: replay behavioral check s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.
