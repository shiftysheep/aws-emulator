Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__lambda.lambda-data-source-naming-an-absent-function-answers-a-forbidden-series-rejected cloudwatch__lambda.alarm-on-lambda-data-source-breaches-above-threshold-twin-ok cloudwatch__lambda.lambda-data-source-line-feed-inside-a-quoted-argument-rejected cloudwatch__lambda.lambda-expression-line-feed-in-argument-rejected cloudwatch__lambda.lambda-expression-wildcard-qualifier-rejected cloudwatch__lambda.lambda-data-source-points-outside-the-requested-range-are-discarded-with-a-message cloudwatch__lambda.lambda-connector-partial-series-keep-their-status-and-messages
Issue-Key: cloudwatch__lambda.lambda-data-source-naming-an-absent-function-answers-a-forbidden-series-rejected|run#21|AssertionError|assert denied == [(None, "Forbidden", [], [], [("Forbidden", why)])], (
Issue-Key: cloudwatch__lambda.alarm-on-lambda-data-source-breaches-above-threshold-twin-ok|_settled_states#11|Timeout|time.sleep(2)
Issue-Key: cloudwatch__lambda.lambda-data-source-line-feed-inside-a-quoted-argument-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected GetMetricData to be refused, it answered {answer!r}")
Issue-Key: cloudwatch__lambda.lambda-expression-line-feed-in-argument-rejected|run#25|AssertionError|assert refused == ("ValidationError", "Error in expression 'echo': Invalid syntax"), (
Issue-Key: cloudwatch__lambda.lambda-expression-wildcard-qualifier-rejected|_refusal#26|AssertionError|raise AssertionError(f"expected the request to be refused, but it returned {answer!r}")
Issue-Key: cloudwatch__lambda.lambda-data-source-points-outside-the-requested-range-are-discarded-with-a-message|run#24|AssertionError|assert messages == [dropped], f"series messages {messages!r}, expected only {[dropped]!r}"
Issue-Key: cloudwatch__lambda.lambda-connector-partial-series-keep-their-status-and-messages|run#23|AssertionError|assert got[1] == want[1], f"complete series: expected {want[1]!r}, got {got[1]!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# cloudwatch__lambda: 6 causes in the GetMetricData LAMBDA data source — bad refusals, wrong per-series status/messages and wrong dropped-point text

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
Six net-new causes, all in CloudWatch's LAMBDA() metric-data source.

Cause 1 of 6: a LAMBDA() expression naming a function that does not exist answers an InternalError series instead of the forbidden-series answer AWS gives.
AWS: recorded behavior only — the series for a LAMBDA source whose function cannot be invoked is returned with the Forbidden status, not InternalError, and not with the generic message 'The Lambda function returned an error'.
Emulator: [('src', 'InternalError', [], [], [('Lambda', 'The Lambda function returned an error')])].
Fix: the GetMetricData LAMBDA connector's error classification.
Traces: cloudwatch__lambda.lambda-data-source-naming-an-absent-function-answers-a-forbidden-series-rejected

Cause 2 of 6: an alarm on a LAMBDA-sourced metric never breaches, so the check cannot finish.
AWS: recorded behavior only — a metric-math alarm whose data source is LAMBDA() transitions to ALARM once the source returns values above the threshold, and its healthy twin stays OK.
Emulator: the check ran to its 60 s budget with no transition. Hypothesis: the same connector path as cause 1 never produces a gradable series for the alarm evaluator.
Fix: the alarm evaluator's LAMBDA data-source path.
Traces: cloudwatch__lambda.alarm-on-lambda-data-source-breaches-above-threshold-twin-ok

Cause 3 of 6: a line feed inside a LAMBDA() argument is served instead of refused.
AWS: recorded behavior only — a raw line feed inside a quoted LAMBDA() argument (and inside a metric-math expression argument generally) is refused by GetMetricData validation; the emulator instead ran the expression and answered a Complete series.
Emulator: answered data — e.g. [{'Id': 'src', 'Label': 'north\nwing', ... 'StatusCode': 'Complete'}] and ('served', [('echo', '["north<id>\nsouth", "keep"]', 'Complete', ...)]).
Fix: metric-math/LAMBDA expression validation in the GetMetricData handler.
Traces: cloudwatch__lambda.lambda-data-source-line-feed-inside-a-quoted-argument-rejected; cloudwatch__lambda.lambda-expression-line-feed-in-argument-rejected

Cause 4 of 6: a wildcard qualifier in a LAMBDA() expression is not refused.
AWS: recorded behavior only — a LAMBDA() target carrying a wildcard qualifier is refused at validation; the emulator instead returned a series with StatusCode InternalError and message ('Lambda', 'The Lambda function returned an error').
Fix: the same expression validation.
Traces: cloudwatch__lambda.lambda-expression-wildcard-qualifier-rejected

Cause 5 of 6: the message for points dropped outside the requested range is worded wrongly.
AWS: the message is `One or more data points were dropped from the time series returned by the Lambda function as outside valid request range` (fixed text; Code 'Lambda').
Emulator: `One or more data points were dropped from the time series returned by the Lambda function as not aligned with request range and period`.
Fix: the LAMBDA connector's message table.
Traces: cloudwatch__lambda.lambda-data-source-points-outside-the-requested-range-are-discarded-with-a-message

Cause 6 of 6: a partial series' status and messages leak onto the sibling series that was complete.
AWS: recorded behavior only — each MetricDataResult keeps its own StatusCode and Messages; a connector that reports one shard offline marks only that series PartialData, and the whole series stays Complete with no Messages.
Emulator: the complete series came back as PartialData carrying the other series' message ('Shardedd5ea7ce981', 'backend shard offline').
Fix: per-series assembly in the GetMetricData response serializer.
Traces: cloudwatch__lambda.lambda-connector-partial-series-keep-their-status-and-messages

Why: dashboards and alarms built on LAMBDA()-sourced metrics read statuses, messages and refusals that AWS does not produce — a healthy series reads degraded, an invalid expression reads valid, and an alarm never fires.

## Evidence
Cause 1 — AssertionError: a LAMBDA naming a function that does not exist answered [('src', 'InternalError', [], [], [('Lambda', 'The Lambda function returned an error')])].
Cause 2 — Error: Check timed out after 60.0s.
Cause 3 — AssertionError: expected GetMetricData to be refused, it answered [{'Id': 'src', 'Label': 'north\nwing', ..., 'StatusCode': 'Complete', 'Messages': []}]; and AssertionError: a line feed inside a LAMBDA() argument answered ('served', [('echo', '["north<id>\\nsouth", "keep"]', 'Complete', ...)]).
Cause 4 — AssertionError: expected the request to be refused, but it returned [{'Id': 'tally', ..., 'StatusCode': 'InternalError', 'Messages': [{'Code': 'Lambda', 'Value': 'The Lambda function returned an error'}]}].
Cause 5 — AssertionError: series messages [('Lambda', 'One or more data points were dropped from the time series returned by the Lambda function as not aligned with request range and period')], expected only [('Lambda', 'One or more data points were dropped from the time series returned by the Lambda function as outside valid request range')].
Cause 6 — AssertionError: complete series: expected ('feed', 'whole', 'Complete', [...], [10.0, 20.0, 30.0], []), got ('feed', 'whole', 'PartialData', [...], [10.0, 20.0, 30.0], [('Shardedd5ea7ce981', 'backend shard offline')]).

## Steps to Reproduce
1. GetMetricData with a MetricDataQuery whose Expression is LAMBDA("<absent-function>") — AWS returns a Forbidden series.
2. PutMetricAlarm on a LAMBDA()-sourced metric math id with a threshold the connector exceeds; poll DescribeAlarms — AWS reaches ALARM.
3. GetMetricData with a LAMBDA() argument containing a raw \n — AWS refuses the request.
4. GetMetricData with a LAMBDA() target carrying a wildcard qualifier — AWS refuses the request.
5. Have the connector return points outside StartTime/EndTime and read Messages — AWS: '... as outside valid request range'.
6. Ask for two series where only one is partial and read both StatusCode/Messages — AWS keeps them per-series.
