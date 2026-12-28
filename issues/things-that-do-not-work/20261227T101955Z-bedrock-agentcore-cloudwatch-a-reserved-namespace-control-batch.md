Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected|_wait_for#27|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a

# bedrock-agentcore__cloudwatch: a reserved-namespace control batch evaluation never leaves PENDING, so the AWS/-prefix refusal cannot be graded against a job that actually runs

> _Note: this issue was identified against the code base at commit `ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBatchEvaluation

## Description
Cause 1 of 1: a batch-evaluation job accepted by StartBatchEvaluation never progresses out of PENDING, so the control half of the reserved-metrics-namespace check never reaches a terminal status. Failing check: bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected.

AWS: Smithy (com.amazonaws.bedrockagentcore) — StartBatchEvaluation POST /evaluations/batch-evaluate answers 202 with a required `status` of BatchEvaluationStatus; GetBatchEvaluation GET /evaluations/batch-evaluate/{batchEvaluationId} answers 200 with that same required `status`, with `evaluationResults` (numberOfSessionsCompleted / numberOfSessionsInProgress / numberOfSessionsFailed / totalNumberOfSessions / numberOfSessionsIgnored) and with `updatedAt`. BatchEvaluationStatus admits PENDING, IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPING, STOPPED, DELETING, so an accepted job advances PENDING -> IN_PROGRESS -> a terminal status; its counters move as the sessions selected by dataSourceConfig.cloudWatchLogs (serviceNames / logGroupNames / filterConfig.sessionIds) are read and scored by the named evaluators, and each evaluator's score is published to CloudWatch under outputConfig.cloudWatchConfig.metricsNamespace (the scoring itself is recorded behavior only; the status progression and the counters are modeled output members). The refusal half of this behavior is already correct in the emulator: StartBatchEvaluation refuses a metricsNamespace beginning with the reserved 'AWS/' prefix with ValidationException and the message "metricsNamespace must not use the reserved 'AWS/' prefix." (fixed text; no variable part) and leaves no job behind — that assertion passed.

Emulator: with the caller's OWN namespace (Sim2Real/<suffix>) the job is accepted — a batchEvaluationId of '<name>-<10 alphanumerics>' and the account/Region batch-evaluate ARN are minted — but GetBatchEvaluation then answers 200 forever with status 'PENDING' and evaluationResults all zero (numberOfSessionsCompleted 0, numberOfSessionsInProgress 0, numberOfSessionsFailed 0, totalNumberOfSessions 0, numberOfSessionsIgnored 0) for a dataSourceConfig.cloudWatchLogs that names an existing log group holding the session's OTel spans (verified searchable through Logs Insights by the same check) and a filterConfig.sessionIds listing that session. Nothing ever runs the job: no session is read, Builtin.TrajectoryExactOrderMatch never scores, and no datapoint reaches the configured metricsNamespace, so the poll loop exhausts its budget against a still-PENDING job.

Why: a client that starts a batch evaluation and polls for a terminal status hangs forever — it never observes IN_PROGRESS, never sees totalNumberOfSessions become non-zero, never obtains a score and never gets the evaluation metrics it would alarm on. It also makes the reserved-namespace rule only half-verifiable: a client cannot confirm that the request it was allowed to make actually produces metrics under its own namespace while the refused one produces none.

Why this is net-new: open issue 20261226T154215Z-bedrock-agentcore-a-cloudwatch-logs-sourced-batch-evaluation.md, 20261224T221200Z-bedrock-agentcore-cloudwatch-a-timerange-filtered-cloudwatch-logs--r2.md and 20261224T141630Z-bedrock-agentcore-logs-a-builtin-trajectoryexactordermatch-batch-evaluation.md describe the same shape of defect for other replay keys, but none of them carries this check id, so this check stays unowned until it is closed against it.

Fix: the batch-evaluation job driver behind StartBatchEvaluation/GetBatchEvaluation in the bedrock-agentcore service — the state holding a job must advance it off PENDING, enumerate the dataSourceConfig.cloudWatchLogs sessions under filterConfig, run the named evaluators, maintain evaluationResults and updatedAt, publish per-label scores into outputConfig.cloudWatchConfig.metricsNamespace, and settle on a terminal status.

Traces: bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected — its first assertion (the 'AWS/' refusal and that no job is left behind) passes; it then fails waiting for the control job to become terminal.

## Evidence
Expected (AWS): after StartBatchEvaluation is accepted with a caller-owned metricsNamespace, GetBatchEvaluation eventually answers 200 with status in {COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPED} (here COMPLETED) and evaluationResults reflecting the one session the filter selected, and CloudWatch reports one SampleCount=1 / Sum=1.0 datapoint for metric Builtin.TrajectoryExactOrderMatch under that namespace, with none under the refused 'AWS/<suffix>' namespace.

Actual (emulator): GetBatchEvaluation answers 200 with status 'PENDING' on every poll until the budget is exhausted — AssertionError: "the control batch evaluation to reach a terminal status did not happen within -61s; last answer {... 'status': 'PENDING', 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0, 'numberOfSessionsIgnored': 0} ...}". The ids, names, namespaces and timestamps in that payload are per-run values, not requirements; the requirement is the status progression and the non-zero counters.

## Steps to Reproduce
1. Create two CloudWatch Logs log groups (a source and a results group) and a log stream in the source group.
2. PutLogEvents one agent session into the source stream: an 'invoke_agent' span plus one 'execute_tool' child per tool, each carrying session.id, and wait until a Logs Insights query returns all of them.
3. Call StartBatchEvaluation with evaluators=[{evaluatorId: 'Builtin.TrajectoryExactOrderMatch'}], dataSourceConfig.cloudWatchLogs naming that service name, source log group and filterConfig.sessionIds=[the session], evaluationMetadata.sessionMetadata carrying the expected tool trajectory, and outputConfig.cloudWatchConfig with logGroupName=<results group> and metricsNamespace='AWS/<suffix>' — the call is correctly refused with ValidationException "metricsNamespace must not use the reserved 'AWS/' prefix." and leaves no job.
4. Repeat the same request with metricsNamespace='Sim2Real/<suffix>' — it is accepted (202).
5. Poll GetBatchEvaluation(batchEvaluationId=<returned id>): status stays 'PENDING' and evaluationResults stays all-zero indefinitely.
6. Query CloudWatch GetMetricData for metric Builtin.TrajectoryExactOrderMatch in 'Sim2Real/<suffix>' — no datapoint is ever published.
