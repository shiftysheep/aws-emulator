Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__logs.batch-evaluation-result-log-group-in-reserved-namespace-rejected bedrock-agentcore__logs.batch-evaluation-session-filter-writes-results-only-for-named-sessions bedrock-agentcore__logs.batch-evaluation-source-log-group-destination-writes-results-beside-the-spans
Issue-Key: bedrock-agentcore__logs.batch-evaluation-result-log-group-in-reserved-namespace-rejected|_wait_for#27|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-session-filter-writes-results-only-for-named-sessions|_wait_for#18|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__logs.batch-evaluation-source-log-group-destination-writes-results-beside-the-spans|_wait_for#19|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: b44c53de6ead32460e663b72ffbbb927dc5a23ed

# bedrock-agentcore__logs: a CloudWatch-Logs-sourced batch evaluation never leaves PENDING even after its evaluator has scored the sessions

> _Note: this issue was identified against the code base at commit `b44c53de6ead32460e663b72ffbbb927dc5a23ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBatchEvaluation

## Description
Cause 1 of 1: a batch-evaluation job accepted by StartBatchEvaluation is never advanced to a terminal status — GetBatchEvaluation answers 200 with status 'PENDING' forever, even though the job's evaluationResults already carry a scored evaluatorSummary. Failing checks: bedrock-agentcore__logs.batch-evaluation-result-log-group-in-reserved-namespace-rejected, bedrock-agentcore__logs.batch-evaluation-session-filter-writes-results-only-for-named-sessions, bedrock-agentcore__logs.batch-evaluation-source-log-group-destination-writes-results-beside-the-spans.

AWS: Smithy (com.amazonaws.bedrockagentcore) — StartBatchEvaluation answers with a required `status` of BatchEvaluationStatus and GetBatchEvaluation GET /evaluations/batch-evaluate/{batchEvaluationId} answers 200 with that same required `status`, `evaluationResults` (EvaluationJobResults: numberOfSessionsCompleted / numberOfSessionsInProgress / numberOfSessionsFailed / totalNumberOfSessions / numberOfSessionsIgnored / evaluatorSummaries) and `updatedAt`. BatchEvaluationStatus admits PENDING, IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPING, STOPPED, DELETING, so a started job moves PENDING -> IN_PROGRESS -> a terminal status (COMPLETED / COMPLETED_WITH_ERRORS / FAILED / STOPPED) once the sessions selected from dataSourceConfig.cloudWatchLogs (honouring filterConfig.sessionIds / serviceNames / logGroupNames) have been read and scored by the named evaluators, with the session counters moving in step and the results written to outputConfig.cloudWatchConfig (resultDestination DEDICATED_LOG_GROUP writes into the named logGroupName, SOURCE_LOG_GROUP writes beside the spans). The status progression and the counters are modeled output members; what the evaluator scores and where the result events land is recorded behavior only.

Emulator: GetBatchEvaluation answers 200 with status 'PENDING' on every poll until the check's budget is exhausted, for a DEDICATED_LOG_GROUP destination, for a reserved-namespace control job and for a SOURCE_LOG_GROUP destination alike. The counters are internally inconsistent with that status: totalNumberOfSessions is already the number of selected sessions (1 or 2) and evaluatorSummaries already holds a finished score for Builtin.TrajectoryExactOrderMatch (statistics.averageScore 1.0, totalEvaluated 1), while numberOfSessionsCompleted / numberOfSessionsInProgress / numberOfSessionsFailed / numberOfSessionsIgnored all stay 0 and the status never advances. In other words the scoring side runs but the job's status field and session counters are never updated, and no terminal status is ever reached.

Why: a client that starts a batch evaluation and polls GetBatchEvaluation for a terminal status hangs forever — it never observes IN_PROGRESS, never sees numberOfSessionsCompleted move, and can never tell a finished job from one that was never run. Every downstream assertion is unreachable: whether the result events were written into the dedicated output log group or beside the source spans, whether a sessionIds filter restricted scoring to the named sessions, and whether a result log group inside the reserved /aws/bedrock-agentcore/evaluations/ namespace is refused, can none of them be graded because the job never settles.

Why this is net-new: open issues 20261226T154215Z-bedrock-agentcore-a-cloudwatch-logs-sourced-batch-evaluation.md, 20261227T101955Z-bedrock-agentcore-cloudwatch-a-reserved-namespace-control-batch.md and 20261224T221200Z-bedrock-agentcore-cloudwatch-a-timerange-filtered-cloudwatch-logs--r2.md describe the same shape of defect for other replay keys (and report all-zero counters rather than a scored-but-PENDING job), but none of them carries the three check ids listed above, so those checks stay unowned until this issue is closed against them.

Fix: the batch-evaluation job driver behind StartBatchEvaluation/GetBatchEvaluation in the bedrock-agentcore service — the state holding a job must advance its `status` off PENDING through IN_PROGRESS to a terminal status, keep evaluationResults' session counters consistent with the evaluatorSummaries it already produces, set updatedAt, and write the per-session result events to the destination named by outputConfig.cloudWatchConfig.resultDestination.

Traces: the three failing check ids above; each one only polls GetBatchEvaluation for a terminal status before it can assert anything about the result destination or the session filter.

## Evidence
Expected (AWS): GetBatchEvaluation eventually answers 200 with status in {COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPED} and evaluationResults whose numberOfSessionsCompleted accounts for the sessions selected by dataSourceConfig.cloudWatchLogs.filterConfig.

Actual (emulator): every poll answers 200 with status 'PENDING' until the budget runs out, e.g. AssertionError: "the batch evaluation to reach a terminal status did not happen within -61s; last answer {... 'status': 'PENDING', 'outputConfig': {'cloudWatchConfig': {... 'resultDestination': 'SOURCE_LOG_GROUP'}}, 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 1, 'numberOfSessionsIgnored': 0, 'evaluatorSummaries': [{'evaluatorId': 'Builtin.TrajectoryExactOrderMatch', 'statistics': {'averageScore': 1.0}, 'totalEvaluated': 1, ...}]}}". The same PENDING-forever answer appears for the DEDICATED_LOG_GROUP run (totalNumberOfSessions 1) and for the two-session filtered run (totalNumberOfSessions 2). The ids, names, ARNs and timestamps in those payloads are per-run values, not requirements; the requirement is the status progression and the counters.

## Steps to Reproduce
1. Create a CloudWatch Logs log group and ingest agent session spans into it (an invoke_agent span plus execute_tool children for one or two session ids), and create an output log group.
2. Call StartBatchEvaluation with evaluators=[{evaluatorId: 'Builtin.TrajectoryExactOrderMatch'}], dataSourceConfig.cloudWatchLogs naming the span log group, the serviceName and filterConfig.sessionIds, and outputConfig.cloudWatchConfig with resultDestination DEDICATED_LOG_GROUP (naming the output log group) or SOURCE_LOG_GROUP.
3. Poll GetBatchEvaluation(batchEvaluationId=<returned id>): status stays 'PENDING' indefinitely while evaluationResults.evaluatorSummaries already reports totalEvaluated/averageScore and numberOfSessionsCompleted stays 0.
4. No terminal status is ever observed, so the result events in the configured destination log group can never be read.
