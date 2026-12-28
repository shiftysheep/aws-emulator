Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.alarm-fractional-percentile-just-above-p100-is-stored-as-sent cloudwatch.composite-alarm-rule-grammar-and-suppressor-refusals-rejected cloudwatch.put-log-alarm-by-clause-five-fields-accepted-six-rejected cloudwatch.put-metric-alarm-metric-query-list-refusals-rejected cloudwatch.put-metric-alarm-unsupported-actions-and-shapes-rejected cloudwatch.put-metric-data-repeated-dimension-name-rejected
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch|PutMetricAlarm|InvalidParameterValue
Issue-Key: cloudwatch.composite-alarm-rule-grammar-and-suppressor-refusals-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected the put to be refused, but it succeeded: {result!r}")
Issue-Key: cloudwatch.put-log-alarm-by-clause-five-fields-accepted-six-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: cloudwatch.put-metric-alarm-metric-query-list-refusals-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected the put to be refused, but it succeeded: {result!r}")
Issue-Key: cloudwatch.put-metric-alarm-unsupported-actions-and-shapes-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the put to be refused, but it succeeded: {result!r}")
Issue-Key: cloudwatch.put-metric-data-repeated-dimension-name-rejected|_error#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# cloudwatch: alarm and metric-publish input validation is absent — 6 net-new causes (PutMetricAlarm, PutCompositeAlarm, PutLogAlarm, PutMetricData)

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMetricAlarm

## Description
Six net-new root causes, all in the input-validation layer of CloudWatch's alarm-write and metric-publish operations: requests AWS refuses with ValidationError/InvalidParameterValue are accepted with HTTP 200 (and the resource is created), and one request AWS accepts is refused. Each cause below is graded by one behavioral check; none is marked ALREADY FILED or OWNED by the replay.

Cause 1 of 6: PutMetricAlarm refuses a fractional percentile above p100.
AWS: ExtendedStatistic accepts fractional percentiles with more than two significant decimals above p100 — p100.99 and p100.01 are stored and DescribeAlarms returns ExtendedStatistic exactly as sent (with no Statistic member). Only the whole-number neighbour p101 is refused, with HTTP 400, code InvalidParameterValue and message "The value p101 for parameter ExtendedStatistic is not supported." (fixed text around the ExtendedStatistic value copied verbatim from the request). Smithy: PutMetricAlarm.ExtendedStatistic targets ExtendedStatistic (no modeled pattern); the accepted/refused split is recorded behavior only.
Emulator: PutMetricAlarm with ExtendedStatistic=p100.99 is refused with HTTP 400 InvalidParameterValue "The value p100.99 for parameter ExtendedStatistic is not supported.", so no alarm is created at all.
Why: a client that monitors a tail above p100 (a legal AWS percentile) cannot create its alarm; the refusal is indistinguishable from the genuine p101 refusal.
Fix: PutMetricAlarm's ExtendedStatistic validation — the percentile grammar must admit a fractional value above 100 and reject only whole numbers above 100.
Traces: cloudwatch.alarm-fractional-percentile-just-above-p100-is-stored-as-sent.

Cause 2 of 6: PutCompositeAlarm performs no AlarmRule grammar or suppressor validation.
AWS: PutCompositeAlarm refuses, with HTTP 400 and code ValidationError and leaving no composite alarm behind: a lower-case function — message "Error in AlarmRule [Unsupported token 'alarm' at char 0, must be: <enumerated token list>]" (fixed text, with the offending token and its character offset taken from the rule); a dangling AND — same template with token '<EOF>' and the offset being the rule's length; a 10240-character OR TRUE chain — "Error in AlarmRule [Rule expression is too complex and cannot be supported]"; a 10241-character rule — "1 validation error detected: Value '<rule>' at 'alarmRule' failed to satisfy constraint: Member must have length less than or equal to 10240" (the limit 10240 is the modeled @length max; the echoed rule comes from the request); ActionsSuppressorWaitPeriod without ActionsSuppressor — "ActionsSuppressorWaitPeriod requires an ActionSuppressor"; an SNS topic ARN as ActionsSuppressor — "ActionsSuppressor must be a valid CloudWatch Alarm ARN or an Alarm name"; a suppressor without ActionsSuppressorExtensionPeriod — "ActionsSuppressorExtensionPeriod must not be null". Smithy: PutCompositeAlarm.AlarmRule @length 1-10240, ActionsSuppressor targets AlarmArn @length 1-1600, ActionsSuppressorWaitPeriod/ActionsSuppressorExtensionPeriod SuppressorPeriod.
Emulator: the first case replayed (AlarmRule 'alarm("<child>")', a lower-case function) answers HTTP 200 with an empty body and creates the composite alarm; the check fails before the remaining six cases are reached, so the whole grammar/suppressor validation surface is unexercised and at least the grammar case is missing.
Why: a malformed alarm rule is stored as an alarm that can never evaluate, and a suppressor pointing at a non-alarm ARN is silently accepted, so a client's typo becomes a permanently broken alarm instead of a 400 at create time.
Fix: PutCompositeAlarm's AlarmRule parser and suppressor validation in the operation handler.
Traces: cloudwatch.composite-alarm-rule-grammar-and-suppressor-refusals-rejected.

Cause 3 of 6: PutLogAlarm does not cap the aggregation BY clause at 5 grouping fields.
AWS: the log alarm's ScheduledQueryConfiguration.AggregationExpression BY clause takes at most 5 grouping fields; 6 are refused with HTTP 400, code ValidationError and message "Invalid aggregation expression: BY clause supports a maximum of 5 grouping fields, found 6. Expression: count(*) by <field list>" — fixed text with the found count and the whole expression taken from the request — both for a new alarm and for an overwrite of an existing one, which is left unchanged.
Emulator: PutLogAlarm with a 6-field BY clause answers HTTP 200 and creates the alarm.
Why: a log alarm whose aggregation exceeds the service limit is accepted and will never produce the query results AWS would have refused at create time; an overwrite silently replaces a valid 5-field alarm.
Fix: PutLogAlarm's ScheduledQueryConfiguration validation (AggregationExpression BY-field count).
Traces: cloudwatch.put-log-alarm-by-clause-five-fields-accepted-six-rejected.

Cause 4 of 6: PutMetricAlarm does not validate the Metrics list.
AWS: PutMetricAlarm refuses each malformed Metrics list with HTTP 400 / ValidationError and creates no alarm: a query carrying both Expression and MetricStat — "The parameters MetricDataQuery Expression and MetricStat are mutually exclusive and you have specified both."; Stat 'Avg' and a duplicate Id — "Invalid metrics list"; an empty Metrics list — "Metrics list must contain at least one metric or expression"; Period 45 — "Period must be 10, 20, 30 or a multiple of 60"; a returned METRICS() expression — "Metrics expression that return multi time series are only allowed for MetricsInsights expression with an ORDER BY clause"; an ANOMALY_DETECTION_BAND whose ReturnData is false under ThresholdMetricId — "Metrics list must contain exactly one metric matching the ThresholdMetricId parameter"; an arn:aws:automate:<region>:ec2:stop action on a single Metrics Insights query — "Invalid use of EC2 action. An EC2 action can only be used if the alarm is monitoring an EC2 instance."; the same action on a two-query math alarm — "EC2 actions are not available for Metric Math monitors." (all messages fixed text; the Period/limit numbers are the modeled values). Smithy: PutMetricAlarm.Metrics targets MetricDataQueries; Period range min 1.
Emulator: the first case replayed (one query with both Expression 'SUM(METRICS())' and a MetricStat) answers HTTP 200 and creates the alarm, so no Metrics-list shape validation runs.
Why: structurally impossible alarms are created and sit in INSUFFICIENT_DATA forever instead of being refused, and a client cannot distinguish a malformed query from a valid one.
Fix: PutMetricAlarm's Metrics-list validation in the operation handler.
Traces: cloudwatch.put-metric-alarm-metric-query-list-refusals-rejected.

Cause 5 of 6: PutMetricAlarm does not validate alarm actions, limits, tag-propagation lists, Threshold presence or Namespace charset.
AWS: PutMetricAlarm refuses with HTTP 400 / ValidationError and leaves no alarm: an S3 bucket ARN in AlarmActions — "Unsupported AWS vendor s3" (the vendor segment is taken from the ARN); an Auto Scaling scalingPolicy ARN together with ThresholdMetricId — "autoscaling actions not supported when ThresholdMetricId is set"; 11 MetricStat queries — "Too many metrics in alarm, maximum is 10"; 11 expressions — "Too many expressions in alarm, maximum is 10"; ActionConfiguration.AlarmTagsPropagation carrying both IncludedTagKeys and ExcludedTagKeys — "IncludedTagKeys and ExcludedTagKeys cannot be specified in the same AlarmTagsPropagation"; a static comparison operator with no Threshold — "PutMetricAlarm request should have valid Threshold parameter"; a Namespace holding non-ASCII characters — "Namespace must not contain Non-ASCII characters." Smithy: AlarmActions targets ResourceList @length 0-5; Namespace @length 1-255 @pattern ^[^:] (the ASCII-only rule is recorded behavior only).
Emulator: the first case replayed (an S3 bucket ARN as the only AlarmAction) answers HTTP 200 and creates the alarm, so none of these refusals fire.
Why: an alarm is created with an action AWS can never invoke, or past the 10-metric/10-expression ceiling, so the failure surfaces at evaluation time (or never) instead of at the API call the client can handle.
Fix: PutMetricAlarm's action-ARN vendor check, metric/expression count limits, AlarmTagsPropagation list-exclusivity check, Threshold-required check and Namespace charset check.
Traces: cloudwatch.put-metric-alarm-unsupported-actions-and-shapes-rejected.

Cause 6 of 6: PutMetricData accepts a datum that names one dimension twice.
AWS: a MetricDatum whose Dimensions repeat a dimension Name is refused with HTTP 400, code InvalidParameterValue and message "No metric may specify the same dimension name twice." (entirely fixed text, no request value interpolated), and nothing is stored — neither GetMetricData nor ListMetrics ever shows the series. Smithy: PutMetricData models InvalidParameterValueException (awsQueryError InvalidParameterValue, HTTP 400); MetricDatum.Dimensions @length 0-30.
Emulator: PutMetricData with Dimensions [{Name: Environment, Value: local}, {Name: Environment, Value: prod}] answers HTTP 200.
Why: a client's duplicated dimension is silently ingested, producing series AWS would never hold, so metric math and ListMetrics inventories diverge from what the same code sees in AWS.
Fix: PutMetricData's per-datum dimension validation (reject a repeated dimension name before storing).
Traces: cloudwatch.put-metric-data-repeated-dimension-name-rejected.

## Evidence
Cause 1: expected PutMetricAlarm(ExtendedStatistic='p100.99') to succeed and DescribeAlarms to return ExtendedStatistic 'p100.99'; actual botocore.errorfactory.InvalidParameterValueException — (InvalidParameterValue) "The value p100.99 for parameter ExtendedStatistic is not supported." (check cloudwatch.alarm-fractional-percentile-just-above-p100-is-stored-as-sent).
Cause 2: expected (400, 'ValidationError', "Error in AlarmRule [Unsupported token 'alarm' at char 0, must be: ...]"); actual HTTP 200 with an empty body ({'ResponseMetadata': {'HTTPStatusCode': 200, ... 'content-length': '2'}}) and the composite alarm created (check cloudwatch.composite-alarm-rule-grammar-and-suppressor-refusals-rejected, assertion "expected the put to be refused, but it succeeded").
Cause 3: expected ('ValidationError', 'Invalid aggregation expression: BY clause supports a maximum of 5 grouping fields, found 6. Expression: count(*) by region, tier, shard, verb, status, zone'); actual HTTP 200 (check cloudwatch.put-log-alarm-by-clause-five-fields-accepted-six-rejected).
Cause 4: expected (400, 'ValidationError', 'The parameters MetricDataQuery Expression and MetricStat are mutually exclusive and you have specified both.'); actual HTTP 200 (check cloudwatch.put-metric-alarm-metric-query-list-refusals-rejected).
Cause 5: expected (400, 'ValidationError', 'Unsupported AWS vendor s3'); actual HTTP 200 (check cloudwatch.put-metric-alarm-unsupported-actions-and-shapes-rejected).
Cause 6: expected ('InvalidParameterValue', 'No metric may specify the same dimension name twice.'); actual HTTP 200 (check cloudwatch.put-metric-data-repeated-dimension-name-rejected).
Smithy references (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801): PutMetricAlarm input AlarmActions ResourceList @length 0-5, Namespace @length 1-255 @pattern ^[^:], Metrics MetricDataQueries, Period range min 1; PutCompositeAlarm.AlarmRule @length 1-10240, ActionsSuppressor AlarmArn @length 1-1600; PutLogAlarm.ScheduledQueryConfiguration required; PutMetricData errors InvalidParameterValueException/InvalidParameterCombinationException/MissingRequiredParameterException.

## Steps to Reproduce
1. Replay check cloudwatch.alarm-fractional-percentile-just-above-p100-is-stored-as-sent: PutMetricAlarm with ExtendedStatistic='p100.99' on a static-threshold alarm — the emulator refuses it; only 'p101' may be refused.
2. Replay cloudwatch.composite-alarm-rule-grammar-and-suppressor-refusals-rejected: PutCompositeAlarm with AlarmRule 'alarm("<existing-metric-alarm>")' — expect 400 ValidationError with the "Unsupported token 'alarm' at char 0" message and no composite alarm; the emulator answers 200 and stores it. The same check then exercises a dangling AND, a 10240-character OR TRUE chain, a 10241-character rule and the three suppressor cases.
3. Replay cloudwatch.put-log-alarm-by-clause-five-fields-accepted-six-rejected: PutLogAlarm with AggregationExpression 'count(*) by region, tier, shard, verb, status, zone'.
4. Replay cloudwatch.put-metric-alarm-metric-query-list-refusals-rejected: PutMetricAlarm with one MetricDataQuery carrying both Expression 'SUM(METRICS())' and a MetricStat.
5. Replay cloudwatch.put-metric-alarm-unsupported-actions-and-shapes-rejected: PutMetricAlarm with AlarmActions=['arn:aws:s3:::<bucket>'].
6. Replay cloudwatch.put-metric-data-repeated-dimension-name-rejected: PutMetricData with one datum whose Dimensions name 'Environment' twice.
