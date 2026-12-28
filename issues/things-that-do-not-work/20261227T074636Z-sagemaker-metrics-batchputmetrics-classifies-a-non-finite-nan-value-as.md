Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker-metrics.batch-put-metrics-invalid-value-rejected
Issue-Shape-Id: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Key: sagemaker-metrics.batch-put-metrics-invalid-value-rejected|run#6|AssertionError|assert errors.get(1) == "INTERNAL_ERROR", f"expected INTERNAL_ERROR at index 1, errors={errors!r}"
Issue-Finder-Service: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Trace-Services: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# BatchPutMetrics classifies a non-finite (NaN) Value as VALIDATION_ERROR where AWS reports INTERNAL_ERROR

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchPutMetrics

## Description
Cause 1 of 1: BatchPutMetrics assigns the wrong per-index PutMetricsErrorCode to a RawMetricData item whose required Value is not a finite number (NaN), inside an otherwise well-formed, partially-successful batch. Failing check: sagemaker-metrics.batch-put-metrics-invalid-value-rejected.

Related open issue: 20261226T193958Z-sagemaker-metrics-batchputmetrics-reports-validation-error-where-aws-reports-internal.md describes the same misclassification from the WIRE corpus (fixtures sagemaker-metrics-batch-put-metrics-structural-rejections#task#7 and sagemaker-metrics-batch-put-validation-envelope#task#2). This behavioral check is a third, independent grounding of it and is not carried by that issue's replay key, so it is filed here; a fixer closing both should re-replay this check id too.

AWS: BatchPutMetrics is a partial-success batch API. Smithy (services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice): BatchPutMetrics -> HTTP 200, output BatchPutMetricsResponse.Errors (BatchPutMetricsErrorList, @length 1..10) of BatchPutMetricsError{Code: PutMetricsErrorCode, MetricIndex: Integer}; PutMetricsErrorCode = METRIC_LIMIT_EXCEEDED | INTERNAL_ERROR | VALIDATION_ERROR | CONFLICT_ERROR, documented as "The maximum amount of metrics per resource is exceeded." / "An internal error occured." / "The metric data failed validation." / "Multiple requests attempted to modify the same data simultaneously.". RawMetricData requires MetricName (@length 1..255, @pattern ^.+$), Timestamp and Value (double); Step @range min 0. The model declares no operation-level error and does not state which concrete rejection class earns which code, so for a non-finite Value this is recorded behavior only: AWS answers HTTP 200 and reports Errors[*] with Code = "INTERNAL_ERROR" at the MetricIndex of the offending point, while the sibling valid point at the other index is still ingested and remains queryable through BatchGetMetrics. Hypothesis: a NaN/non-parseable double survives request validation and fails at ingestion time, so AWS buckets it as a service-side ingestion failure rather than as caller data that failed validation. No message text is involved: this error class travels inside a 200 body and BatchPutMetricsError carries no message member.

Emulator: answers HTTP 200 with the correct envelope, the correct Errors cardinality and the correct MetricIndex, but reports Code = "VALIDATION_ERROR" for the NaN point (replay: errors={1: 'VALIDATION_ERROR'}, expected INTERNAL_ERROR at index 1). The handler collapses every per-point fault it recognises -- MetricName outside the admitted pattern, Step below the minimum, and a Value that is NaN -- into the VALIDATION_ERROR bucket, and its module documentation states as policy that no request content can ever earn INTERNAL_ERROR. The recorded AWS behavior contradicts that premise, so the classification policy itself, not just one branch, diverges. The rest of the check passes: the valid sibling item is persisted and returned by BatchGetMetrics, and the rejected point never becomes queryable.

Why: a client branches on Errors[].Code. INTERNAL_ERROR is the retryable, service-side bucket; VALIDATION_ERROR is the terminal, caller-must-fix bucket. Against the emulator a training-job metric reporter permanently drops a point that real SageMaker tells it to retry, and any test asserting the retryable bucket never sees it, so retry/backoff paths around metric ingestion are never exercised and silently misbehave against real AWS.

Fix: the per-index code selection in the BatchPutMetrics handler (its validation predicate and the CODE_* chosen in the ingest loop, services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/batch_put_metrics.rs) must separate the non-finite-Value / unparseable-measurement rejection class, which earns INTERNAL_ERROR, from genuine modelled-constraint violations (MetricName pattern/length, Step range), which earn VALIDATION_ERROR; the module's stated rule that no request content can earn INTERNAL_ERROR must be corrected. Status, envelope, MetricIndex and the partial-success semantics are already correct; only Code is wrong.

Traces: sagemaker-metrics.batch-put-metrics-invalid-value-rejected.

## Evidence
Behavioral check sagemaker-metrics.batch-put-metrics-invalid-value-rejected (group: overly-permissive, axis:rejection):
  BatchPutMetrics(TrialComponentName=<tc>, MetricData=[{MetricName:"ok-metric", Timestamp:<now>, Step:0, Value:1.0}, {MetricName:"bad-metric", Timestamp:<now>, Step:0, Value:NaN}])
  expected: HTTP 200, Errors contains {MetricIndex:1, Code:"INTERNAL_ERROR"} and no entry for index 0.
  actual:   HTTP 200, errors={1: 'VALIDATION_ERROR'} -> AssertionError: expected INTERNAL_ERROR at index 1, errors={1: 'VALIDATION_ERROR'}.
  Index 0 correctly absent from Errors; the ok-metric point is persisted and BatchGetMetrics returns value 1.0, and bad-metric yields no persisted values. Only the Code enum value diverges.
Model evidence: smithy_query(shape="PutMetricsErrorCode") -> [METRIC_LIMIT_EXCEEDED, INTERNAL_ERROR, VALIDATION_ERROR, CONFLICT_ERROR]; smithy_query(shape="RawMetricData") -> Value required, target Double; BatchPutMetricsError has only Code and MetricIndex (no message member).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 suite (check sagemaker-metrics.batch-put-metrics-invalid-value-rejected).
2. CreateTrialComponent via sagemaker to obtain a TrialComponentName/ARN.
3. Call BatchPutMetrics with two items: index 0 a valid point (Value 1.0) and index 1 a point whose Value is NaN.
4. Inspect the 200 response body: the emulator returns Errors[{MetricIndex:1, Code:"VALIDATION_ERROR"}]; AWS returns Code "INTERNAL_ERROR" at the same MetricIndex.
5. BatchGetMetrics for ok-metric returns the persisted 1.0 and for bad-metric returns no values in both cases, confirming only the error classification diverges.
