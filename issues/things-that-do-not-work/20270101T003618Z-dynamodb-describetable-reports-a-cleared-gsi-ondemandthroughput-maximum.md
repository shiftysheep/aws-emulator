Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|DescribeTable|2xx->2xx|$.Table.GlobalSecondaryIndexes[*].OnDemandThroughput.MaxReadRequestUnits
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 0f196ff4e6c4f60cf70107928246bbb192aaec01

# DynamoDB DescribeTable reports a cleared GSI OnDemandThroughput maximum as -1 instead of omitting it

> _Note: this issue was identified against the code base at commit `0f196ff4e6c4f60cf70107928246bbb192aaec01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTable

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before submitting.

Cause 1 of 1: after a global secondary index's OnDemandThroughput maximum is cleared, DescribeTable still reports the clearing sentinel as a live value.
AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): OnDemandThroughput.MaxReadRequestUnits targets LongObject and is documented 'To specify a maximum OnDemandThroughput on your table, set the value of MaxReadRequestUnits as greater than or equal to 1. To remove the maximum OnDemandThroughput that is currently set on your table, set the value of MaxReadRequestUnits to -1.' So -1 is a REQUEST-side command meaning 'remove the maximum', not a state. Recorded behavior: once the maximum has been removed, DescribeTable's Table.GlobalSecondaryIndexes[*].OnDemandThroughput carries no MaxReadRequestUnits member at all (the member is absent from the awsJson1_0 body), because there is no maximum to report.
Emulator: DescribeTable answers 200 with Table.GlobalSecondaryIndexes[0].OnDemandThroughput.MaxReadRequestUnits = -1 where the recording has the member absent — the emulator stores the sentinel verbatim as the index's current ceiling and echoes it back on every describe.
Why: -1 is not a capacity. A client reading the member gets a value that cannot be interpreted as a read-unit ceiling, and code that tests for presence ('is a maximum set on this index?') concludes a maximum IS set and may refuse to raise throughput, display a negative ceiling, or round-trip -1 back into UpdateTable. Deserializers that range-check the member see a negative long.
Fix: the dynamodb service's table/index state for on-demand throughput and the DescribeTable serializer — applying MaxReadRequestUnits = -1 must CLEAR the stored maximum (leave it unset) rather than store -1, and the serializer must omit the member when no maximum is set. Same rule applies to MaxWriteRequestUnits, which carries the identical sentinel.
Traces: dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared#task#6 and #task#7. No stub blocks this operation and no open issue carries this replay key; the closest open issue, 20261209T164212Z-dynamodb-describe-responses-omit-modeled-members-and-misreport.md, owns the DescribeTableReplicaAutoScaling omissions and not this cluster.

## Evidence
Wire corpus replay (trace_set_id simparity-wire-aws-v1) against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 1065 fixtures replayed, 11524/11656 steps passed (98.9%), 25 divergence clusters. This cluster reports stub_path "" and owned_by [].

fixture dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared, step task#6, operation DescribeTable, verdict mismatch, expected_status 200 / actual_status 200:
  $.Table.GlobalSecondaryIndexes[0].OnDemandThroughput.MaxReadRequestUnits: unexpected_present (expected None, got -1)
  affected_count 2: dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared#task#6, dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared#task#7.

The status, the error-free response and every other member of the table description match; only the cleared maximum is reported where the recording reports nothing. Model evidence: OnDemandThroughput = structure {MaxReadRequestUnits: LongObject, MaxWriteRequestUnits: LongObject}, both documented with -1 as the 'remove the maximum' command value.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the wire corpus simparity-wire-aws-v1 and read the dynamodb clusters.
1. CreateTable(TableName=<t>, BillingMode='PAY_PER_REQUEST', KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S},{gsik,S}]) with a GlobalSecondaryIndex that carries OnDemandThroughput={'MaxReadRequestUnits': <n>} (n >= 1); wait for ACTIVE.
2. DescribeTable and confirm the index reports that maximum (passes today).
3. UpdateTable setting the index's OnDemandThroughput.MaxReadRequestUnits to -1 to remove the maximum; wait for the index to settle.
4. DescribeTable again: Table.GlobalSecondaryIndexes[0].OnDemandThroughput must NOT contain a MaxReadRequestUnits member. Observe the emulator returning MaxReadRequestUnits = -1.
5. Repeat with MaxWriteRequestUnits to confirm the same sentinel handling.
6. Re-replay dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared steps task#6 and task#7; both must pass before closing.
