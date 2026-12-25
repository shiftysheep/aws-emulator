Issue-Source: trace-sweep-divergence
Issue-Trace: glue-partition-column-statistics-unknown-column-and-string-type
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-partition-column-statistics-unknown-column-and-string-type glue-partition-index-and-partition-column-statistics glue-cancel-recommendation-run-run-id-character-set
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetColumnStatisticsForPartition|2xx->2xx|$.ColumnStatisticsList[*]
Issue-Key: glue|GetColumnStatisticsForPartition|2xx->2xx|$.Errors[*]
Issue-Key: glue|UpdateColumnStatisticsForPartition|4xx->4xx|$.Message
Issue-Key: glue|CancelDataQualityRuleRecommendationRun|4xx->4xx|$.Message
Issue-Key: glue|CancelDataQualityRuleRecommendationRun|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d8850de5734fb4a2af55cdac5f4dc1dd5d71932b

# Glue partition statistics and data quality reads do not report absent entities

> _Note: this issue was identified against the code base at commit `d8850de5734fb4a2af55cdac5f4dc1dd5d71932b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetColumnStatisticsForPartition

## Description
Three Glue read/refusal paths fail to report an absent entity the way AWS does: one invents a result for a column that has no statistics, one refuses an absent partition with emulator wording, and one misclassifies an absent data-quality run as bad input. Three causes, one service.

Cause 1 of 3 — GetColumnStatisticsForPartition answers with statistics for a column that has none.
AWS: Smithy: GetColumnStatisticsForPartitionResponse carries ColumnStatisticsList and Errors (a list of ColumnError = {ColumnName, Error: ErrorDetail}). When a requested column has no stored statistics the column is reported under Errors, not under ColumnStatisticsList; the recorded 200 body carries Errors[0] = {ColumnName: <the requested column>, Error: {ErrorCode: 'EntityNotFoundException', ErrorMessage: 'Statistics do not exist for this column'}} and an empty ColumnStatisticsList. Fixed text: `Statistics do not exist for this column`; variable part: the column name, taken from the request's ColumnNames.
Emulator: answers 200 with the column present in ColumnStatisticsList — carrying a full LongColumnStatisticsData block (min/max/nulls/distinct) — and no Errors entry at all, after the statistics for that column were deleted.
Why: the emulator fabricates statistics that no longer exist, so a client reading column statistics after a delete gets stale numbers reported as current instead of the per-column EntityNotFoundException AWS returns, and any consumer that branches on Errors never sees the miss.
Fix: GetColumnStatisticsForPartition's handler/state lookup — a column with no stored statistics must be emitted as a ColumnError, and deleted statistics must not be served.
Traces: glue-partition-column-statistics-unknown-column-and-string-type#task#12 (also glue-partition-index-and-partition-column-statistics#task#12).

Cause 2 of 3 — UpdateColumnStatisticsForPartition refuses an absent partition with emulator wording.
AWS: Smithy: UpdateColumnStatisticsForPartition declares EntityNotFoundException (client, httpError 400). Recorded 400 `$.Message` = `Partition [<partition values>] not found` — fixed text `Partition [` ... `] not found`, with the bracketed partition values taken from the request's PartitionValues.
Emulator: answers 400 with `Cannot find partition.`, naming neither the partition nor the values it looked for.
Why: a client writing statistics across many partitions cannot tell from the refusal which partition is missing, so it cannot repair or skip the one that failed.
Fix: UpdateColumnStatisticsForPartition's partition lookup/refusal path, which must render the requested PartitionValues into the message.
Traces: glue-partition-index-and-partition-column-statistics#task#9.

Cause 3 of 3 — CancelDataQualityRuleRecommendationRun misclassifies an unknown run id as invalid input.
AWS: Smithy: CancelDataQualityRuleRecommendationRun.RunId targets HashString with @length 1..255 and the broad printable-character pattern — it does NOT constrain the id to a `dqrun-` prefix — and the operation declares both EntityNotFoundException and InvalidInputException at httpError 400. An id that satisfies the modelled constraints but names no run is therefore an EntityNotFoundException; the recorded 400 body carries `$.__type` = `EntityNotFoundException` and `$.Message` = `Cannot find Data Quality Run in account <account id> with id <run id>`. Fixed text: `Cannot find Data Quality Run in account ` and ` with id `; variable parts: the account id and the RunId from the request.
Emulator: answers 400 with `$.__type` = `InvalidInputException` and `$.Message` = `Invalid RunId: must start with 'dqrun-'`, enforcing a prefix rule the model does not state.
Why: the error class is wrong, so a client's not-found branch (poll-until-gone, idempotent cancel) never fires and the request is reported as a caller bug; worse, any run id not minted by the emulator is rejected outright rather than looked up.
Fix: CancelDataQualityRuleRecommendationRun's input validation — drop the prefix check and let the run lookup produce EntityNotFoundException with the account id and requested run id in the message.
Traces: glue-cancel-recommendation-run-run-id-character-set#task#1.

The open issues 20261030T000205Z-glue-delete-path-refusals-carry-emulator-authored-messages.md and 20261223T010251Z-glue-crawler-connection-and-data-quality-refusals-are.md cover neighbouring refusals (DeletePartition, crawler/connection/data-quality paths); the replay reports none of the three clusters above as owned by them.

## Evidence
Replay of simparity-wire-aws-v1, verdict=mismatch, all three clusters unowned.

Cause 1 (glue-partition-column-statistics-unknown-column-and-string-type#task#12, 200->200): $.Errors[0] missing — expected {'ColumnName': 'quantity', 'Error': {'__type': 'ErrorDetail', 'ErrorCode': 'EntityNotFoundException', 'ErrorMessage': 'Statistics do not exist for this column'}}, got None; $.ColumnStatisticsList[0] extra — got {'ColumnName': 'quantity', 'ColumnType': 'bigint', 'StatisticsData': {'Type': 'LONG', 'LongColumnStatisticsData': {'MinimumValue': 2, 'MaximumValue': 90, 'NumberOfNulls': 1, 'NumberOfDistinctValues': 8}}}.
Cause 2 (glue-partition-index-and-partition-column-statistics#task#9, 400->400): $.Message expected 'Partition [2099-12-31] not found', got 'Cannot find partition.'
Cause 3 (glue-cancel-recommendation-run-run-id-character-set#task#1, 400->400): $.__type expected 'EntityNotFoundException', got 'InvalidInputException'; $.Message expected 'Cannot find Data Quality Run in account 000000000000 with id sim2real-probe-glue-dqrun-35086d9a\tunknown', got "Invalid RunId: must start with 'dqrun-'".

(Column names, partition values, account id and run id above are this run's values; the requirements are the error classification, the member placement and the fixed message text.)

## Steps to Reproduce
1. Replay fixture glue-partition-column-statistics-unknown-column-and-string-type to step task#12: after deleting the column's statistics, call GetColumnStatisticsForPartition for that column and inspect ColumnStatisticsList vs Errors.
2. Replay glue-partition-index-and-partition-column-statistics step task#9: UpdateColumnStatisticsForPartition against partition values that do not exist, and compare the 400 $.Message.
3. Replay glue-cancel-recommendation-run-run-id-character-set step task#1: CancelDataQualityRuleRecommendationRun with a RunId that satisfies the modelled HashString constraints but names no run, and compare $.__type and $.Message.
