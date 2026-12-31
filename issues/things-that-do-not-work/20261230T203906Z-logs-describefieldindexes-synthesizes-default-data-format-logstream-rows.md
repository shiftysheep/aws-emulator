Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.describe-field-indexes-nonexistent-log-group-fails
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.describe-field-indexes-nonexistent-log-group-fails|run#6|AssertionError|assert ok["fieldIndexes"] == [], (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 86cc4538c82c9b5571d655be9a249b369297ed2e

# logs DescribeFieldIndexes synthesizes DEFAULT @data_format/@logStream rows for a log group with no index policy

> _Note: this issue was identified against the code base at commit `86cc4538c82c9b5571d655be9a249b369297ed2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFieldIndexes

## Description
Cause 1 of 1: DescribeFieldIndexes on an existing log group that has no field-index policy answers 200 with two fabricated FieldIndex entries instead of an empty fieldIndexes list. (The open issue 20261230T161616Z-logs-describefieldindexes-returns-synthetic-default-field-indexes-aws.md describes the same emulator behavior from the WIRE corpus; it does not carry this behavioral check's replay key, so this check is filed here and the two should be closed together.)

AWS: DescribeFieldIndexes reports the log-event fields that at least one index policy applying to the queried log group declares as an index. Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328): DescribeFieldIndexes input logGroupIdentifiers (@required, list @length 1..100), indexCategories (list @length 0..4), nextToken; output fieldIndexes: FieldIndexes (list of FieldIndex{fieldIndexName, type, indexCategory, lastScanTime, firstEventTime, lastEventTime}), nextToken; modeled errors InvalidParameterException, LimitExceededException, OperationAbortedException, ResourceNotFoundException (400), ServiceUnavailableException (500). The IndexCategory docs mention @logStream and @data_format as examples of DEFAULT fields, but recorded behavior only: for a log group with no index policy AWS returns fieldIndexes == [] — it does not enumerate its internally indexed fields as FieldIndex entries. A log group that was never created is refused with ResourceNotFoundException and message "Log group cannot be found." (fixed text, no variable parts); the emulator was never asked that call because the positive control failed first, so this issue asserts only the empty-list behavior.

Emulator: for a freshly created log group with no index policy it returns HTTP 200 and fieldIndexes = [{'fieldIndexName': '@data_format', 'type': 'FIELD_INDEX', 'indexCategory': 'DEFAULT'}, {'fieldIndexName': '@logStream', 'type': 'FIELD_INDEX', 'indexCategory': 'DEFAULT'}]. Both rows carry no lastScanTime/firstEventTime/lastEventTime, i.e. the handler authors them rather than deriving them from an index policy or from ingested events. The field-index names, the FIELD_INDEX type and the DEFAULT category are the invariant part of the divergence; the request id and timestamps in the recorded response are per-run values and are not part of the requirement.

Why: a client cannot distinguish a log group with no field-index policy from one with two DEFAULT indexes. Every assertion over fieldIndexes is shifted by two: a count of configured indexes is wrong by two, index positions do not line up, code filtering indexCategory=DEFAULT sees fields no policy of the account declares, and pagination over fieldIndexes inherits the same offset. It also masks the ResourceNotFoundException path, since callers that use the empty-vs-error distinction to probe log-group existence never see an empty result.

Fix: the DescribeFieldIndexes handler/state for CloudWatch Logs — populate fieldIndexes only from the index policies that apply to the requested log group identifiers (plus genuinely recorded AUTO/INACTIVE state) and stop emitting synthetic @data_format / @logStream DEFAULT rows.

Traces: behavioral check logs.describe-field-indexes-nonexistent-log-group-fails.

## Evidence
Check logs.describe-field-indexes-nonexistent-log-group-fails (mismatch):
  assert ok["fieldIndexes"] == []
  AssertionError: expected no field indexes for a group with no index policy, got {'fieldIndexes': [{'fieldIndexName': '@data_format', 'type': 'FIELD_INDEX', 'indexCategory': 'DEFAULT'}, {'fieldIndexName': '@logStream', 'type': 'FIELD_INDEX', 'indexCategory': 'DEFAULT'}], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

Expected (AWS): HTTP 200, {"fieldIndexes": []} for a log group created with no PutIndexPolicy applied.
Actual (emulator): HTTP 200 with two synthetic DEFAULT-category FieldIndex entries, each missing lastScanTime/firstEventTime/lastEventTime.
The check's subsequent negative assertion (DescribeFieldIndexes on a never-created log group must be refused with ResourceNotFoundException and message "Log group cannot be found.") was never reached, so it is not asserted as diverging here.

## Steps to Reproduce
1. logs.CreateLogGroup with a fresh name; apply no index policy.
2. logs.DescribeFieldIndexes(logGroupIdentifiers=[<that group>]).
3. Observe fieldIndexes contains the two fabricated DEFAULT rows '@data_format' and '@logStream' instead of being empty.
4. Re-replay behavioral check logs.describe-field-indexes-nonexistent-log-group-fails to confirm the fix (it then goes on to assert the ResourceNotFoundException / "Log group cannot be found." path for a never-created log group).
