Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it|_poll#26|AssertionError|raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 08bd3cd7bf18abb4aa3f1ef83202fa0514528300

# bedrock-agentcore__cloudwatch: a timeRange-filtered CloudWatch-Logs batch evaluation never leaves PENDING, so no session is ever discovered, scored or published

> _Note: this issue was identified against the code base at commit `08bd3cd7bf18abb4aa3f1ef83202fa0514528300`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBatchEvaluation

## Description
Cause 1 of 1: a batch evaluation whose dataSourceConfig.cloudWatchLogs carries filterConfig.timeRange (startTime + endTime) is accepted by StartBatchEvaluation but then rests at status PENDING forever with every EvaluationJobResults counter at 0 — it never advances to IN_PROGRESS, never reaches a terminal status, and therefore never scores a session or publishes an evaluator datapoint into outputConfig.cloudWatchConfig.metricsNamespace.

Failing check ids for this cause: bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it.

NOTE ON OVERLAP: the open issue 20261221T204207Z-bedrock-agentcore-cloudwatch-a-cloudwatch-logs-sourced-batch.md describes the same stuck-PENDING surface for the sessionIds-filtered and unfiltered variants, and 20261221T035201Z-bedrock-agentcore-logs-3-net-new-batch-evaluation.md describes it over a logs-only pairing. Neither issue's replay key carries THIS check, and the suite did not mark it owned, so the timeRange variant is filed here rather than assumed covered. A fixer closing the sibling issue should re-replay this check id too.

AWS: Smithy (com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore). StartBatchEvaluation is POST /evaluations/batch-evaluate, HTTP 202, with a required `status` of shape BatchEvaluationStatus, whose enum values are PENDING, IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPING, STOPPED, DELETING (doc: "The lifecycle status of a batch evaluation job"). GetBatchEvaluation is GET /evaluations/batch-evaluate/{batchEvaluationId}, HTTP 200, returning `evaluationResults` of shape EvaluationJobResults (doc: "Aggregated results from a batch evaluation, including session completion counts and evaluator score summaries") with numberOfSessionsCompleted, numberOfSessionsInProgress, numberOfSessionsFailed, numberOfSessionsIgnored, totalNumberOfSessions and evaluatorSummaries. CloudWatchFilterConfig.timeRange targets SessionFilterConfig and is documented as "The time range filter for selecting sessions to evaluate"; the structure's own doc is "Filter configuration for narrowing down CloudWatch Logs sessions for evaluation." Recorded behavior: a started job reads the named serviceNames/logGroupNames, narrows the discovered sessions to those whose spans fall inside the timeRange, scores each selected session with each listed evaluator, counts them into evaluationResults (totalNumberOfSessions and numberOfSessionsCompleted equal to the number selected — one here, where three sessions are logged and only one lies inside the window), settles in a terminal status (COMPLETED), and publishes one datapoint per evaluator into the configured metricsNamespace.

Emulator: GetBatchEvaluation keeps answering HTTP 200 with status 'PENDING' and evaluationResults {numberOfSessionsCompleted: 0, numberOfSessionsInProgress: 0, numberOfSessionsFailed: 0, totalNumberOfSessions: 0, numberOfSessionsIgnored: 0} — the echoed dataSourceConfig.cloudWatchLogs.filterConfig.timeRange does come back exactly as submitted, so the filter is stored but never acted on. No IN_PROGRESS and no terminal status is ever observed, so the check never reaches its evaluatorSummaries assertion or its CloudWatch metric read. (The job id, ARN, job name, log-group names, session ids, namespace suffix and timestamps in the recorded answer are per-run values; the invariant is the stuck PENDING state with all five counters 0. The harness reported an already-exhausted wall-clock budget on this replay — the poll ran against a negative remaining budget, reported as "within -92s" — so a fixer should re-replay this check id to confirm the fix; the zero-session PENDING answer is identical to the three sibling replays in issue 20261221T204207Z.)

Why: a client that follows the documented workflow — start a batch evaluation over CloudWatch Logs narrowed by a time window, then poll GetBatchEvaluation for completion — hangs forever. No session counter ever advances, no result log stream is written, nothing is published to the evaluation metrics namespace, and the caller cannot distinguish "still starting" from "the window selected no session", because both are PENDING with totalNumberOfSessions 0.

Fix: the batch-evaluation job engine behind StartBatchEvaluation/GetBatchEvaluation — session discovery from the CloudWatch Logs source narrowed by filterConfig.timeRange (a span [startTime, endTime] applied to each session's spans), the status progression PENDING -> IN_PROGRESS -> terminal, the EvaluationJobResults counters it must maintain, and the per-evaluator PutMetricData into outputConfig.cloudWatchConfig.metricsNamespace — plus the state the GetBatchEvaluation handler reads that status and those counters from.

Traces: bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it.

## Evidence
Replay of bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it:

  File "check_bedrock_agentcore__cloudwatch_batch_evaluation_time_range_publishes_metrics_only_for_sessions_inside_it.py", line 196, in evaluate
    job = _poll(lambda: agc.get_batch_evaluation(batchEvaluationId=job_id), lambda j: j["status"] in _TERMINAL, ...)
  File "...", line 48, in _poll
    raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
  AssertionError: the window batch evaluation terminal not reached within -92s; last result
    {'ResponseMetadata': {'HTTPStatusCode': 200, ...},
     'batchEvaluationId': '<job>', 'batchEvaluationArn': 'arn:aws:bedrock-agentcore:<region>:<account>:batch-evaluate/<job>',
     'batchEvaluationName': '<name>', 'status': 'PENDING', 'createdAt': <ts>,
     'evaluators': [{'evaluatorId': 'Builtin.TrajectoryExactOrderMatch'}],
     'dataSourceConfig': {'cloudWatchLogs': {'serviceNames': ['<service>'], 'logGroupNames': ['<spans group>'],
        'filterConfig': {'timeRange': {'startTime': <window start>, 'endTime': <window end>}}}},
     'outputConfig': {'cloudWatchConfig': {'logGroupName': '<results group>', 'logStreamName': 'run-<job>',
        'metricsNamespace': '<own namespace>', 'resultDestination': 'DEDICATED_LOG_GROUP'}},
     'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0,
        'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0, ...}}

Expected (AWS): GetBatchEvaluation reports the status advancing out of PENDING and settling in a terminal BatchEvaluationStatus (COMPLETED), with totalNumberOfSessions / numberOfSessionsCompleted equal to the number of sessions the timeRange selected (1 of the 3 logged sessions for the windowed job, 3 for the unfiltered control), evaluationResults.evaluatorSummaries carrying [(Builtin.TrajectoryExactOrderMatch, 1)] for the windowed job, and one CloudWatch datapoint for that evaluator in the configured namespace (SampleCount [1.0], Sum [1.0] for the windowed job; SampleCount [3.0], Sum [1.0] for the control).

Actual (emulator): status stays 'PENDING' with all EvaluationJobResults counters 0 for the whole poll budget; the check never gets as far as the evaluatorSummaries or CloudWatch assertions. HTTP status (200) and the echoed configuration are correct; only the job lifecycle is missing. Job ids/ARNs, names, generated log-group names, session ids, the namespace suffix and all timestamps above are per-run values and are not part of the requirement.

## Steps to Reproduce
1. logs CreateLogGroup a span-source group; CreateLogStream; PutLogEvents with OpenTelemetry GenAI spans (one invoke_agent span plus one execute_tool child per tool) carrying resource attribute service.name and span attribute session.id, for three distinct sessions: one timestamped before the window, one inside it, one after it. Poll a Logs Insights query until all span events are searchable.
2. logs CreateLogGroup a results group.
3. bedrock-agentcore StartBatchEvaluation with evaluators=[{evaluatorId:'Builtin.TrajectoryExactOrderMatch'}], dataSourceConfig.cloudWatchLogs={serviceNames:[<service>], logGroupNames:[<spans group>], filterConfig:{timeRange:{startTime:<t0>, endTime:<t1>}}}, evaluationMetadata.sessionMetadata giving each session an expected trajectory, and outputConfig.cloudWatchConfig={logGroupName:<results group>, metricsNamespace:'Sim2Real/<suffix>'}. It is accepted (HTTP 202) and returns a batchEvaluationId.
4. Poll GetBatchEvaluation on that id: it answers HTTP 200 with status 'PENDING' and evaluationResults counters all 0, indefinitely — it never reaches IN_PROGRESS or any terminal status.
5. Consequently cloudwatch GetMetricData over the configured metricsNamespace for metric 'Builtin.TrajectoryExactOrderMatch' (dimensioned by service.name and evaluationJobId) never returns any datapoint.
