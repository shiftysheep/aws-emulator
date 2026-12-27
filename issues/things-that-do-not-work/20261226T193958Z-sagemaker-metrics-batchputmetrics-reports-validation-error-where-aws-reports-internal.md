Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-metrics-batch-put-metrics-structural-rejections
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-metrics-batch-put-metrics-structural-rejections sagemaker-metrics-batch-put-validation-envelope
Issue-Shape-Id: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Key: sagemaker-metrics|BatchPutMetrics|2xx->2xx|$.Errors[*].Code
Issue-Finder-Service: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Trace-Services: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Commit: 337c830ccc14c3f99ee4cf69603bb52b50568004

# BatchPutMetrics reports VALIDATION_ERROR where AWS reports INTERNAL_ERROR for a rejected data point

> _Note: this issue was identified against the code base at commit `337c830ccc14c3f99ee4cf69603bb52b50568004`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchPutMetrics

## Description
Cause 1 of 1: the per-index error code BatchPutMetrics reports for a data point it could not ingest is classified wrongly for the rejection class these fixtures exercise (a structurally defective / non-measurement data point in an otherwise well-formed batch).

AWS: BatchPutMetrics is a partial-success batch API. Smithy (services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice): BatchPutMetrics PUT /BatchPutMetrics, success code 200, output BatchPutMetricsResponse.Errors (BatchPutMetricsErrorList, @length 1..10) of BatchPutMetricsError{Code: PutMetricsErrorCode, MetricIndex: Integer}; PutMetricsErrorCode values METRIC_LIMIT_EXCEEDED | INTERNAL_ERROR | VALIDATION_ERROR | CONFLICT_ERROR, documented respectively as "The maximum amount of metrics per resource is exceeded.", "An internal error occured.", "The metric data failed validation.", "Multiple requests attempted to modify the same data simultaneously.". RawMetricData requires MetricName (@length 1..255, @pattern ^.+$), Timestamp and Value (double), with Step @range min 0. The model declares no operation-level error and does not state which code each concrete rejection class earns, so for the class these steps exercise this is recorded behavior only: the recording answers HTTP 200 with Errors[0].Code = "INTERNAL_ERROR" (and the accompanying MetricIndex), i.e. the point is reported as a service-side ingestion failure, not as caller data that failed validation. Hypothesis: the point exercised here is one whose required Value is absent or not a parseable number, which AWS buckets under INTERNAL_ERROR rather than VALIDATION_ERROR.

Emulator: answers HTTP 200 with the right envelope and the right Errors cardinality, but Errors[0].Code = "VALIDATION_ERROR". The handler reaches that verdict in crate::ops::batch_put_metrics::fails_validation, which lumps every per-point fault it recognises (MetricName outside crate::service::metric_name::admits, Step below MIN_STEP, and a Value that is NaN — which the codec also produces for a quoted non-numeric value and for a point stating no Value at all) into CODE_VALIDATION_ERROR. Its module documentation goes further and asserts that "NOTHING a request can carry earns" INTERNAL_ERROR, reserving that code solely for an unreachable shared store; the recorded AWS response contradicts that premise, so the classification policy itself — not just one branch — is what diverges.

Why: a client branches on Errors[].Code. INTERNAL_ERROR is the retryable, service-side bucket ("An internal error occured.") while VALIDATION_ERROR is the terminal, caller-must-fix bucket ("The metric data failed validation."). Against the emulator a training job's metric reporter permanently drops a point that AWS tells it to retry, and conversely any client test asserting on the retryable bucket never sees it, so retry/backoff paths around metric ingestion are never exercised and are silently wrong when run against real SageMaker.

Fix: the per-index code mapping in the BatchPutMetrics handler — fails_validation and the CODE_* selection in the ingest loop (services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/batch_put_metrics.rs) — must distinguish the rejection class the recording reports as INTERNAL_ERROR from the genuine modelled-constraint violations that earn VALIDATION_ERROR, instead of collapsing all of them, and the module's stated rule that no request content can earn INTERNAL_ERROR must be corrected to match. Status (200), envelope and MetricIndex are already correct; only Code is wrong. No message text is involved — this error class travels inside a 200 body and carries no message member.

Traces: both failing steps are the same cluster of this one cause — sagemaker-metrics-batch-put-metrics-structural-rejections#task#7 (representative) and sagemaker-metrics-batch-put-validation-envelope#task#2.

## Evidence
Replay of fixture sagemaker-metrics-batch-put-metrics-structural-rejections, step task#7 (cluster key service=sagemaker-metrics|BatchPutMetrics|status=200->200|keys=$.Errors[0].Code):
  expected status 200, actual status 200 — status matches.
  $.Errors[0].Code: value_mismatch — expected 'INTERNAL_ERROR', got 'VALIDATION_ERROR'.
Same divergence at sagemaker-metrics-batch-put-validation-envelope#task#2 (affected_count 2).
Source in the checkout: services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/batch_put_metrics.rs:250-254 (fails_validation) and :322-324 (errors.push(failure(CODE_VALIDATION_ERROR, index))); the module doc at :67-71 states INTERNAL_ERROR is only ever emitted when the shared store is unreachable (:300-309).
Model evidence: smithy_query(query="shape", shape="PutMetricsErrorCode") -> [METRIC_LIMIT_EXCEEDED, INTERNAL_ERROR, VALIDATION_ERROR, CONFLICT_ERROR]; smithy_query(query="operation", operation="BatchPutMetrics") -> http PUT /BatchPutMetrics code 200, errors [] (no operation-level error), output Errors @length 1..10.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
2. Step sagemaker-metrics-batch-put-metrics-structural-rejections#task#7 issues PUT /BatchPutMetrics with a valid TrialComponentName and a MetricData batch containing the rejected data point.
3. Read the 200 response body: the emulator returns Errors[0].Code = "VALIDATION_ERROR"; the recorded AWS response returns Errors[0].Code = "INTERNAL_ERROR" at the same MetricIndex.
4. The same comparison at sagemaker-metrics-batch-put-validation-envelope#task#2 reproduces it.
