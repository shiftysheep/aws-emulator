Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.service-job-managed-execution-reaches-succeeded
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: sagemaker|DeleteTrialComponent|ValidationException
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 94cf1e890dac329945d8b22dacccba0af04b1301

# batch: the SAGEMAKER_TRAINING service job's auto-created trial component cannot be deleted — DeleteTrialComponent answers ValidationException "Cannot delete entity with associations"

> _Note: this issue was identified against the code base at commit `94cf1e890dac329945d8b22dacccba0af04b1301`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTrialComponent

## Description
Cause 1 of 1 — the trial component SageMaker auto-creates for a training job that Batch launched on behalf of a SAGEMAKER_TRAINING service job is refused deletion, so the service-job scenario cannot complete and its artifacts cannot be reclaimed. Failing check id: batch.service-job-managed-execution-reaches-succeeded.

AWS: Smithy (sagemaker) DeleteTrialComponent models exactly one error, ResourceNotFound (client, HTTP 400); there is no ValidationException on this operation. Its documentation states the only precondition: "Deletes the specified trial component. A trial component must be disassociated from all trials before the trial component can be deleted. To disassociate a trial component from a trial, call the DisassociateTrialComponent API." A training job created with no ExperimentConfig — which is what Batch's SAGEMAKER_TRAINING service-job orchestration submits here — produces a trial component that is listed by ListTrialComponents(SourceArn=<TrainingJobArn>) and belongs to NO trial, so DeleteTrialComponent on it is a plain success returning TrialComponentArn. AWS reserves the "Cannot delete entity with associations" ValidationException for a component that still has trial associations.

Emulator: after the service job reaches SUCCEEDED and reports its TrainingJobArn attempt, ListTrialComponents(SourceArn=<TrainingJobArn>) returns a component, and DeleteTrialComponent(TrialComponentName=<that name>) is refused with HTTP 400 ValidationException and the message "Cannot delete entity with associations." — fixed text with no variable part; the component was never associated with any trial by the caller. Replay output: `botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the DeleteTrialComponent operation: Cannot delete entity with associations.` The check fails there (it only swallows already-absent answers), so the SUCCEEDED service job's artifacts are left behind.

Why: a client that follows the documented lifecycle (list the components for a training job, delete each, then DeleteTrainingJob) can never delete a Batch/SageMaker training artifact against the emulator: the delete is permanently refused with an error the operation does not even model, and a caller has nothing to disassociate because the component has no trial. Cleanup loops either abort (as here) or spin forever, and accounts accumulate undeletable entities.

Fix: the DeleteTrialComponent handler's precondition in the sagemaker crate — it must refuse only when the named component still has trial associations, and otherwise delete and return TrialComponentArn — together with whatever creates the implicit trial/trial-component association for a training job that carried no ExperimentConfig (an auto-created component must start unassociated). The error class is wrong too: a genuine association refusal on this operation is not a modeled error of DeleteTrialComponent, and an absent component must be ResourceNotFound/400. Related but distinct open issue, which covers AssociateTrialComponent answering NotImplemented and not this refusal: 20261022T210606Z-sagemaker-associatetrialcomponent-deletenotebookinstance-createpipeline-from-s3-answer-notimplemented.md.

Traces: batch.service-job-managed-execution-reaches-succeeded (the terminal DescribeServiceJob read and the SUCCEEDED assertion passed; the failure is the artifact delete that follows).

## Evidence
Expected (AWS): DeleteTrialComponent(TrialComponentName=<component listed for the training job>) -> HTTP 200 with {"TrialComponentArn": "arn:aws:sagemaker:<region>:<account>:experiment-trial-component/<name>"}, because the auto-created component has no trial associations. Only ResourceNotFound (400) is modeled for this operation.
Actual (emulator): HTTP 400, Error.Code="ValidationException", Error.Message="Cannot delete entity with associations." (entire message is fixed emulator text; nothing in it comes from the request or state). Raised as `botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the DeleteTrialComponent operation: Cannot delete entity with associations.` in check batch.service-job-managed-execution-reaches-succeeded, at the post-SUCCEEDED artifact cleanup (list_trial_components(SourceArn=<TrainingJobArn>) -> delete_trial_component(TrialComponentName=...)).

## Steps to Reproduce
1. Create an IAM role trusted by sagemaker.amazonaws.com and an S3 output bucket.
2. batch.create_scheduling_policy, then batch.create_service_environment(serviceEnvironmentType="SAGEMAKER_TRAINING", capacityLimits=[{maxCapacity:1, capacityUnit:"ml.m5.large"}]) and wait for status VALID.
3. batch.create_job_queue(jobQueueType="SAGEMAKER_TRAINING", serviceEnvironmentOrder=[...]) and batch.create_quota_share(...); wait for VALID.
4. batch.submit_service_job(serviceJobType="SAGEMAKER_TRAINING", serviceRequestPayload=<CreateTrainingJob payload with no ExperimentConfig>) and poll describe_service_job until SUCCEEDED; read the attempt's serviceResourceId of name TrainingJobArn.
5. sagemaker.list_trial_components(SourceArn=<that TrainingJobArn>) -> one TrialComponentSummary.
6. sagemaker.delete_trial_component(TrialComponentName=<that name>) -> emulator answers 400 ValidationException "Cannot delete entity with associations."; AWS answers 200 with TrialComponentArn.
