Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-batch-transform-job-scores-csv-with-trained-model
Issue-Step: teardown#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-batch-transform-job-scores-csv-with-trained-model sagemaker-serverless-endpoint-listed sagemaker-training-job-listed-by-name-and-status
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DeleteTrialComponent|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 7483cdccd8e4d14d63b3b83ee4ebd3346fb36875

# SageMaker DeleteTrialComponent refuses an unassociated trial component with HTTP 400 instead of returning 200 TrialComponentArn

> _Note: this issue was identified against the code base at commit `7483cdccd8e4d14d63b3b83ee4ebd3346fb36875`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTrialComponent

## Description
Cause 1 of 1: DeleteTrialComponent on a trial component that SageMaker itself auto-created for a job (training job / batch-transform job / endpoint scenario) and that the caller never associated with any trial is refused instead of deleted, so every fixture's teardown cannot reclaim its lineage entities.

AWS: Smithy (sagemaker) DeleteTrialComponent takes exactly one required input member, TrialComponentName (target ExperimentEntityName, @length min 1 max 120, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,119}$), and returns DeleteTrialComponentResponse with TrialComponentArn (@pattern ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:experiment-trial-component/). It models exactly ONE error: ResourceNotFound (client, HTTP 400) — there is no ValidationException and no conflict error on this operation. Its documented precondition is only association with a TRIAL: "A trial component must be disassociated from all trials before the trial component can be deleted. To disassociate a trial component from a trial, call the DisassociateTrialComponent API." A component auto-created for a job submitted with no ExperimentConfig belongs to no trial, so AWS deletes it and answers HTTP 200 with the component's TrialComponentArn. The only legitimate 400 here is ResourceNotFound, whose message template is the fixed text "Could not find" plus the entity the request named — i.e. the variable part is the TrialComponentName/ARN taken from the request, nothing else.

Emulator: the same DeleteTrialComponent call answers HTTP 400 instead of 200 (replay detail: "status: expected 200, got 400"), on three independent fixtures' teardown. The refusal is the same precondition defect already recorded for this operation from the behavioral corpus, where the emulator answers Error.Code="ValidationException" with the wholly fixed message "Cannot delete entity with associations." — no part of that message is derived from the request or from state, and the component in question carries no trial association the caller could remove. That behavioral finding is filed as 20261228T140323Z-batch-the-sagemaker-training-service-job-s-auto.md (service batch, grounded in check batch.service-job-managed-execution-reaches-succeeded); it does NOT carry this wire corpus's replay key, which is why this divergence is filed here. Hypothesis: the emulator records an implicit trial/experiment association when it auto-creates a component for a job, and the delete precondition then treats that internal link as a caller-visible trial association.

Why: a client that follows the documented lifecycle — list the trial components for a job, delete each one, then delete the job — can never finish cleanup against the emulator. The delete is permanently refused, with an error class the operation does not even model, and there is nothing to disassociate because no trial exists. Cleanup loops either abort (as all three fixtures' teardown do) or retry forever, and the account accumulates undeletable lineage entities; a caller cannot distinguish this from a real association conflict because no modeled error describes it.

Fix: the DeleteTrialComponent handler's precondition check and the state that backs it, in the sagemaker service crate. It must refuse ONLY when the named component still has explicit trial associations, delete otherwise and return 200 with TrialComponentArn, and answer ResourceNotFound/400 when the named component does not exist; the auto-created component for a job carrying no ExperimentConfig must start with no trial association at all.

Traces: sagemaker-batch-transform-job-scores-csv-with-trained-model#teardown#19 (representative), sagemaker-serverless-endpoint-listed#teardown#19, sagemaker-training-job-listed-by-name-and-status#teardown#13 — all the same cluster (divergence_key service=sagemaker|DeleteTrialComponent|status=200->400|keys=status).

## Evidence
Expected (AWS, from the recorded response and the Smithy model): DeleteTrialComponent(TrialComponentName=<component auto-created for the fixture's job>) -> HTTP 200 with body {"TrialComponentArn": "arn:aws:sagemaker:<region>:<account>:experiment-trial-component/<name>"}. Only ResourceNotFound (HTTP 400) is modeled for this operation.
Actual (emulator, from replay): HTTP 400. Replay detail verbatim: "status: expected 200, got 400". Divergence key: service=sagemaker|DeleteTrialComponent|status=200->400|keys=status; verdict mismatch; affected_count 3.
Cluster members (fixture#step): sagemaker-batch-transform-job-scores-csv-with-trained-model#teardown#19, sagemaker-serverless-endpoint-listed#teardown#19, sagemaker-training-job-listed-by-name-and-status#teardown#13.
The error body the emulator returns for this precondition is recorded independently as Error.Code="ValidationException", Error.Message="Cannot delete entity with associations." (entirely fixed text; no request- or state-derived part), which is not a modeled error of DeleteTrialComponent at all.

## Steps to Reproduce
1. Replay fixture sagemaker-batch-transform-job-scores-csv-with-trained-model and let it run through to step teardown#19 (same cause reproduces at sagemaker-serverless-endpoint-listed#teardown#19 and sagemaker-training-job-listed-by-name-and-status#teardown#13).
2. Equivalently, by hand: create an execution role and an S3 output bucket, then create a SageMaker training job (or batch-transform job) with NO ExperimentConfig and wait for it to reach a terminal status.
3. sagemaker.list_trial_components(SourceArn=<the job's ARN>) -> one TrialComponentSummary; note its TrialComponentName.
4. sagemaker.delete_trial_component(TrialComponentName=<that name>).
5. Observe HTTP 400 from the emulator (ValidationException "Cannot delete entity with associations."); AWS answers HTTP 200 with TrialComponentArn because the component has no trial associations.
6. sagemaker.describe_trial_component(TrialComponentName=<that name>) still succeeds against the emulator, confirming the component was never deleted.
