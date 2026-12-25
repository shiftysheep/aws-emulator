Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.model-invocation-job-lifecycle bedrock.stop-terminated-model-invocation-job-is-an-idempotent-no-op
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.model-invocation-job-lifecycle|_batch_capable_model#5|AssertionError|raise AssertionError(
Issue-Key: bedrock.stop-terminated-model-invocation-job-is-an-idempotent-no-op|_batch_capable_model#5|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: a797f995f9c4d913f538f9ccc38e91d51b428ad6

# bedrock: the published foundation-model catalog offers no ACTIVE on-demand TEXT model that supports batch inference, so the whole CreateModelInvocationJob lifecycle is unreachable from discovery

> _Note: this issue was identified against the code base at commit `a797f995f9c4d913f538f9ccc38e91d51b428ad6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFoundationModels

## Description
One net-new root cause (1 of 1) on bedrock ListFoundationModels, which blocks both batch-inference lifecycle checks in this suite before either reaches CreateModelInvocationJob.

AWS: Smithy binds ListFoundationModels to GET /foundation-models with the narrowing members byOutputModality (ModelModality enum: EMBEDDING|IMAGE|TEXT) and byInferenceType (InferenceType enum: ON_DEMAND|PROVISIONED), answering 200 with modelSummaries (FoundationModelSummaryList). The model fixes the SHAPE of a summary only; WHICH models the catalog offers, each one's inferenceTypesSupported and each one's modelLifecycle.status are recorded behavior only. The recorded catalog offers, under byOutputModality=TEXT + byInferenceType=ON_DEMAND, at least one text model whose modelLifecycle.status is ACTIVE and which Amazon Bedrock accepts a batch inference job over — the Llama 3.1 Instruct models (meta.llama3-1-8b-instruct-v1:0, meta.llama3-1-70b-instruct-v1:0) and the Titan text models (amazon.titan-text-lite-v1, amazon.titan-text-express-v1) are the on-demand text entries batch inference is published for. Catalog membership, inference types and lifecycle status are fixed catalog constants, identical on every call in every environment, so they are a requirement and not an artifact of one run.

Emulator: answers 200, but the page that request returns contains NO entry that is simultaneously (a) in the catalog, (b) carrying ON_DEMAND in inferenceTypesSupported and TEXT in outputModalities, and (c) reporting modelLifecycle.status=ACTIVE, for any of the four batch-inference-capable on-demand text model ids above. The catalog the handler projects publishes the Llama 3.1 rows as deprecated (modelLifecycle.status=LEGACY) and as reachable only through a cross-region inference profile (so ON_DEMAND is absent from inferenceTypesSupported), and it does not publish the Titan text rows at all — they are carried as retired model ids instead of catalog rows. The result is that the filtered listing a batch client makes answers 200 with a page in which no model it can submit a batch job over is ACTIVE.

Why: ListFoundationModels is the discovery call a batch-inference client makes before it does anything else — pick an ACTIVE on-demand text model, write the JSONL records in that model's input schema, then CreateModelInvocationJob over it. Against the emulator that selection step has no answer, so the entire batch-inference surface (CreateModelInvocationJob, GetModelInvocationJob, StopModelInvocationJob and their Submitted->Validating->Scheduled->InProgress->Stopping->Stopped progression) is unreachable for any client that discovers its model rather than hard-coding one, and both lifecycle checks in this suite abort before their first control-plane write. Clients also read the wrong answer to the two questions the summary exists to answer for these models — whether the model is still in life, and whether it is offered on demand.

Fix: the ListFoundationModels handler's catalog state — the published per-model rows it projects summaries from — must offer the recorded on-demand text models with their recorded inferenceTypesSupported and modelLifecycle.status, rather than publishing the Llama 3.1 rows as legacy/inference-profile-only and omitting the Titan text rows. GetFoundationModel reports a model through the same projection, so the same rows fix both surfaces; no change to the filter conjunction in the handler is needed (it is correct), only to the data it filters.

Traces: bedrock.model-invocation-job-lifecycle and bedrock.stop-terminated-model-invocation-job-is-an-idempotent-no-op (cluster of 2). Code read while diagnosing: services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/list_foundation_models.rs:199-250 (the filter conjunction over store.foundation_models.models()), services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/state/foundation_models.rs:594-605 (LLAMA_3_1_8B built with deprecated(inference_profile_only(text_model(...)))), :1147-1152 (the Llama 3.1/3.3 rows in the catalog) and :2190-2211 (RETIRED_FOUNDATION_MODELS, which carries amazon.titan-text-lite-v1, amazon.titan-text-lite-v1:0:4k and amazon.titan-text-express-v1 instead of catalog rows).

Related but not covering this: open issue 20261219T092856Z-bedrock-foundation-model-catalog-membership-capability-blocks-and.md reports wire-corpus divergences in the same catalog (membership, capability blocks and lifecycle dates), and 20261218T052550Z-bedrock-listfoundationmodels-serves-an-emulator-authored-foundation-model--r2.md / 20261215T190448Z-bedrock-listfoundationmodels-catalog-body-diverges-membership-descriptions-lifecycle.md are neighbouring catalog issues. This replay reports both checks below as unowned, and none of those issues carries their replay keys, so the divergence is filed here with the behavioral checks it blocks.

## Evidence
Both failing checks abort in their shared helper _batch_capable_model(bedrock), which issues exactly one emulator call and then selects from its result:
  resp = bedrock.list_foundation_models(byOutputModality="TEXT", byInferenceType="ON_DEMAND")
  active = {m["modelId"]: m for m in resp["modelSummaries"] if m["modelLifecycle"]["status"] == "ACTIVE"}
  then looks for meta.llama3-1-8b-instruct-v1:0, meta.llama3-1-70b-instruct-v1:0, amazon.titan-text-lite-v1, amazon.titan-text-express-v1 in that dict.

  Expected: at least one of those four ids present in the filtered listing with modelLifecycle.status == "ACTIVE" (the helper then uses its modelArn for CreateModelInvocationJob).
  Actual:   none present — "AssertionError: none of the known batch-inference-capable on-demand text models (meta.llama3-*-instruct/amazon.titan-text-*) are ACTIVE in this account/region"
    - bedrock.model-invocation-job-lifecycle: check_bedrock_model_invocation_job_lifecycle.py line 28 -> _batch_capable_model, line 180.
    - bedrock.stop-terminated-model-invocation-job-is-an-idempotent-no-op: check_bedrock_stop_terminated_model_invocation_job_is_an_idempotent_no_op.py line 30 -> _batch_capable_model, line 189.

  The call itself answers 200 (no error, no stub, no 5xx) — the divergence is the CONTENT of the published catalog. In the checkout, the two Llama 3.1 rows are constructed as deprecated(inference_profile_only(text_model(...))), i.e. modelLifecycle.status=LEGACY and no ON_DEMAND in inferenceTypesSupported, and amazon.titan-text-lite-v1 / amazon.titan-text-express-v1 appear only in RETIRED_FOUNDATION_MODELS, so no catalog row is projected for them at all.

  Nothing in this evidence is per-run: catalog membership, inferenceTypesSupported and modelLifecycle.status are returned identically on every call, and the failure happens before any bucket, role, job name, ARN or timestamp is generated. Both checks fail identically and for the same single reason, which is why they are one cause.

## Steps to Reproduce
1. Call ListFoundationModels with byOutputModality=TEXT and byInferenceType=ON_DEMAND (GET /foundation-models?byOutputModality=TEXT&byInferenceType=ON_DEMAND). It answers 200.
2. Filter modelSummaries to the entries whose modelLifecycle.status == "ACTIVE".
3. Look for any of meta.llama3-1-8b-instruct-v1:0, meta.llama3-1-70b-instruct-v1:0, amazon.titan-text-lite-v1, amazon.titan-text-express-v1 among them.
   Expected: at least one is present and ACTIVE, and its modelArn can be submitted to CreateModelInvocationJob.
   Emulator: none is — the Llama 3.1 ids are listed only as LEGACY and without ON_DEMAND in inferenceTypesSupported, and the Titan text ids are not in the catalog at all.
4. Cross-check the read path: GetFoundationModel(modelIdentifier="meta.llama3-1-8b-instruct-v1:0") reports the same LEGACY lifecycle and inference types, and GetFoundationModel(modelIdentifier="amazon.titan-text-lite-v1") reports no catalog row, confirming the divergence is in the published rows rather than in the listing's filters.
5. Downstream consequence to re-check once the catalog is corrected: CreateModelInvocationJob(jobName=<unique>, roleArn=<role trusting bedrock.amazonaws.com with s3 access>, modelId=<the ACTIVE on-demand text model's ARN>, inputDataConfig=s3://<bucket>/batch-input.jsonl with 100 records in that model's input schema, outputDataConfig=s3://<bucket>/output/) must be accepted; GetModelInvocationJob must progress past Submitted/Validating/Scheduled to InProgress; StopModelInvocationJob must drive it to Stopped; and a second and third StopModelInvocationJob on the already-Stopped job must each answer 200 and leave the status Stopped.
