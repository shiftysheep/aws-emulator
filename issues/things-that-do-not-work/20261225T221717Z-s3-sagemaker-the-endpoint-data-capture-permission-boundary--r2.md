Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
Issue-Key: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative|_poll_for_objects#25|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: 2ee3d9702019ec4969c7215e1221dc5fc2f2545d

# s3__sagemaker: the endpoint data-capture permission-boundary scenario reaches no verdict — the two capture-enabled endpoints and their capture delivery never settle inside the replay budget

> _Note: this issue was identified against the code base at commit `2ee3d9702019ec4969c7215e1221dc5fc2f2545d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpoint

## Description
Cause 1 of 1: the DataCaptureConfig permission-boundary negative is killed at the 60 s replay budget with nothing graded — neither the endpoints coming up, nor the 200 inference, nor the presence/absence of capture objects in S3 is ever observed. Failing check: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative.

AWS: Smithy (com.amazonaws.sagemaker) — CreateEndpointConfig$DataCaptureConfig carries EnableCapture, InitialSamplingPercentage, DestinationS3Uri and CaptureOptions, and DescribeEndpoint$EndpointStatus is an enum whose creation walk ends at InService or Failed, so every accepted CreateEndpoint reaches a terminal status a poller can read. Recorded behavior: two endpoints created from identical configurations — one whose execution role holds s3:PutObject on the capture prefix, one whose role holds no grant on the capture bucket at all — BOTH reach InService (capture permission does not affect hosting); InvokeEndpoint answers HTTP 200 on both; capture objects appear under the granted endpoint's DestinationS3Uri prefix, and never appear under the ungranted endpoint's prefix.

Emulator: 'Check timed out after 60.0s'. The scenario does not get through endpoint bring-up and capture delivery inside the budget, so DescribeEndpoint never yields the terminal EndpointStatus the check polls for and ListObjectsV2 never yields the positive control's capture objects; every assertion after that point (inference 200, capture written for the granted role, nothing written for the ungranted role) is left ungraded. The capture write exists in the code path (sagemaker-runtime InvokeEndpoint -> crate::state::inference::serve -> sagemaker::state::capture_invocation, and the endpoint's in_service_at clock in services/service-com-amazonaws-sagemaker-sagemaker/src/ops/create_endpoint.rs), so what diverges is that the end-to-end deployment-plus-capture sequence never converges in the time a client has.

Why: a client that creates a capture-enabled endpoint and polls DescribeEndpoint for InService before invoking it hangs instead of getting a terminal status, and a client that relies on data capture for audit cannot observe either the capture objects it is entitled to or the absence AWS guarantees when the execution role lacks s3:PutObject — the permission boundary is simply unobservable.

Fix: the SageMaker endpoint bring-up clock and the data-capture by-product path — CreateEndpoint's status settle and the capture write that InvokeEndpoint performs for the deployment's DataCaptureConfig (service-com-amazonaws-sagemaker-sagemaker endpoint state and data_capture slice, plus the sagemaker-runtime inference path that calls it) — must converge within a client's read sequence, and must honour the execution role's S3 grant on the destination prefix.

Traces: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative (verdict: mismatch, 'Check timed out after 60.0s'). The sibling open issue 20261222T001752Z-s3-sagemaker-a-processing-job-whose-role-lacks.md describes the same shape of stall for CreateProcessingJob, but it does not carry this check's replay key and is not gated by it.

## Evidence
Expected (AWS): both capture-enabled endpoints reach DescribeEndpoint.EndpointStatus='InService'; InvokeEndpoint returns HTTP 200 on the endpoint whose role has no s3:PutObject on the capture bucket; ListObjectsV2 on <capture-bucket>/<prefix>/withwrite/ returns at least one capture object after the invocations, and ListObjectsV2 on <capture-bucket>/<prefix>/nowrite/ stays empty.
Actual (emulator): 'Check timed out after 60.0s' — the scenario reaches no verdict: no terminal EndpointStatus is observed inside the budget, the positive control's capture objects never appear, and none of the capture presence/absence assertions is evaluated.

## Steps to Reproduce
1. Create an artifacts bucket and upload a model tarball; create a separate capture bucket.
2. Create two SageMaker execution roles trusting sagemaker.amazonaws.com: 'nowrite' with only s3:GetObject on the artifact and no grant on the capture bucket, 'withwrite' with the same plus s3:PutObject on <capture-bucket>/<prefix>/*.
3. For each role, CreateModel, then CreateEndpointConfig with DataCaptureConfig {EnableCapture:true, InitialSamplingPercentage:100, DestinationS3Uri: s3://<capture-bucket>/<prefix>/<label>, CaptureOptions:[Input,Output]}, then CreateEndpoint.
4. Poll DescribeEndpoint on both until EndpointStatus is InService or Failed — on the emulator no terminal status is reached inside a client's budget.
5. InvokeEndpoint three times on each endpoint, then ListObjectsV2 under both capture prefixes and compare presence (withwrite) and absence (nowrite).
