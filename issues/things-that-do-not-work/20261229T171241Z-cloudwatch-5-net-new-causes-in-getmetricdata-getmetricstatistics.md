Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.get-metric-data-max-datapoints-above-100800-rejected cloudwatch.get-metric-data-default-budget-pages-past-100800-requested-slots cloudwatch.leading-colon-namespace-read-by-get-metric-statistics-refused-by-get-metric-data cloudwatch.get-metric-statistics-start-equal-to-end-rejected cloudwatch.get-metric-data-connector-response-over-6-mb-rejected-as-internal-error
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.get-metric-data-max-datapoints-above-100800-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {result!r}")
Issue-Key: cloudwatch.get-metric-data-default-budget-pages-past-100800-requested-slots|run#10|AssertionError|assert time.monotonic() < deadline, f"the ten published points never became readable; last {ten!r}"
Issue-Key: cloudwatch.leading-colon-namespace-read-by-get-metric-statistics-refused-by-get-metric-data|_refusal#23|AssertionError|raise AssertionError(f"expected the read to be refused, but it succeeded: {result!r}")
Issue-Key: cloudwatch.get-metric-statistics-start-equal-to-end-rejected|run#11|AssertionError|assert refused == _EMPTY_WINDOW, (
Issue-Key: cloudwatch.get-metric-data-connector-response-over-6-mb-rejected-as-internal-error|run#29|AssertionError|assert messages == [("Lambda", "The Lambda function returned a response that is too large")], (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudwatch: 5 net-new causes in GetMetricData/GetMetricStatistics — the 100,800-datapoint budget is neither enforced nor paginated, the namespace ^[^:] pattern is unchecked, the empty-window refusal is misworded, and the LAMBDA 6 MB response message is wrong

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
Five net-new root causes in CloudWatch's metric-read surface. None of them is covered by an open issue; the LAMBDA-connector cause below is a cause the open issue 20261217T065200Z-cloudwatch-lambda-6-causes-in-the-getmetricdata-lambda.md does NOT carry (that issue covers the absent-function status, expression validation, the dropped-points wording and per-series assembly, but not the response-size limit).

Cause 1 of 5: GetMetricData does not enforce the MaxDatapoints ceiling of 100,800.
AWS: Smithy GetMetricData.MaxDatapoints targets GetMetricDataMaxDatapoints (integer, no modelled range) and is documented as "The maximum number of data points the request should return before paginating. If you omit this, the default of 100,800 is used." The recording shows a value above that ceiling is refused with HTTP 400, error code `ValidationError`, message `The parameter MaxDatapoints must be less than or equal to 100,800.\n` — the whole string is fixed text (including the trailing newline); the only variable part of this class of message is the parameter name, `MaxDatapoints`. No MetricDataResults are returned.
Emulator: MaxDatapoints=100801 is accepted and served with HTTP 200, returning the complete series (`{'MetricDataResults': [{'Id': 'g', ... 'StatusCode': 'Complete'}], ...}`).
Why: a client that relies on the ceiling to size its reads gets no signal that its request is out of range, so a request AWS would reject is silently honoured and the client's paging logic is never exercised.
Fix: input validation in the GetMetricData handler (the MaxDatapoints bound, raised as the service's ValidationError).
Traces: cloudwatch.get-metric-data-max-datapoints-above-100800-rejected

Cause 2 of 5: the default 100,800-requested-slot budget is not applied, and the points that do not fit are lost instead of being paginated.
AWS: recorded behavior only — with MaxDatapoints omitted (or set to the default 100,800), a GetMetricData page carries at most 100,800 requested slots. Ten queries at Period=1 over a three-hour window request 108,000 slots: AWS answers the first page with at least one series reporting StatusCode `PartialData` plus a `NextToken`, the final page reports `Complete` for every series, and the pages together deliver each published point exactly once. Nine such queries (97,200 slots) fit one page with no NextToken and every series `Complete`.
Emulator: of ten high-resolution points published in one PutMetricData call (StorageResolution=1, one metric each, each at its own second inside the window), the paged read returns data for exactly one series and nothing for the other nine — last read `{'s0': [], 's1': [], ..., 's8': [], 's9': [(<stamp>, 10.0)]}` — so the check never gets to grade PartialData/NextToken at all. Hypothesis: the handler clamps the response to a per-request slot budget without emitting a NextToken, dropping the series that do not fit rather than continuing them on a next page.
Why: a client reading many high-resolution series over a wide window silently loses datapoints — the response looks Complete-and-finished while most of the published data is simply absent, and no NextToken is offered to recover it.
Fix: the GetMetricData handler's datapoint-budget accounting and its NextToken/PartialData pagination path.
Traces: cloudwatch.get-metric-data-default-budget-pages-past-100800-requested-slots

Cause 3 of 5: GetMetricData does not enforce the namespace pattern, so a namespace beginning with a colon is read instead of refused.
AWS: Smithy Namespace is `@length(min:1,max:255)` with `@pattern("^[^:]")`, applied to MetricDataQuery -> MetricStat -> Metric.Namespace. A namespace that begins with ':' is refused by GetMetricData with error code `ValidationError` and the standard constraint message `1 validation error detected: Value at 'metricDataQueries.<n>.member.metricStat.metric.namespace' failed to satisfy constraint: Member must satisfy regular expression pattern: [^:].*` — fixed text apart from the member path, whose index `<n>` is the 1-based position of the offending query in the request. The same namespace stays storable, listable by ListMetrics and readable by GetMetricStatistics (whose own recorded read of it succeeds).
Emulator: the leading-colon namespace is served by GetMetricData with HTTP 200 and the datapoint (`{'MetricDataResults': [{'Id': 'q1', 'Label': 'ColonProbe-...', 'Values': [7.0], 'StatusCode': 'Complete'}]}`) instead of being refused.
Why: a client that depends on GetMetricData's validation to surface a malformed namespace sees the read succeed, so the asymmetry AWS has between the write/GetMetricStatistics path and the GetMetricData path is invisible and code written against the emulator breaks on AWS.
Fix: constraint validation of MetricDataQueries members in the GetMetricData handler (namespace pattern), reported as the service's standard constraint-violation ValidationError.
Traces: cloudwatch.leading-colon-namespace-read-by-get-metric-statistics-refused-by-get-metric-data

Cause 4 of 5: GetMetricStatistics refuses a zero-length window with the wrong error code and the wrong message.
AWS: GetMetricStatistics models InvalidParameterValueException (awsQueryError code `InvalidParameterValue`, HTTP 400). A request whose StartTime equals its EndTime holds no instant and is refused with code `InvalidParameterValue` and message `The parameter StartTime must be less than the parameter EndTime.` — entirely fixed text; the variable parts of this message class are the two parameter names.
Emulator: refuses with code `ValidationError` and message `The parameter StartTime must not equal parameter EndTime.\n` (a different code, a different sentence, and a trailing newline AWS does not send).
Why: a client branching on `InvalidParameterValue` (or matching AWS's message) does not recognise the refusal and treats a well-understood bad window as an unknown validation failure.
Fix: the GetMetricStatistics handler's time-window validation — classify it as InvalidParameterValueException and emit AWS's sentence.
Traces: cloudwatch.get-metric-statistics-start-equal-to-end-rejected

Cause 5 of 5: a LAMBDA() data-source answer larger than the 6 MB response limit reports the generic connector-error message instead of the too-large message.
AWS: recorded behavior only — a custom data source whose Lambda answer exceeds the 6 MB response limit comes back as a series with StatusCode `InternalError`, no Timestamps and no Values, carrying exactly one message `{Code: 'Lambda', Value: 'The Lambda function returned a response that is too large'}` (fixed text), while the same connector answering under the limit returns its Complete series.
Emulator: the status and the empty series are right, but the message is `{Code: 'Lambda', Value: 'The Lambda function returned an error'}` — the generic connector-failure text, which gives no indication the limit was the cause.
Why: a client cannot distinguish an oversized connector response (fix: return less data) from an arbitrary connector failure (fix: debug the function), because both render the same message.
Fix: the GetMetricData LAMBDA connector's response-size check and its message table.
Traces: cloudwatch.get-metric-data-connector-response-over-6-mb-rejected-as-internal-error

## Evidence
Cause 1 — AssertionError: expected a refusal, but the call returned {'MetricDataResults': [{'Id': 'g', 'Label': 'Gauge', 'Timestamps': [...], 'Values': [41.5], 'StatusCode': 'Complete', 'Messages': []}], 'Messages': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}. Expected ('ValidationError', 'The parameter MaxDatapoints must be less than or equal to 100,800.\n').
Cause 2 — AssertionError: the ten published points never became readable; last {'s0': [], 's1': [], 's2': [], 's3': [], 's4': [], 's5': [], 's6': [], 's7': [], 's8': [], 's9': [(<stamp>, 10.0)]} — expected one point per series s0..s9, delivered across a PartialData first page and a Complete final page.
Cause 3 — AssertionError: expected the read to be refused, but it succeeded: {'MetricDataResults': [{'Id': 'q1', 'Label': 'ColonProbe-<id>', 'Values': [7.0], 'StatusCode': 'Complete', 'Messages': []}], ... 'HTTPStatusCode': 200}. Expected ('ValidationError', "1 validation error detected: Value at 'metricDataQueries.1.member.metricStat.metric.namespace' failed to satisfy constraint: Member must satisfy regular expression pattern: [^:].*").
Cause 4 — AssertionError: a window with StartTime equal to EndTime answered ('ValidationError', 'The parameter StartTime must not equal parameter EndTime.\n'); expected ('InvalidParameterValue', 'The parameter StartTime must be less than the parameter EndTime.').
Cause 5 — AssertionError: messages on the series past 6 MB were [('Lambda', 'The Lambda function returned an error')]; expected [('Lambda', 'The Lambda function returned a response that is too large')].

## Steps to Reproduce
1. PutMetricData one datum, then GetMetricData for it with MaxDatapoints=100800 (served) and MaxDatapoints=100801 — AWS refuses the second with ValidationError 'The parameter MaxDatapoints must be less than or equal to 100,800.\n'; the emulator serves it 200.
2. PutMetricData ten StorageResolution=1 metrics (Slot0..Slot9), one point each inside the last minute; GetMetricData with ten MetricStat queries at Period=1 over a three-hour window, following NextToken — AWS returns a PartialData first page with a NextToken and every point once; the emulator returns one series' point and loses the other nine. Repeat with nine queries (97,200 slots): AWS fits one page, all Complete, no NextToken.
3. PutMetricData under a namespace beginning with ':'; read it with GetMetricStatistics (succeeds, as on AWS) and then with GetMetricData MetricStat on the same namespace — AWS refuses with the metricDataQueries.<n>...namespace pattern ValidationError; the emulator serves the datapoint.
4. GetMetricStatistics with StartTime == EndTime on a namespace/metric that has a datum — AWS: InvalidParameterValue 'The parameter StartTime must be less than the parameter EndTime.'
5. Create a Lambda connector that returns a MetricDataResults body padded past 6 MB, grant lambda.datasource.cloudwatch.amazonaws.com invoke, and GetMetricData with Expression LAMBDA("<fn>", 7000000) — AWS: StatusCode InternalError, no data, message ('Lambda', 'The Lambda function returned a response that is too large').
