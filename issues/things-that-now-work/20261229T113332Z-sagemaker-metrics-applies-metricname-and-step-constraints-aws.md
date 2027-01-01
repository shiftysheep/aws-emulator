Issue-Source: trace-sweep-divergence
Issue-Trace: batch-put-metrics-empty-metric-data-list-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-put-metrics-empty-metric-data-list-rejected smm-get-metric-name-line-break-pattern smm-put-metric-name-length-bounds smm-put-step-below-range-stored
Issue-Shape-Id: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Key: sagemaker-metrics|BatchPutMetrics|4xx->5xx|$.message
Issue-Key: sagemaker-metrics|BatchPutMetrics|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: sagemaker-metrics|BatchPutMetrics|4xx->5xx|status
Issue-Key: sagemaker-metrics|BatchPutMetrics|2xx->2xx|$.Errors[*]
Issue-Key: sagemaker-metrics|BatchGetMetrics|2xx->2xx|$.MetricQueryResults[*].Message
Issue-Key: sagemaker-metrics|BatchGetMetrics|2xx->2xx|$.MetricQueryResults[*].MetricValues
Issue-Key: sagemaker-metrics|BatchGetMetrics|2xx->2xx|$.MetricQueryResults[*].Status
Issue-Key: sagemaker-metrics|BatchGetMetrics|2xx->2xx|$.MetricQueryResults[*].XAxisValues
Issue-Key: sagemaker-metrics|BatchGetMetrics|2xx->2xx|$.MetricQueryResults[*].MetricValues[*]
Issue-Key: sagemaker-metrics|BatchGetMetrics|2xx->2xx|$.MetricQueryResults[*].XAxisValues[*]
Issue-Finder-Service: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Trace-Services: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Commit: f60e2fcc266a10a5e790298b7bc604ba2cf53acd

# sagemaker-metrics applies MetricName and Step constraints AWS does not, and answers 500 for an empty MetricData

> _Note: this issue was identified against the code base at commit `f60e2fcc266a10a5e790298b7bc604ba2cf53acd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchPutMetrics

## Description
Six replay clusters (seven distinct faults) share one root defect: this service decides WHERE a modelled constraint of the SageMaker Metrics model is enforced, and it gets that placement wrong in both directions. It enforces per-item constraints (MetricName @length / @pattern, Step @range) that the recorded AWS wire shows are NOT enforced on the ingest or the read path of these partial-success batch APIs — so valid points are dropped and valid queries fail — while the one constraint AWS does enforce at the request boundary (MetricData @length min 1) is collapsed into this service's "carries no value" bucket and answered as an HTTP 500 internal failure instead of a 400 validation refusal. Seven causes follow; a fixer must close all of them.

Cause 1 of 7 — BatchPutMetrics with an EMPTY MetricData list answers 500 instead of 400 (fixture batch-put-metrics-empty-metric-data-list-rejected, step task#2).
AWS: Smithy (services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/smithy-model/com-amazonaws-sagemakermetrics-sagemakermetricsservice.json): BatchPutMetrics PUT /BatchPutMetrics code 200, errors [] (no modelled operation error); input member MetricData targets RawMetricDataList, @required, @length min 1 max 10. A list that is PRESENT but carries no element violates that modelled minimum, and the recording shows AWS refuses the call at the boundary: HTTP 400 with the lowercase body member `message` = "MetricData must contain at least 1 item." and a shaped x-amzn-errortype (the fixture does not assert which code, so it is '<shaped-not-asserted>'). The message's fixed text is the constraint-walk sentence "<member> must contain at least <n> item(s)."; its variable parts are the member name (MetricData) and the modelled minimum (1), both taken from the request's member and the model — no request value is echoed.
Emulator: answers HTTP 500 with x-amzn-errortype: InternalFailure and body message "Unhandled internal failure". crate::service::envelope::carries_no_value treats an empty list exactly like an absent or null member, and unset_member_refusal_for maps "MetricData" to Refusal::UnhandledInternalFailure, whose status() is 500 and code() is INTERNAL_FAILURE.
Why: a client gets a 5xx where AWS gives a terminal 4xx. Every AWS SDK retries a 500/InternalFailure with backoff, so a caller that sent an empty batch burns its whole retry budget and then surfaces a service outage instead of the "fix your request" validation error AWS returns; error-handling code keyed on ValidationException never runs.
Fix: the envelope's unset-member rules (crate::service::envelope) must distinguish a PRESENT-but-empty collection, which violates the member's modelled @length minimum and is a 400 validation refusal carrying the constraint sentence, from a member the request states no value for at all. Status, error code and message all change for that case.

Cause 2 of 7 — BatchPutMetrics rejects a MetricName containing a line break (fixture smm-get-metric-name-line-break-pattern, step setup#2).
AWS: MetricName carries @length 1..255 and @pattern ^.+$, but these are per-item values of a partial-success batch and the recording is authoritative for how they are judged: the recorded response is HTTP 200 with NO Errors entries at all for a batch whose points carry names containing a line break — AWS ingests them. Recorded behavior only; the model states no mapping of a per-point fault to a code, and PutMetricsErrorCode documents VALIDATION_ERROR as "The metric data failed validation." Hypothesis: AWS evaluates the name's expression such that a name containing a line break still satisfies it (the constraint rejects only a name with no character at all).
Emulator: answers 200 but with Errors[0] = {Code: VALIDATION_ERROR, MetricIndex: 0} and Errors[1] = {Code: VALIDATION_ERROR, MetricIndex: 1}, i.e. it rejects both points and stores nothing for them. crate::service::metric_name::violation returns Violation::Pattern for any name a find of ^.+$ does not admit — which excludes every name carrying a line break — and crate::ops::batch_put_metrics::fails_modelled_validation turns that into CODE_VALIDATION_ERROR.
Why: a training job whose metric names carry an embedded newline silently loses every data point against the emulator while real SageMaker stores them, so the series a client later charts is empty and no client-visible error distinguishes that from a job that reported nothing.
Fix: the MetricName constraint reading (crate::service::metric_name) and its use in the BatchPutMetrics per-point validation must admit the names the recording shows AWS ingests.

Cause 3 of 7 — BatchGetMetrics fails a query whose MetricName contains a line break (fixture smm-get-metric-name-line-break-pattern, step task#3).
AWS: BatchGetMetrics POST /BatchGetMetrics code 200, errors []; MetricQueryResult.Status is MetricQueryResultStatus (Complete | Truncated | InternalError | ValidationError) with an optional Message. The recording answers MetricQueryResults[1] with Status "Complete", MetricValues and XAxisValues populated (the series ingested in cause 2) and NO Message — the same line-break name reads its series back. Recorded behavior only.
Emulator: answers MetricQueryResults[1] with Status "ValidationError", Message "MetricName must satisfy regular expression pattern: .+", and both value lists absent. The read side applies the same reading at crate::ops::batch_get_metrics::evaluate (the metric_name::violation check that precedes any selection), returning failed(STATUS_VALIDATION_ERROR, violation.message()).
Why: a client reading back a metric it legitimately recorded gets a per-query validation failure instead of its data; dashboard and early-stopping logic that branches on Status == "Complete" never sees the series.
Fix: the query-name check in the BatchGetMetrics handler must use the corrected MetricName reading, so a name AWS admits selects its series instead of failing the query.

Cause 4 of 7 — BatchPutMetrics rejects a MetricName at the length boundary this fixture exercises (fixture smm-put-metric-name-length-bounds, step task#2; this cluster also covers cause 6).
AWS: MetricName @length 1..255, @pattern ^.+$; the recording answers HTTP 200 with NO Errors for a batch whose point at index 1 carries the long name this fixture exercises, i.e. the point is ingested (and cause 5 shows it is readable afterwards). Recorded behavior only — the model declares the bound but the recording shows this partial-success path does not reject on it. Hypothesis: AWS does not apply the name's @length as a per-point rejection in BatchPutMetrics, or applies it at a boundary higher than the emulator's character count.
Emulator: answers 200 with an extra Errors[0] = {Code: VALIDATION_ERROR, MetricIndex: 1} and stores nothing for that point — crate::service::metric_name::violation returns Violation::Length for any name past MAX_LENGTH = 255 characters, which fails_modelled_validation reports as CODE_VALIDATION_ERROR.
Why: a point AWS accepts is dropped, so the batch is reported as partially failed to a client that has no fault to fix, and the series is missing a value.
Fix: the MetricName length rule in crate::service::metric_name (its bound and whether it rejects at all on the ingest path) must match the behavior the recording shows.

Cause 5 of 7 — BatchGetMetrics fails a query carrying that same long MetricName (fixture smm-put-metric-name-length-bounds, step task#3).
AWS: the recording answers MetricQueryResults[0] with Status "Complete", XAxisValues and MetricValues carrying the point ingested in cause 4, and no Message. Recorded behavior only.
Emulator: answers Status "ValidationError" with Message "MetricName must have length less than or equal to 255" and both value lists absent; the replay polled 30 times and the series never appeared, because nothing was stored in cause 4 and the read side refuses the name anyway (crate::ops::batch_get_metrics::evaluate).
Why: the read path reports a caller fault for a name AWS serves, and does so even for names that WERE stored, so the divergence is not merely a consequence of the dropped write.
Fix: same reading as cause 3 — the query-name check must not fail a name AWS admits.

Cause 6 of 7 — BatchPutMetrics rejects a data point whose Step is below the modelled minimum (fixture smm-put-step-below-range-stored, step task#2; replayed as the second member of the cluster represented by smm-put-metric-name-length-bounds#task#2, so the same trace_ids token covers it).
AWS: RawMetricData.Step targets Step, an integer with @range min 0, and the member is optional. The recording nonetheless answers HTTP 200 with NO Errors for a batch whose point at index 1 carries a Step below that minimum, and cause 7 shows the point is stored and read back at that negative iteration. Recorded behavior only.
Emulator: answers 200 with an extra Errors[0] = {Code: VALIDATION_ERROR, MetricIndex: 1}; crate::ops::batch_put_metrics::fails_modelled_validation rejects any point whose step is below MIN_STEP = 0.
Why: a framework that reports a warm-up or pre-training iteration as a negative step loses that point entirely against the emulator while AWS keeps it.
Fix: the per-point Step judgement in the BatchPutMetrics handler (fails_modelled_validation / MIN_STEP) must not refuse a step the recording shows ingested.

Cause 7 of 7 — the negative-step point is missing from the series BatchGetMetrics serves (fixture smm-put-step-below-range-stored, step task#4).
AWS: the recording answers MetricQueryResults[0] with Status "Complete", XAxisValues listing the negative iteration ahead of the non-negative one and MetricValues carrying both points in that x-axis order — a series ordered by the iteration axis including iterations below zero.
Emulator: answers Complete with only the non-negative point (one XAxisValue and one MetricValue), and the replay polled 30 times without the second point ever appearing — the point was never stored (cause 6).
Why: a client charting an iteration axis sees a truncated series with its first iteration missing and no error anywhere telling it a point was dropped.
Fix: once the ingest side stores such a point, the read path's iteration-axis selection and ordering (crate::ops::batch_get_metrics, the Axis::IterationNumber position/filter path) must place a negative iteration in the series rather than excluding it.

Note on already-filed work: the open issue 20261226T193958Z-sagemaker-metrics-batchputmetrics-reports-validation-error-where-aws-reports-internal.md covers a DIFFERENT fault of the same handler (the code reported for a point AWS rejects as INTERNAL_ERROR). It does not cover any cause above: these are points and queries AWS does NOT reject at all, plus the boundary refusal of cause 1.

## Evidence
Replay of the simparity-wire-aws-v1 corpus against the emulator built from this checkout: 45 steps, 37 passed, 8 mismatched, score 82.2%, emulator_up true. All seven causes are mismatch clusters with empty stub_path and (except the one explicitly excluded below) empty owned_by.

Cause 1 — batch-put-metrics-empty-metric-data-list-rejected#task#2 (cluster key service=sagemaker-metrics|BatchPutMetrics|status=400->500|keys=$.message,$headers.x-amzn-errortype,status):
  status: expected 400, got 500
  $.message: expected 'MetricData must contain at least 1 item.', got 'Unhandled internal failure'
  $headers.x-amzn-errortype: expected '<shaped-not-asserted>', got 'InternalFailure'
  Source: services/.../src/service/envelope.rs — carries_no_value() (empty list == no value), unset_member_refusal_for() mapping "MetricData" => Refusal::UnhandledInternalFailure, Refusal::status() => 500, Refusal::code() => INTERNAL_FAILURE, UNHANDLED_INTERNAL_FAILURE = "Unhandled internal failure".

Cause 2 — smm-get-metric-name-line-break-pattern#setup#2 (status 200->200, keys $.Errors[0],$.Errors[1]):
  $.Errors[0]: extra (expected None, got {'Code': 'VALIDATION_ERROR', 'MetricIndex': 0})
  $.Errors[1]: extra (expected None, got {'Code': 'VALIDATION_ERROR', 'MetricIndex': 1})
  Source: services/.../src/service/metric_name.rs:88-99 (violation/admits, PATTERN "^.+$"), services/.../src/ops/batch_put_metrics.rs:246-249 (fails_modelled_validation) and :329-331 (errors.push(failure(CODE_VALIDATION_ERROR, index))). The module's own unit test at metric_name.rs:150-157 asserts a line break is a Pattern violation.

Cause 3 — smm-get-metric-name-line-break-pattern#task#3 (BatchGetMetrics, status 200->200):
  $.MetricQueryResults[1].Status: expected 'Complete', got 'ValidationError'
  $.MetricQueryResults[1].Message: expected None, got 'MetricName must satisfy regular expression pattern: .+'
  $.MetricQueryResults[1].MetricValues: missing (expected [0.9, 0.8], got None)
  $.MetricQueryResults[1].XAxisValues: missing (expected [0, 1], got None)
  Source: services/.../src/ops/batch_get_metrics.rs:541-545 (evaluate: metric_name::violation -> failed(STATUS_VALIDATION_ERROR, violation.message())); the sentence is metric_name.rs:70-73.

Cause 4 — smm-put-metric-name-length-bounds#task#2 (status 200->200, key $.Errors[0]; affected_count 2):
  $.Errors[0]: extra (expected None, got {'Code': 'VALIDATION_ERROR', 'MetricIndex': 1})
  Source: metric_name.rs:36 (MAX_LENGTH = 255) and :88-94 (Violation::Length), batch_put_metrics.rs:246-249.

Cause 5 — smm-put-metric-name-length-bounds#task#3 (BatchGetMetrics, status 200->200):
  $.MetricQueryResults[0].Status: expected 'Complete', got 'ValidationError'
  $.MetricQueryResults[0].Message: expected None, got 'MetricName must have length less than or equal to 255'
  $.MetricQueryResults[0].MetricValues: missing (expected [0.002], got None); poll: 0 item(s), not 1 after 30 attempt(s)
  $.MetricQueryResults[0].XAxisValues: missing (expected [0], got None)

Cause 6 — smm-put-step-below-range-stored#task#2, the second member of cause 4's cluster (identical response shape):
  $.Errors[0]: extra (expected None, got {'Code': 'VALIDATION_ERROR', 'MetricIndex': 1})
  Source: batch_put_metrics.rs:152 (MIN_STEP = 0) and :246-249 (raw.step.is_some_and(|step| step < MIN_STEP)).

Cause 7 — smm-put-step-below-range-stored#task#4 (BatchGetMetrics, status 200->200):
  $.MetricQueryResults[0].XAxisValues[0]: expected -1, got 0
  $.MetricQueryResults[0].XAxisValues[1]: missing (expected 0, got None)
  $.MetricQueryResults[0].MetricValues[0]: expected 0.61, got 0.72
  $.MetricQueryResults[0].MetricValues[1]: missing (expected 0.72, got None)
  $.MetricQueryResults[0].MetricValues: poll: 1 item(s), not 2 after 30 attempt(s)

Model evidence (smithy_query on services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/smithy-model/com-amazonaws-sagemakermetrics-sagemakermetricsservice.json): BatchPutMetrics PUT /BatchPutMetrics code 200, errors []; MetricData -> RawMetricDataList @length 1..10 @required; RawMetricData.MetricName -> MetricName @length 1..255 @pattern ^.+$ @required; RawMetricData.Step -> Step integer @range min 0; BatchGetMetrics POST /BatchGetMetrics code 200, errors []; MetricQueryResult.Status -> MetricQueryResultStatus [Complete, Truncated, InternalError, ValidationError]; PutMetricsErrorCode [METRIC_LIMIT_EXCEEDED, INTERNAL_ERROR, VALIDATION_ERROR, CONFLICT_ERROR].

Excluded as already owned: sagemaker-metrics-batch-put-metrics-structural-rejections#task#7 ($.Errors[0].Code VALIDATION_ERROR vs INTERNAL_ERROR) is owned by 20261226T193958Z-sagemaker-metrics-batchputmetrics-reports-validation-error-where-aws-reports-internal.md and is not filed here.

## Steps to Reproduce
1. Clone this repo, boot the emulator built from the checkout, and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus). 8 of 45 steps mismatch.
2. Cause 1: PUT /BatchPutMetrics with a valid TrialComponentName and "MetricData": [] (present, empty). The emulator answers HTTP 500, x-amzn-errortype: InternalFailure, body {"message":"Unhandled internal failure"}; AWS answers HTTP 400 with body message "MetricData must contain at least 1 item." — step batch-put-metrics-empty-metric-data-list-rejected#task#2.
3. Causes 2 and 3: PUT /BatchPutMetrics with data points whose MetricName contains a line break, then POST /BatchGetMetrics querying those names. The emulator returns Errors entries {VALIDATION_ERROR, MetricIndex 0/1} on the put and MetricQueryResults[1].Status "ValidationError" with Message "MetricName must satisfy regular expression pattern: .+" on the get; AWS returns no Errors and Status "Complete" with the ingested values — steps smm-get-metric-name-line-break-pattern#setup#2 and #task#3.
4. Causes 4 and 5: PUT /BatchPutMetrics with the long MetricName the length-bounds fixture exercises at index 1, then query it. The emulator rejects the point (Errors[0] = {VALIDATION_ERROR, MetricIndex 1}) and fails the query with "MetricName must have length less than or equal to 255"; AWS ingests it and answers Complete with MetricValues [0.002] — steps smm-put-metric-name-length-bounds#task#2 and #task#3.
5. Causes 6 and 7: PUT /BatchPutMetrics with a point whose Step is below 0, then read the series on the IterationNumber axis. The emulator rejects the point (Errors[0] = {VALIDATION_ERROR, MetricIndex 1}) and serves a one-point series (XAxisValues [0]); AWS stores it and serves XAxisValues [-1, 0] with MetricValues [0.61, 0.72] — steps smm-put-step-below-range-stored#task#2 and #task#4.
6. Re-replay all six clusters after the fix; every one must pass.
