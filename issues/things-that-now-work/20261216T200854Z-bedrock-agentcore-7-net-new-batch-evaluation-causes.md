Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.batch-evaluation-names-and-prefixes-together-rejected bedrock-agentcore.start-batch-evaluation-log-group-names-and-prefixes-together-rejected bedrock-agentcore.start-batch-evaluation-source-with-names-and-prefixes-rejected bedrock-agentcore.start-batch-evaluation-source-without-log-group-selector-rejected bedrock-agentcore.start-batch-evaluation-without-log-group-selection-rejected bedrock-agentcore.start-batch-evaluation-aws-metrics-namespace-rejected bedrock-agentcore.start-batch-evaluation-session-metadata-over-500-rejected bedrock-agentcore.start-batch-evaluation-client-token-replay-returns-existing-job bedrock-agentcore.start-batch-evaluation-client-token-reused-with-other-parameters-rejected bedrock-agentcore.batch-evaluation-time-range-ending-before-it-starts-rejected bedrock-agentcore.batch-evaluation-results-count-only-named-service-sessions bedrock-agentcore.batch-evaluation-scores-each-discovered-session-with-each-evaluator bedrock-agentcore.batch-evaluation-session-id-filter-evaluates-only-listed-session bedrock-agentcore.batch-evaluation-session-ids-filter-counts-only-named-sessions bedrock-agentcore.batch-evaluation-time-range-end-excludes-later-sessions bedrock-agentcore.batch-evaluation-time-range-start-excludes-earlier-sessions bedrock-agentcore.batch-evaluation-cloudwatch-time-range-kept-through-completion bedrock-agentcore.stop-batch-evaluation-after-it-completes-on-its-own-rejected bedrock-agentcore.evaluate-turn-without-log-event-rejected-beside-scored-turn
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.batch-evaluation-names-and-prefixes-together-rejected|_refusal#12|AssertionError|raise AssertionError(f"the start was accepted: {accepted!r}")
Issue-Key: bedrock-agentcore.start-batch-evaluation-log-group-names-and-prefixes-together-rejected|_refusal#9|AssertionError|raise AssertionError(f"the start was accepted and answered with status {answer['status']!r}")
Issue-Key: bedrock-agentcore.start-batch-evaluation-source-with-names-and-prefixes-rejected|_rejected#17|AssertionError|raise AssertionError(f"expected a refusal, the service accepted it: {reply!r}")
Issue-Key: bedrock-agentcore.start-batch-evaluation-source-without-log-group-selector-rejected|_refusal#19|AssertionError|raise AssertionError(f"the request was accepted, answering {answer!r}")
Issue-Key: bedrock-agentcore.start-batch-evaluation-without-log-group-selection-rejected|_refusal#9|AssertionError|raise AssertionError(f"the start was accepted and answered with status {answer['status']!r}")
Issue-Key: bedrock-agentcore.start-batch-evaluation-aws-metrics-namespace-rejected|run#11|AssertionError|raise AssertionError(f"a metrics namespace under AWS/ was accepted: status {accepted['status']!r}")
Issue-Key: bedrock-agentcore.start-batch-evaluation-session-metadata-over-500-rejected|_refusal#17|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {answer!r}")
Issue-Key: bedrock-agentcore.start-batch-evaluation-client-token-replay-returns-existing-job|_refusal#20|AssertionError|raise AssertionError(f"the start was accepted and began a job with status {answer['status']!r}")
Issue-Key: bedrock-agentcore.start-batch-evaluation-client-token-reused-with-other-parameters-rejected|_refusal#12|AssertionError|raise AssertionError(f"the start was accepted and answered with status {answer['status']!r}")
Issue-Key: bedrock-agentcore.batch-evaluation-time-range-ending-before-it-starts-rejected|run#12|AssertionError|assert refused == ("ValidationException", "timeRange.startTime must be before timeRange.endTime"), (
Issue-Key: bedrock-agentcore.batch-evaluation-results-count-only-named-service-sessions|run#23|AssertionError|assert results["totalNumberOfSessions"] == len(_TURNS), (
Issue-Key: bedrock-agentcore.batch-evaluation-scores-each-discovered-session-with-each-evaluator|_wait#21|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: bedrock-agentcore.batch-evaluation-session-id-filter-evaluates-only-listed-session|run#20|AssertionError|assert whole["totalNumberOfSessions"] == 2, (
Issue-Key: bedrock-agentcore.batch-evaluation-session-ids-filter-counts-only-named-sessions|run#22|AssertionError|assert counted["unfiltered"] == 3, f"the unfiltered evaluation counted {counted['unfiltered']!r} of 3 sessions"
Issue-Key: bedrock-agentcore|StartBatchEvaluation|ValidationException
Issue-Key: bedrock-agentcore.stop-batch-evaluation-after-it-completes-on-its-own-rejected|_settle#12|AssertionError|raise AssertionError(f"the job still reads {job['status']!r} after {budget_s:.0f} s")
Issue-Key: bedrock-agentcore.evaluate-turn-without-log-event-rejected-beside-scored-turn|run#16|AssertionError|assert "errorCode" not in scored, f"the complete turn carried errorCode {scored.get('errorCode')!r}"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore: 7 net-new batch-evaluation causes — StartBatchEvaluation validates none of its selector/namespace/metadata/idempotency rules, an inverted time range answers a timestamp-parser error, and started jobs never discover a session or reach a terminal status

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBatchEvaluation

## Description
Seven independent root causes in the batch-evaluation surface.

Cause 1 of 7: the log-group selector rules of dataSourceConfig.cloudWatchLogs are not enforced.
AWS: Smithy — CloudWatchLogsSource.logGroupNamePrefixes documents "Specify either logGroupNames or logGroupNamePrefixes, not both. One of the two is required." Supplying both, or neither, draws ValidationException (400) and starts no job.
Emulator: HTTP 202 with status 'PENDING' and a batchEvaluationId in every one of those cases.
Why: a request AWS rejects starts a real job here; a caller's selector mistake surfaces only in production.
Fix: StartBatchEvaluation's dataSourceConfig validation.
Traces: bedrock-agentcore.batch-evaluation-names-and-prefixes-together-rejected, bedrock-agentcore.start-batch-evaluation-log-group-names-and-prefixes-together-rejected, bedrock-agentcore.start-batch-evaluation-source-with-names-and-prefixes-rejected, bedrock-agentcore.start-batch-evaluation-source-without-log-group-selector-rejected, bedrock-agentcore.start-batch-evaluation-without-log-group-selection-rejected.

Cause 2 of 7: a metrics namespace beginning with AWS/ is accepted.
AWS: Smithy — CloudWatchOutputConfig.metricsNamespace documents "This value can't begin with AWS/"; such a request draws ValidationException (400).
Emulator: HTTP 202, status 'PENDING', outputConfig echoing metricsNamespace 'AWS/...'.
Why: the job is configured to publish into a reserved CloudWatch namespace that AWS forbids, so the emulated and real metric destinations differ.
Fix: StartBatchEvaluation's outputConfig validation.
Traces: bedrock-agentcore.start-batch-evaluation-aws-metrics-namespace-rejected.

Cause 3 of 7: evaluationMetadata.sessionMetadata past its modelled bound is accepted.
AWS: Smithy — EvaluationMetadata.sessionMetadata is @length(max 500); more entries draw ValidationException (400).
Emulator: HTTP 202 with status 'PENDING'.
Why: a caller's oversize metadata list is absorbed instead of refused.
Fix: StartBatchEvaluation input validation.
Traces: bedrock-agentcore.start-batch-evaluation-session-metadata-over-500-rejected.

Cause 4 of 7: clientToken idempotency is not implemented.
AWS: Smithy — StartBatchEvaluation is @idempotent and clientToken is the @idempotencyToken: replaying a spent token with the SAME parameters returns the EXISTING job (same batchEvaluationId), and replaying it with DIFFERENT parameters draws a refusal rather than a second job.
Emulator: both replays are accepted and start a NEW job (status 'PENDING', fresh batchEvaluationId).
Why: a client retrying a timed-out call creates duplicate evaluation jobs, double-publishing metrics and results.
Fix: StartBatchEvaluation's client-token bookkeeping.
Traces: bedrock-agentcore.start-batch-evaluation-client-token-replay-returns-existing-job, bedrock-agentcore.start-batch-evaluation-client-token-reused-with-other-parameters-rejected.

Cause 5 of 7: an endTime earlier than startTime answers a timestamp-parser failure instead of the range refusal.
AWS: recorded behavior only — the recorded refusal is a ValidationException naming the inverted range; AWS parses both timestamps successfully and then rejects the range.
Emulator: ValidationException 'invalid timestamp: failed to parse int' — the emulator cannot even parse the submitted timestamp (the same parser failure appears in StartRecommendation), so the message blames a parse that AWS performs fine.
Why: a client is told its timestamp is unparseable when the real defect is its range; the message is emulator prose AWS never emits.
Fix: the timestamp deserializer used by the evaluation input (accept the modelled timestamp form), then the time-range validation in StartBatchEvaluation.
Traces: bedrock-agentcore.batch-evaluation-time-range-ending-before-it-starts-rejected.

Cause 6 of 7: a started job discovers no sessions and never reaches a terminal status.
AWS: recorded behavior only — a started job reads the named log groups, counts the matching sessions into evaluationResults.totalNumberOfSessions, scores each discovered session with each evaluator, and settles in a terminal status; a filter (serviceNames, sessionIds, time range) narrows which sessions are counted; StopBatchEvaluation on a job that already completed is refused.
Emulator: GetBatchEvaluation stays at status 'PENDING' (or 'IN_PROGRESS') with evaluationResults all zero — totalNumberOfSessions 0 even when sessions were written to the named group — and never reaches a terminal status; a stopped job stays 'STOPPING'.
Why: every batch-evaluation consumer hangs: results, scores, per-filter counts and stop semantics are all unobservable, and a client polling for completion never finishes.
Fix: the batch-evaluation job engine — session discovery from the configured CloudWatch Logs source and the job status progression to a terminal state.
Traces: bedrock-agentcore.batch-evaluation-results-count-only-named-service-sessions, bedrock-agentcore.batch-evaluation-scores-each-discovered-session-with-each-evaluator, bedrock-agentcore.batch-evaluation-session-id-filter-evaluates-only-listed-session, bedrock-agentcore.batch-evaluation-session-ids-filter-counts-only-named-sessions, bedrock-agentcore.batch-evaluation-time-range-end-excludes-later-sessions, bedrock-agentcore.batch-evaluation-time-range-start-excludes-earlier-sessions, bedrock-agentcore.batch-evaluation-cloudwatch-time-range-kept-through-completion, bedrock-agentcore.stop-batch-evaluation-after-it-completes-on-its-own-rejected.

Cause 7 of 7: a complete turn is reported as missing its log event.
AWS: recorded behavior only — EvaluateTurn scores a complete turn and returns no errorCode for it; only the turn with no log event carries the missing-log-event error.
Emulator: the complete turn also carries errorCode 'LogEventMissingException'.
Why: a caller sees a scored turn flagged as failed, so per-turn error handling fires on healthy data.
Fix: the per-turn log-event lookup in the turn evaluation handler.
Traces: bedrock-agentcore.evaluate-turn-without-log-event-rejected-beside-scored-turn.

## Evidence
Cause 1 — "the start was accepted: 'sim2real_both_...'"; "the request was accepted, answering {'HTTPStatusCode': 202, ..., 'status': 'PENDING'}"; "the start was accepted and answered with status 'PENDING'".
Cause 2 — "a metrics namespace under AWS/ was accepted: status 'PENDING'".
Cause 3 — "the request was accepted, expected a refusal: {'HTTPStatusCode': 202, ... 'status': 'PENDING'}".
Cause 4 — "the start was accepted and began a job with status 'PENDING'" (token replay) and "a spent clientToken with other parameters was accepted".
Cause 5 — "StartBatchEvaluation with endTime before startTime answered ('ValidationException', 'invalid timestamp: failed to parse int')".
Cause 6 — "totalNumberOfSessions is 0; the named service wrote 2 sessions"; "the unfiltered evaluation counted 0 of 3 sessions"; "the batch evaluation finishing not reached; last read {... 'status': 'PENDING', 'evaluationResults': {'numberOfSessionsCompleted': 0, ..., 'totalNumberOfSessions': 0}}"; "the job still reads 'STOPPING'".
Cause 7 — "the complete turn carried errorCode 'LogEventMissingException'".

## Steps to Reproduce
1. StartBatchEvaluation with dataSourceConfig.cloudWatchLogs carrying both logGroupNames and logGroupNamePrefixes, then with neither (cause 1).
2. StartBatchEvaluation with outputConfig.cloudWatchConfig.metricsNamespace='AWS/<name>' (cause 2).
3. StartBatchEvaluation with evaluationMetadata.sessionMetadata of 501 entries (cause 3).
4. StartBatchEvaluation twice with the same clientToken — identical parameters, then changed parameters (cause 4).
5. StartBatchEvaluation with filterConfig timeRange endTime < startTime (cause 5).
6. Write agent session spans to a log group, StartBatchEvaluation over it, and poll GetBatchEvaluation (cause 6); StopBatchEvaluation a completed job.
7. Evaluate a session holding one complete turn and one turn with no log event (cause 7).
