Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.tuning-job-definition-without-training-image-rejected sagemaker.tuning-job-completes-once-target-objective-is-reached
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.tuning-job-definition-without-training-image-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: sagemaker.tuning-job-completes-once-target-objective-is-reached|run#18|AssertionError|assert len(kids) == 1, (
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 1781c76032057eb3a60d0d91d8df0dd6352207a2

# sagemaker: 2 net-new causes in hyperparameter tuning — a TrainingJobDefinition with no TrainingImage is accepted, and TuningJobCompletionCriteria.TargetObjectiveMetricValue is never honoured

> _Note: this issue was identified against the code base at commit `1781c76032057eb3a60d0d91d8df0dd6352207a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHyperParameterTuningJob

## Description
2 net-new causes in the SageMaker hyperparameter-tuning surface: one missing create-time refusal and one ignored completion criterion.

Cause 1 of 2: CreateHyperParameterTuningJob accepts a TrainingJobDefinition whose AlgorithmSpecification names neither TrainingImage nor AlgorithmName. Failing check: sagemaker.tuning-job-definition-without-training-image-rejected.
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): HyperParameterAlgorithmSpecification declares TrainingImage (AlgorithmImage, @length 0..255, @pattern .*) as OPTIONAL and AlgorithmName as optional, with only TrainingInputMode required — so the "one of the two must be there" rule is a handler rule, not a model constraint, and CreateHyperParameterTuningJob declares only ResourceInUse and ResourceLimitExceeded. Recorded behavior: a TrainingJobDefinition whose AlgorithmSpecification omits TrainingImage (and names no AlgorithmName) is refused synchronously with HTTP 400, code ValidationException and the message `TrainingImage can not be null.` — the whole string is fixed text (note the space in "can not" and the trailing period); it echoes no request value. The refused name is never created: DescribeHyperParameterTuningJob then answers ResourceNotFound with `Amazon SageMaker can't find a tuning job called <name>. Type another name.`, and ListHyperParameterTuningJobs(NameContains=<name>) does not list it.
Emulator: the call is ACCEPTED — HTTP 200 with a HyperParameterTuningJobArn and no error.
Why: a client that relies on AWS refusing an incomplete AlgorithmSpecification gets an accepted tuning job with no algorithm to run, and an account resource AWS would never have created; the only early signal for a dropped TrainingImage is gone.
Fix: CreateHyperParameterTuningJob's input validation must refuse a TrainingJobDefinition/TrainingJobDefinitions entry whose AlgorithmSpecification supplies neither TrainingImage nor AlgorithmName, with ValidationException and AWS's sentence, before any state is written.

Cause 2 of 2: HyperParameterTuningJobConfig.TuningJobCompletionCriteria.TargetObjectiveMetricValue is stored and echoed but never acted on. Failing check: sagemaker.tuning-job-completes-once-target-objective-is-reached.
AWS: Smithy: HyperParameterTuningJobConfig.TuningJobCompletionCriteria targets TuningJobCompletionCriteria, documented as "The job completion criteria", whose TargetObjectiveMetricValue is "The value of the objective metric". The model does not state the runtime effect, so the behavior is recorded behavior only: with Strategy Random, ResourceLimits.MaxParallelTrainingJobs 1 (sequential), TrainingJobEarlyStoppingType Off and TuningJobCompletionCriteria.TargetObjectiveMetricValue set, the tuning job STOPS launching training jobs as soon as one of them reaches the target — it ends HyperParameterTuningJobStatus Completed having launched exactly ONE training job even though ResourceLimits.MaxNumberOfTrainingJobs allowed more, that job is Completed with a FinalHyperParameterTuningJobObjectiveMetric meeting the target, and it is the job reported in BestTrainingJob.
Emulator: the tuning job runs its full MaxNumberOfTrainingJobs budget — it launched 3 training jobs one at a time where the first already met the target, so the completion criterion had no effect on scheduling. (The criterion does read back correctly on DescribeHyperParameterTuningJob.)
Why: TargetObjectiveMetricValue exists to cap cost: a client sets it so tuning stops at "good enough". Against the emulator every tuning job consumes its whole budget, so any flow that measures the number of child training jobs, or that asserts tuning halts early, observes the opposite of AWS, and cost/duration estimates built on the criterion are wrong.
Fix: honour TuningJobCompletionCriteria in the tuning job's scheduler/state machine — after each child training job is scored, compare its FinalHyperParameterTuningJobObjectiveMetric against TargetObjectiveMetricValue in the direction of HyperParameterTuningJobObjective.Type (Minimize: value <= target; Maximize: value >= target) and, when it is met, stop launching further training jobs and settle the tuning job as Completed with that job as BestTrainingJob.

Traces: the two failing checks listed in trace_ids.

## Evidence
Cause 1 — check sagemaker.tuning-job-definition-without-training-image-rejected, assertion at check line 16345:
  expected: ('ValidationException', 'TrainingImage can not be null.')
  actual:   the call SUCCEEDED — AssertionError: "expected a refusal, but the call succeeded: {'HyperParameterTuningJobArn': 'arn:aws:sagemaker:us-west-2:<account>:hyper-parameter-tuning-job/<name>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}".
  'TrainingImage can not be null.' is fixed text in full. The same check then asserts the refused name is neither describable (ResourceNotFound) nor listed.

Cause 2 — check sagemaker.tuning-job-completes-once-target-objective-is-reached, assertion at check line 16060:
  `assert len(kids) == 1` — AssertionError: "the tuning job launched 3 training jobs one at a time; the first reaching the target should stop it before any other of its 3".
  The request under test sets Strategy 'Random', ResourceLimits {MaxNumberOfTrainingJobs: 3, MaxParallelTrainingJobs: 1}, TrainingJobEarlyStoppingType 'Off' and TuningJobCompletionCriteria {TargetObjectiveMetricValue: <target>} against a Minimize objective. The job did reach Completed and DescribeHyperParameterTuningJob echoed the criterion correctly; the divergence is purely that 3 child training jobs were launched where AWS launches 1.

## Steps to Reproduce
Cause 1:
1. Create a bucket with train/ and validation/ CSV objects and an IAM role SageMaker may assume.
2. Call CreateHyperParameterTuningJob with a complete HyperParameterTuningJobConfig (Strategy, objective, ResourceLimits, ParameterRanges) and a TrainingJobDefinition whose AlgorithmSpecification is {TrainingInputMode: 'File'} only — no TrainingImage and no AlgorithmName.
3. Observe HTTP 200 with a HyperParameterTuningJobArn instead of HTTP 400 ValidationException 'TrainingImage can not be null.'
4. Call DescribeHyperParameterTuningJob and ListHyperParameterTuningJobs(NameContains=<that name>): AWS shows ResourceNotFound and no listing; the emulator shows the job.
5. Re-send the same request with AlgorithmSpecification.TrainingImage set to the Region's built-in XGBoost image — that request must be accepted.

Cause 2:
1. Same bucket/role setup.
2. Call CreateHyperParameterTuningJob with HyperParameterTuningJobConfig = {Strategy: 'Random', HyperParameterTuningJobObjective: {Type: 'Minimize', MetricName: 'validation:logloss'}, ResourceLimits: {MaxNumberOfTrainingJobs: 3, MaxParallelTrainingJobs: 1}, ParameterRanges: {ContinuousParameterRanges: [{Name: 'eta', MinValue: '0.2', MaxValue: '0.6', ScalingType: 'Linear'}]}, TrainingJobEarlyStoppingType: 'Off', TuningJobCompletionCriteria: {TargetObjectiveMetricValue: <a value the first training job will meet>}} and a TrainingJobDefinition naming the built-in XGBoost image.
3. Poll DescribeHyperParameterTuningJob until terminal; it reaches Completed.
4. Call ListTrainingJobsForHyperParameterTuningJob: the emulator lists 3 child training jobs; AWS lists exactly 1, the one whose FinalHyperParameterTuningJobObjectiveMetric meets the target, and that job is BestTrainingJob.
