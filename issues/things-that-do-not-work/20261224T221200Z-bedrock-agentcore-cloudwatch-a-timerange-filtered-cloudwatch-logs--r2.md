Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it|_poll#26|AssertionError|raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 16f283cb211c2bdd1387aac94a3da97eca5c96ca

# bedrock-agentcore__cloudwatch: a timeRange-filtered CloudWatch-Logs batch evaluation never leaves PENDING, so no session inside the window is ever scored

> _Note: this issue was identified against the code base at commit `16f283cb211c2bdd1387aac94a3da97eca5c96ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBatchEvaluation

## Description
Cause 1 of 1: a batch evaluation whose dataSourceConfig.cloudWatchLogs carries a filterConfig.timeRange (rather than sessionIds) never advances out of status PENDING and never discovers a single session, so the window-selection behaviour the operation exists to provide is unobservable.

NOTE ON OVERLAP: the open issue 20261221T204207Z-bedrock-agentcore-cloudwatch-a-cloudwatch-logs-sourced-batch.md describes the same stuck-PENDING symptom for sessionIds-filtered and unfiltered CloudWatch-Logs jobs, and 20261223T060241Z-bedrock-agentcore-4-net-new-causes-startbatchevaluation-accepts.md and 20261224T141630Z-bedrock-agentcore-logs-a-builtin-trajectoryexactordermatch-batch-evaluation.md touch the same engine. None of them carries this check's replay key, so it is filed here rather than assumed covered; a fixer closing those should re-replay this id too, because the timeRange branch of filterConfig is a distinct selector that none of them exercises.

AWS: Smithy (com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore) — BatchEvaluationStatus is an enum with values PENDING, IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPING, STOPPED, DELETING, documented as "The lifecycle status of a batch evaluation job". CloudWatchFilterConfig.timeRange targets SessionFilterConfig and is documented as "The time range filter for selecting sessions to evaluate." GetBatchEvaluation returns evaluationResults (EvaluationJobResults) with numberOfSessionsCompleted / numberOfSessionsInProgress / numberOfSessionsFailed / numberOfSessionsIgnored / totalNumberOfSessions. Recorded behavior: a started job reads the named log groups and service names, narrows to the sessions whose spans fall inside filterConfig.timeRange [startTime, endTime], scores each selected session with each requested evaluator, counts them into evaluationResults, and settles in a terminal status — sessions outside the window are excluded from those counts and publish no metric.

Emulator: GetBatchEvaluation keeps answering HTTP 200 with status 'PENDING' and evaluationResults with every session counter at 0 (numberOfSessionsCompleted 0, numberOfSessionsInProgress 0, numberOfSessionsFailed 0, totalNumberOfSessions 0) for the whole poll budget. No transition to IN_PROGRESS and no terminal status is ever observed. The echoed request — evaluators [{evaluatorId: 'Builtin.TrajectoryExactOrderMatch'}], dataSourceConfig.cloudWatchLogs with serviceNames/logGroupNames and filterConfig.timeRange, and outputConfig.cloudWatchConfig with logGroupName/logStreamName/metricsNamespace/resultDestination DEDICATED_LOG_GROUP — is stored and read back correctly; only the job never runs. (The job id, ARN, job name, generated log-group names, namespace suffix and the window timestamps in the recorded answer are per-run values; the invariant is the stuck PENDING state with zero sessions.)

Why: a client that starts a batch evaluation and polls GetBatchEvaluation for completion — the documented workflow — hangs forever. No session inside the window is ever scored, no counter advances, no result log stream is written, and nothing downstream (the metricsNamespace series, alarms on it, ground-truth comparison) ever receives data. A caller also cannot distinguish "the time range selected nothing" from "still running", because both read as PENDING with totalNumberOfSessions 0.

Fix: the batch-evaluation job engine behind StartBatchEvaluation/GetBatchEvaluation — specifically session discovery from the CloudWatch Logs source narrowed by filterConfig.timeRange (spans whose end falls inside [startTime, endTime]), the status progression PENDING -> IN_PROGRESS -> terminal, and the EvaluationJobResults counters the GetBatchEvaluation handler reads that status from.

Traces: bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it.

## Evidence
Replay of bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it:

  File "check_bedrock_agentcore__cloudwatch_batch_evaluation_time_range_publishes_metrics_only_for_sessions_inside_it.py", line 196, in evaluate
    job = _poll(lambda: agc.get_batch_evaluation(batchEvaluationId=job_id), ...)
  File "...", line 48, in _poll
    raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
  AssertionError: the window batch evaluation terminal not reached within -92s; last result
    {'ResponseMetadata': {'HTTPStatusCode': 200, ...},
     'batchEvaluationId': '<job>', 'batchEvaluationArn': 'arn:aws:bedrock-agentcore:<region>:<account>:batch-evaluate/<job>',
     'batchEvaluationName': '<name>', 'status': 'PENDING', 'createdAt': <ts>,
     'evaluators': [{'evaluatorId': 'Builtin.TrajectoryExactOrderMatch'}],
     'dataSourceConfig': {'cloudWatchLogs': {'serviceNames': ['<service>'], 'logGroupNames': ['<source group>'],
        'filterConfig': {'timeRange': {'startTime': <window start>, 'endTime': <window end>}}}},
     'outputConfig': {'cloudWatchConfig': {'logGroupName': '<results group>', 'logStreamName': 'run-<job>',
        'metricsNamespace': '<own namespace>', 'resultDestination': 'DEDICATED_LOG_GROUP'}},
     'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0,
        'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0 ...}}

Expected (AWS): GetBatchEvaluation reports status leaving PENDING, passing through IN_PROGRESS, and settling in a terminal BatchEvaluationStatus (COMPLETED for a healthy job), with totalNumberOfSessions equal to the number of logged sessions whose spans fall inside filterConfig.timeRange and numberOfSessionsCompleted matching, and with an evaluator-score datapoint published into outputConfig.cloudWatchConfig.metricsNamespace for exactly those in-window sessions.

Actual (emulator): status stays 'PENDING' with all EvaluationJobResults counters at 0 for the entire poll budget; the job never runs at all. The harness reported an already-exhausted wall-clock budget for this replay (the poll ran against a negative remaining budget), so a fixer should re-replay this id to confirm the fix; the zero-session PENDING answer is consistent with the sibling CloudWatch-Logs-sourced jobs in the related open issues. The job id, ARN, name, generated log-group names, session ids, window timestamps and namespace suffix above are per-run values and are not part of the requirement.

## Steps to Reproduce
1. CreateLogGroup for a trace-source group and a results group; CreateLogStream and PutLogEvents with OpenTelemetry GenAI spans (an invoke_agent span with execute_tool children) carrying service.name and session.id — some with end timestamps inside the intended window and some outside it — and wait until they are readable.
2. StartBatchEvaluation with evaluators=[{evaluatorId:'Builtin.TrajectoryExactOrderMatch'}], dataSourceConfig.cloudWatchLogs={serviceNames:[<service>], logGroupNames:[<source group>], filterConfig:{timeRange:{startTime:<t0>, endTime:<t1>}}} and outputConfig.cloudWatchConfig={logGroupName:<results group>, metricsNamespace:'<own>/<suffix>', resultDestination:'DEDICATED_LOG_GROUP'}.
3. Poll GetBatchEvaluation on the returned batchEvaluationId: it stays status 'PENDING' with every evaluationResults counter at 0 and never reaches IN_PROGRESS or any terminal status.
4. Read the configured metricsNamespace from CloudWatch: it stays empty, since the job never scored any in-window session.
