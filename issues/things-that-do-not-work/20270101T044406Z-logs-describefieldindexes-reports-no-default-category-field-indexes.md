Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.describe-field-indexes-returns-auto-category-only-when-requested logs.field-indexes-without-categories-list-default-custom-inactive-union
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.describe-field-indexes-returns-auto-category-only-when-requested|run#21|AssertionError|assert _DEFAULT_EXAMPLES <= {n for n, c in plain_cats.items() if c == "DEFAULT"}, (
Issue-Key: logs.field-indexes-without-categories-list-default-custom-inactive-union|run#19|AssertionError|assert any(c == "DEFAULT" for _, c in omitted), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: b44c53de6ead32460e663b72ffbbb927dc5a23ed

# logs DescribeFieldIndexes reports no DEFAULT-category field indexes, so the default listing and an indexCategories=[DEFAULT] read are both missing @logStream/@data_format

> _Note: this issue was identified against the code base at commit `b44c53de6ead32460e663b72ffbbb927dc5a23ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFieldIndexes

## Description
Cause 1 of 1: DescribeFieldIndexes never reports a field index whose indexCategory is DEFAULT. Failing checks: logs.describe-field-indexes-returns-auto-category-only-when-requested, logs.field-indexes-without-categories-list-default-custom-inactive-union.

AWS: Smithy (com.amazonaws.cloudwatchlogs) — DescribeFieldIndexes takes logGroupIdentifiers (@required, @length 1..100) and an optional indexCategories (@length 0..4 of IndexCategory [DEFAULT, CUSTOM, AUTO, INACTIVE]) and answers 200 with fieldIndexes of FieldIndex{logGroupIdentifier, fieldIndexName, type, indexCategory, lastScanTime, firstEventTime, lastEventTime}. The IndexCategory member documentation defines DEFAULT as "Fields that CloudWatch Logs indexes by default. Examples include @logStream and @data_format", alongside CUSTOM (fields added to the field index policy), AUTO (fields indexed automatically from query patterns) and INACTIVE (fields indexed before but not now). With indexCategories omitted the answer is the union of the DEFAULT, CUSTOM and INACTIVE reads and excludes AUTO; with indexCategories=[DEFAULT] it is the DEFAULT rows only. Which concrete fields CloudWatch Logs indexes by default for a given log group is recorded behavior only; the two checks require at least @logStream and @data_format to be present in both of those reads for a log group that has an index policy and ingested JSON events.

Emulator: for a log group with an index policy and ingested events, the default listing (no indexCategories) carries only the policy-derived rows and nothing with indexCategory DEFAULT — {'orderRef': 'CUSTOM'} in the first check, [('retiredKey', 'INACTIVE'), ('tenantKey', 'CUSTOM')] in the second. The CUSTOM row, its logGroupIdentifier ARN and the CUSTOM -> INACTIVE transition after the field is removed from the policy are all served correctly; only the DEFAULT category is absent, and an indexCategories=[DEFAULT] read therefore returns an empty/DEFAULT-free list as well. HTTP status matches (200).

Why: a client that reads the index categories of a log group sees no default-indexed fields at all, so it cannot distinguish "this log group has no default indexes" from "these fields are indexed for free"; code that filters indexCategories=[DEFAULT] to discover the built-in indexes gets nothing back, and code that unions the DEFAULT/CUSTOM/INACTIVE reads and compares it to the unfiltered read reaches a different conclusion about which fields a CloudWatch Logs Insights query can rely on being indexed.

Note: open issue 20261230T161616Z-logs-describefieldindexes-returns-synthetic-default-field-indexes-aws.md reports the converse for two recorded wire fixtures (the handler prepending unconditional @data_format/@logStream DEFAULT rows with no lastScanTime/firstEventTime/lastEventTime). It does not cover these two behavioral checks, and a fix must reconcile both: DEFAULT rows must be derived from the log group's actual default indexing state (and carry the scan/event timestamps) rather than either being hard-prepended to every answer or dropped entirely.

Fix: the DescribeFieldIndexes handler and the field-index state behind it in the logs service — model the DEFAULT category alongside CUSTOM/AUTO/INACTIVE, report the default-indexed fields for a log group that has ingested events, and honour indexCategories so that the omitted-filter read is the DEFAULT+CUSTOM+INACTIVE union and [DEFAULT] returns exactly the DEFAULT rows.

Traces: the two failing check ids above; both stop at the same assertion that the unfiltered listing contains at least one DEFAULT-category field.

## Evidence
Expected (AWS): DescribeFieldIndexes(logGroupIdentifiers=[<group>]) returns, besides the policy's CUSTOM field, the fields CloudWatch Logs indexes by default (documented examples @logStream and @data_format) with indexCategory 'DEFAULT'; DescribeFieldIndexes(..., indexCategories=['DEFAULT']) returns exactly those rows.

Actual (emulator):
- logs.describe-field-indexes-returns-auto-category-only-when-requested — AssertionError: "without indexCategories the DEFAULT fields were {'orderRef': 'CUSTOM'}" (the only row returned is the policy field; no DEFAULT row at all).
- logs.field-indexes-without-categories-list-default-custom-inactive-union — AssertionError: "the default listing holds no DEFAULT field: [('retiredKey', 'INACTIVE'), ('tenantKey', 'CUSTOM')]".
The field names in those messages are the checks' own per-run values; the requirement is that at least one indexCategory 'DEFAULT' row is reported.

## Steps to Reproduce
1. CreateLogGroup, then PutIndexPolicy(logGroupIdentifier=<group>, policyDocument='{"Fields":["orderRef"]}').
2. CreateLogStream and PutLogEvents with JSON messages carrying that field.
3. Call DescribeFieldIndexes(logGroupIdentifiers=[<group>]) and collect fieldIndexName -> indexCategory: only the CUSTOM (and, after the field is dropped from the policy, INACTIVE) rows come back; no row has indexCategory 'DEFAULT'.
4. Call DescribeFieldIndexes(logGroupIdentifiers=[<group>], indexCategories=['DEFAULT']): the answer contains no DEFAULT field index either.
