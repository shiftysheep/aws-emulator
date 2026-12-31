Issue-Source: trace-sweep-divergence
Issue-Trace: logs-b2-policy-suite-with-data-protection
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: logs-b2-policy-suite-with-data-protection logs-describe-field-indexes-index-category-enum
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|DescribeFieldIndexes|2xx->2xx|$.fieldIndexes[*]
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: a54f3277e71fae063589be7edc24696f02eca252

# logs DescribeFieldIndexes returns synthetic DEFAULT field indexes AWS does not report

> _Note: this issue was identified against the code base at commit `a54f3277e71fae063589be7edc24696f02eca252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFieldIndexes

## Description
Cause 1 of 1: DescribeFieldIndexes prepends two fabricated DEFAULT-category rows to its answer.
AWS: DescribeFieldIndexes reports the log-event fields that are used as an index by at least one index policy applying to the queried log group; for a log group whose index policy declares no fields, the response's fieldIndexes list does not carry the service's internally indexed fields as entries. Smithy: DescribeFieldIndexes.logGroupIdentifiers (@required, @length 1..100) -> output fieldIndexes -> FieldIndexes of FieldIndex{fieldIndexName, type: IndexType, indexCategory: IndexCategory enum [DEFAULT, CUSTOM, AUTO, INACTIVE], lastScanTime, firstEventTime, lastEventTime}; the IndexCategory docs name @logStream and @data_format as examples of DEFAULT fields, but the recorded responses show AWS does not enumerate them as FieldIndex entries for these log groups. Which rows appear is recorded behavior only: both recordings expect those two entries to be absent.
Emulator: the response leads with two extra entries the recording has no counterpart for — {'fieldIndexName': '@data_format', 'type': 'FIELD_INDEX', 'indexCategory': 'DEFAULT'} at fieldIndexes[0] and {'fieldIndexName': '@logStream', 'type': 'FIELD_INDEX', 'indexCategory': 'DEFAULT'} at fieldIndexes[1]. Both are emitted with no lastScanTime/firstEventTime/lastEventTime, i.e. they are authored by the handler rather than derived from any index policy or from ingested events. HTTP status matches (200).
Why: every index-policy assertion a client makes is shifted — the list it reads is two elements longer than AWS's, so index positions do not line up, a count of configured indexes is wrong by two, and code that filters indexCategory=DEFAULT sees fields that no policy of the account declares. Pagination over fieldIndexes inherits the same offset.
Fix: the DescribeFieldIndexes handler — build fieldIndexes only from the index policies that apply to the requested log groups (and from genuinely recorded AUTO/INACTIVE state), and stop synthesizing @data_format / @logStream DEFAULT rows.
Traces: logs-b2-policy-suite-with-data-protection#task#5 and logs-describe-field-indexes-index-category-enum#task#2 — the second fixture exercises the indexCategory enum directly and sees the same two fabricated rows, so one fix closes both.

## Evidence
logs-b2-policy-suite-with-data-protection#task#5 (DescribeFieldIndexes, 200 -> 200): $.fieldIndexes[0]: extra (expected None, got {'fieldIndexName': '@data_format', 'type': 'FIELD_INDEX', 'indexCategory': 'DEFAULT'}); $.fieldIndexes[1]: extra (expected None, got {'fieldIndexName': '@logStream', 'type': 'FIELD_INDEX', 'indexCategory': 'DEFAULT'}). The same two extra entries appear at the same positions on logs-describe-field-indexes-index-category-enum#task#2.

## Steps to Reproduce
1. Replay fixture logs-b2-policy-suite-with-data-protection, step task#5: after the index policy is put, call DescribeFieldIndexes for the log group — the emulator's fieldIndexes list leads with '@data_format' and '@logStream' DEFAULT entries that the recorded response does not contain.
2. Replay fixture logs-describe-field-indexes-index-category-enum, step task#2, for the same divergence on the indexCategory-enum path.
