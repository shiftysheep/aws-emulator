Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.batch-evaluation-time-range-ending-before-it-starts-rejected bedrock-agentcore.batch-evaluation-cloudwatch-time-range-kept-through-completion bedrock-agentcore.batch-evaluation-time-range-end-excludes-later-sessions bedrock-agentcore.dataset-generation-excludes-spans-of-unnamed-service bedrock-agentcore.dataset-generation-from-own-traces-lists-reads-and-deletes
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.batch-evaluation-time-range-ending-before-it-starts-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded and returned {result!r}")
Issue-Key: bedrock-agentcore.batch-evaluation-cloudwatch-time-range-kept-through-completion|_settle#13|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: bedrock-agentcore.batch-evaluation-time-range-end-excludes-later-sessions|_poll#21|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: bedrock-agentcore.dataset-generation-excludes-spans-of-unnamed-service|run#26|AssertionError|assert (counts["sessionsMatched"], counts["examplesWritten"]) == (1, 1), (
Issue-Key: bedrock-agentcore.dataset-generation-from-own-traces-lists-reads-and-deletes|run#32|KeyError|assert cwl["startTime"] < cwl["endTime"], f"resolved window {cwl['startTime']!r}..{cwl['endTime']!r}"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 57c5ecca6b558798f61704856355d336835049aa

# bedrock-agentcore: 4 net-new causes — StartBatchEvaluation accepts an inverted filterConfig.timeRange, started batch-evaluation jobs never leave PENDING, dataset generation matches no session, and GetDatasetGeneration omits the resolved trace window

> _Note: this issue was identified against the code base at commit `57c5ecca6b558798f61704856355d336835049aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBatchEvaluation

## Description
Four independent net-new root causes in the bedrock-agentcore evaluation / dataset-generation surface. The open issue 20261216T200854Z-bedrock-agentcore-7-net-new-batch-evaluation-causes.md lists some of these check ids, but it does not carry their current replay keys: its cause 5 describes StartBatchEvaluation answering ValidationException 'invalid timestamp: failed to parse int' for an inverted range, and the emulator now ACCEPTS that request outright (HTTP 202), which is a different wrong answer. These causes are filed here, net-new, and that issue is named so the two can be reconciled.

Cause 1 of 4: StartBatchEvaluation accepts a dataSourceConfig.cloudWatchLogs.filterConfig.timeRange whose endTime precedes its startTime, and starts a job.
AWS: Smithy — StartBatchEvaluation (POST /evaluations/batch-evaluate, success code 202) takes dataSourceConfig: DataSourceConfig -> CloudWatchLogsSource.filterConfig: CloudWatchFilterConfig.timeRange: SessionFilterConfig{startTime,endTime} (both @timestampFormat date-time), and models ValidationException (httpError 400). SessionFilterConfig documents startTime as "Only sessions with activity at or after this timestamp are included" and endTime as "Only sessions with activity before this timestamp are included", so an endTime at or before startTime selects nothing and AWS refuses it. Recorded behavior: HTTP 400, error code ValidationException, message "timeRange.startTime must be before timeRange.endTime" — that whole sentence is FIXED text (it names the member path, not any submitted value), and no job appears in ListBatchEvaluations afterwards.
Emulator: HTTP 202 with a full StartBatchEvaluationResponse — batchEvaluationId, batchEvaluationArn, status 'PENDING' — i.e. the inverted window creates a real job.
Why: a client that transposed its window gets a job id and polls a job AWS would never have created; its selector mistake is invisible until production, and the emulated and real resource inventories diverge (a job exists here that does not exist on AWS).
Fix: StartBatchEvaluation's input validation — the dataSourceConfig time-range check, which must run after timestamp deserialization and before the job is persisted.
Traces: bedrock-agentcore.batch-evaluation-time-range-ending-before-it-starts-rejected.

Cause 2 of 4: a started batch-evaluation job never reaches a terminal status and never counts a session.
AWS: Smithy — GetBatchEvaluation (GET /evaluations/batch-evaluate/{batchEvaluationId}) returns status: BatchEvaluationStatus and evaluationResults: EvaluationJobResults. Recorded behavior: a job started over a log group holding agent session spans reads those spans, counts the matching sessions into evaluationResults.totalNumberOfSessions, and settles in a terminal status (COMPLETED / COMPLETED_WITH_ERRORS / FAILED / STOPPED), keeping the submitted dataSourceConfig (including filterConfig.timeRange) through completion.
Emulator: GetBatchEvaluation keeps answering 200 with status 'PENDING' indefinitely and evaluationResults all zero (numberOfSessionsCompleted 0, numberOfSessionsInProgress 0, numberOfSessionsFailed 0, totalNumberOfSessions 0, numberOfSessionsIgnored 0) even though spans for the named serviceNames were written into the named logGroupNames inside the window. The job is created and echoed correctly but no work is ever performed.
Why: every consumer of a batch evaluation hangs. A client polling for a terminal status never finishes, results and per-filter session counts are never observable, and nothing downstream of the job (metrics, result log streams, dataset execution) ever happens.
Fix: the batch-evaluation job engine — session discovery from the configured CloudWatch Logs source and the status progression from PENDING to a terminal state.
Traces: bedrock-agentcore.batch-evaluation-cloudwatch-time-range-kept-through-completion, bedrock-agentcore.batch-evaluation-time-range-end-excludes-later-sessions.

Cause 3 of 4: a dataset generation started from the caller's own traces matches no session and writes no example.
AWS: Smithy — StartDatasetGeneration (POST /datasets/{datasetId}/generations, 202) takes source: GenerationSource -> TraceGenerationSource.sourceConfig: TraceSourceConfig.cloudWatchLogs: CloudWatchLogsSourceConfig{logGroupNames, serviceNames (@length min 1 max 1, "the service name of the agent, which matches the service.name resource attribute in its traces"), startTime, endTime}; GetDatasetGeneration returns generationResults: GenerationResults whose sessionsMatched is documented as "The number of sessions that matched the filters or were named in the request" and examplesWritten as "The number of examples added to the dataset's draft". Recorded behavior: with spans of two services in the log group and exactly one service named, the generation settles with sessionsMatched 1 and examplesWritten 1 — the named service's session is kept and the unnamed service's session is excluded.
Emulator: the generation settles with sessionsMatched 0 and examplesWritten 0 — no session of the named service is discovered at all, so the serviceNames filter cannot even be observed.
Why: a client building a dataset from its agent traces gets an empty draft with no error; the generation reports success over zero work, so the service-name scoping rule the dataset depends on is untested and unenforceable against the emulator.
Fix: the dataset-generation engine's trace discovery — the CloudWatch Logs span scan behind TraceGenerationSource.sourceConfig.cloudWatchLogs and the service.name filter applied to it.
Traces: bedrock-agentcore.dataset-generation-excludes-spans-of-unnamed-service.

Cause 4 of 4: GetDatasetGeneration's source record omits the resolved time window.
AWS: Smithy — GetDatasetGeneration returns source: GenerationSourceRecord -> TraceGenerationRecord.sourceConfig, documented as "Where the generation reads sessions from, including the resolved time window"; CloudWatchLogsSourceConfig.startTime is documented "The start of the time window to read sessions from. The default is 7 days before endTime" and endTime "The default is the time the generation starts". So when the caller omits them, AWS resolves both defaults and echoes them, and startTime is strictly before endTime.
Emulator: the cloudWatchLogs record in the returned source carries no startTime member at all (reading it raises KeyError 'startTime'), so the resolved window is unreadable.
Why: a client that relies on the echoed window to know what period the generation actually covered — and to re-run or page the same window — has nothing to read; the documented default resolution is unobservable.
Fix: the GetDatasetGeneration response serializer / the generation's stored source record — populate CloudWatchLogsSourceConfig.startTime and endTime with the resolved defaults when the request omitted them.
Traces: bedrock-agentcore.dataset-generation-from-own-traces-lists-reads-and-deletes.

## Evidence
Cause 1 — check batch-evaluation-time-range-ending-before-it-starts-rejected: "expected a refusal, but the call succeeded and returned {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'batchEvaluationId': '<name>-<suffix>', 'batchEvaluationArn': 'arn:aws:bedrock-agentcore:<region>:<account>:batch-evaluate/<id>', 'status': 'PENDING', ...}". Expected: HTTP 400, ValidationException, message "timeRange.startTime must be before timeRange.endTime" (fixed text, no request values interpolated), and no job listed afterwards.

Cause 2 — check batch-evaluation-cloudwatch-time-range-kept-through-completion: "AssertionError: batch evaluation still 'PENDING' after -3 s". check batch-evaluation-time-range-end-excludes-later-sessions: "the cut batch evaluation finishing not reached in -120s; last read {... 'status': 'PENDING', 'dataSourceConfig': {'cloudWatchLogs': {'serviceNames': [...], 'logGroupNames': [...], 'filterConfig': {'timeRange': {'startTime': ..., 'endTime': ...}}}}, 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0, 'numberOfSessionsIgnored': 0}}" — the config is echoed intact but totalNumberOfSessions stays 0 and the status never leaves PENDING.

Cause 3 — check dataset-generation-excludes-spans-of-unnamed-service: "naming one of two services matched 0 session(s) and wrote 0 example(s), expected 1 and 1".

Cause 4 — check dataset-generation-from-own-traces-lists-reads-and-deletes: "KeyError: 'startTime'" while asserting `cwl["startTime"] < cwl["endTime"]` on source.traceGeneration.sourceConfig.cloudWatchLogs of the GetDatasetGeneration response.

## Steps to Reproduce
1. Cause 1: CreateLogGroup, then StartBatchEvaluation with evaluators=[{evaluatorId: Builtin.Helpfulness}] and dataSourceConfig.cloudWatchLogs={serviceNames:[<name>], logGroupNames:[<group>], filterConfig:{timeRange:{startTime: T2, endTime: T1}}} where T1 < T2 (endTime before startTime). Expect HTTP 400 ValidationException "timeRange.startTime must be before timeRange.endTime" and no job in ListBatchEvaluations; observe HTTP 202 and a PENDING job.
2. Cause 2: write agent session spans (resource.attributes['service.name'] = <name>, session.id attribute, gen_ai.user.message / gen_ai.choice events) into a log group, StartBatchEvaluation over that group and service name with a window containing them, then poll GetBatchEvaluation. Expect a terminal status and evaluationResults.totalNumberOfSessions > 0; observe 'PENDING' forever with all counts 0.
3. Cause 3: write spans of two distinct service.name values into one log group, CreateDataset, then StartDatasetGeneration with source.traceGeneration.sourceConfig.cloudWatchLogs naming the log group and exactly ONE of the two service names; poll GetDatasetGeneration. Expect generationResults.sessionsMatched == 1 and examplesWritten == 1; observe 0 and 0.
4. Cause 4: StartDatasetGeneration with source.traceGeneration.sourceConfig.cloudWatchLogs that omits startTime and endTime, then GetDatasetGeneration. Expect source.traceGeneration.sourceConfig.cloudWatchLogs to carry a resolved startTime and endTime with startTime < endTime; observe startTime absent.
