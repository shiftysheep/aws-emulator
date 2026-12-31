Issue-Source: trace-sweep-divergence
Issue-Trace: get-metric-data-namespace-leading-colon-refused-inner-colon-accepted
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-metric-data-namespace-leading-colon-refused-inner-colon-accepted get-metric-data-query-account-id-length-bounds
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch|GetMetricData|4xx->2xx|$.__type
Issue-Key: cloudwatch|GetMetricData|4xx->2xx|$.message
Issue-Key: cloudwatch|GetMetricData|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: cloudwatch|GetMetricData|4xx->2xx|status
Issue-Key: cloudwatch|GetMetricData|2xx->2xx|$.MetricDataResults[*].Label
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# GetMetricData accepts colon-prefixed namespace and omits result Label

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
TWO causes in GetMetricData on the CloudWatch emulator (replay service token: cloudwatch): one input constraint is not enforced, and one output member is not emitted.

Cause 1 of 2: a namespace beginning with ':' is accepted instead of refused.
AWS: Smithy: Namespace carries @pattern ^[^:] (@length 1..255), and it is reached here through MetricDataQueries -> MetricStat -> Metric.Namespace. A namespace whose FIRST character is a colon violates it (a colon elsewhere in the namespace is legal - the sibling step in this fixture records an inner colon being accepted). AWS refuses with HTTP 400, header x-amzn-query-error: ValidationError;Sender, body __type com.amazon.coral.validate#ValidationException and message "1 validation error detected: Value at 'metricDataQueries.1.member.metricStat.metric.namespace' failed to satisfy constraint: Member must satisfy regular expression pattern: [^:].*". Fixed text of that message: "<n> validation error(s) detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"; the variable parts are the error count, the member path derived from the offending request member (here the 1-based index into MetricDataQueries plus the nested member names, lower-camel as the query protocol reports them) and the pattern text - the index '1' and the path in the recording are this request's values, not literals.
Emulator: answers HTTP 200 with a normal GetMetricData result - no status, no __type, no message, no x-amzn-query-error header.
Why: a client that relies on CloudWatch to reject a malformed namespace gets a success for data it never stored under a legal namespace; the bad namespace is silently adopted, so validation bugs in the caller surface only against real AWS.
Fix: GetMetricData input validation (the MetricDataQueries/MetricStat/Metric namespace constraint check) in the GetMetricData handler, plus the query-protocol ValidationException serializer that must set the 400, __type and x-amzn-query-error header.
Traces: get-metric-data-namespace-leading-colon-refused-inner-colon-accepted#task#2.

Cause 2 of 2: MetricDataResult.Label is omitted.
AWS: Smithy: MetricDataResult.Label, documented as "The human-readable label associated with the data." AWS always returns Label for every MetricDataResult - the query's own Label when the request supplies one, otherwise a label derived from the metric (its name). In the recording the expected label is 'BoundProbe' (the request's value; the literal string is this fixture's example, the requirement is that the member is present and carries the query's/metric's label).
Emulator: answers HTTP 200 with the MetricDataResult present but Label missing entirely ($.MetricDataResults[0].Label: missing, expected 'BoundProbe', got None).
Why: callers that render or key graph series by Label (the console flow, any charting client) get an unlabeled series and cannot map a result back to the metric that produced it.
Fix: the GetMetricData response builder / serializer, which must populate MetricDataResult.Label from the query's Label or the metric name.
Traces: get-metric-data-query-account-id-length-bounds#task#2.

Note: a third GetMetricData divergence in this corpus (the empty ValidationException message on the invalid-next-token path) is already owned by the open issue 20261102T112036Z-monitoring-cloudwatch-validationexception-messages-drop-the-offending-value-and.md and is deliberately not duplicated here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (service=cloudwatch):

1) GetMetricData, get-metric-data-namespace-leading-colon-refused-inner-colon-accepted#task#2 - status: expected 400, got 200; $.__type: missing (expected 'com.amazon.coral.validate#ValidationException'); $.message: missing (expected "1 validation error detected: Value at 'metricDataQueries.1.member.metricStat.metric.namespace' failed to satisfy constraint: Member must satisfy regular expression pattern: [^:].*"); $headers.x-amzn-query-error: missing (expected 'ValidationError;Sender'). Smithy constraint: Namespace @pattern ^[^:].
2) GetMetricData, get-metric-data-query-account-id-length-bounds#task#2 - status 200 as expected, but $.MetricDataResults[0].Label: missing (expected 'BoundProbe', got None). Smithy: MetricDataResult.Label, "The human-readable label associated with the data."

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay get-metric-data-namespace-leading-colon-refused-inner-colon-accepted#task#2 - call GetMetricData with MetricDataQueries[0].MetricStat.Metric.Namespace starting with ':' and observe 200 instead of a 400 ValidationException (the fixture's other step shows an inner colon must still be accepted).
3. Cause 2: replay get-metric-data-query-account-id-length-bounds#task#2 - call GetMetricData for a metric whose query carries a label and inspect MetricDataResults[0].Label, which the emulator omits.
