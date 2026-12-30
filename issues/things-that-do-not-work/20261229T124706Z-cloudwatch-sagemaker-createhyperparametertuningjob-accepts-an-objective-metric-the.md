Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__sagemaker.tuning-objective-unknown-to-builtin-algorithm-rejected
Issue-Key: cloudwatch__sagemaker.tuning-objective-unknown-to-builtin-algorithm-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 1781c76032057eb3a60d0d91d8df0dd6352207a2

# cloudwatch__sagemaker: CreateHyperParameterTuningJob accepts an objective metric the named built-in algorithm never emits

> _Note: this issue was identified against the code base at commit `1781c76032057eb3a60d0d91d8df0dd6352207a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHyperParameterTuningJob

## Description
Cause 1 of 1: when TrainingJobDefinition.AlgorithmSpecification names a built-in SageMaker algorithm image and declares NO MetricDefinitions, the tuning objective metric must be one of the metrics that algorithm emits. The emulator performs no such check and mints the job. Failing check: cloudwatch__sagemaker.tuning-objective-unknown-to-builtin-algorithm-rejected.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): CreateHyperParameterTuningJob takes HyperParameterTuningJobConfig (required) whose HyperParameterTuningJobObjective names the objective MetricName, and TrainingJobDefinition.AlgorithmSpecification is HyperParameterAlgorithmSpecification with TrainingImage (AlgorithmImage, @length 0..255) and an OPTIONAL MetricDefinitions list; the model declares only ResourceInUse and ResourceLimitExceeded, so the objective-vs-algorithm rule is not modelled and is recorded behavior only. The recording shows: with MetricDefinitions omitted and TrainingImage set to the Region's built-in XGBoost image, an objective MetricName the algorithm never emits is refused synchronously with HTTP 400, code ValidationException and the message `The objective metric for the hyperparameter tuning job, [<MetricName>], isn’t valid for the [<TrainingImage>] algorithm. Choose a valid objective metric.` Fixed text: everything outside the brackets, including the U+2019 typographic apostrophe in "isn’t" and the trailing sentence "Choose a valid objective metric."; variable parts: the objective MetricName from HyperParameterTuningJobObjective.MetricName and the TrainingImage from the request's AlgorithmSpecification. The recording also shows the refused name is never created: DescribeHyperParameterTuningJob then answers ResourceNotFound with `Amazon SageMaker can't find a tuning job called <name>. Type another name.`

Emulator: the call is ACCEPTED — HTTP 200 with a HyperParameterTuningJobArn (`arn:aws:sagemaker:<region>:<account>:hyper-parameter-tuning-job/<name>`), no error at all.

Why: a client that relies on AWS rejecting a typo'd or unsupported objective metric at create time instead gets an accepted tuning job that can never score any training job against that metric. The refusal is the only early signal; without it the mistake surfaces much later (or never), and the account is left holding a tuning job AWS would never have created.

Fix: the objective-metric validation belongs in CreateHyperParameterTuningJob's input validation, before any state is written — when AlgorithmSpecification declares no MetricDefinitions and TrainingImage resolves to a built-in algorithm image, the objective MetricName must be held against that algorithm's emitted metric set and refused as ValidationException with AWS's sentence; the name must not be recorded (DescribeHyperParameterTuningJob and ListHyperParameterTuningJobs must not see it).

Traces: the failing check listed in trace_ids.

## Evidence
Check cloudwatch__sagemaker.tuning-objective-unknown-to-builtin-algorithm-rejected, assertion at check line 7066 of the replayed source:
  expected: ('ValidationException', 'The objective metric for the hyperparameter tuning job, [validation:never-emitted], isn’t valid for the [<xgboost-registry-account>.dkr.ecr.<region>.amazonaws.com/sagemaker-xgboost:1.7-1] algorithm. Choose a valid objective metric.')
  actual:   the call SUCCEEDED — AssertionError: "expected a refusal, but the call succeeded: {'HyperParameterTuningJobArn': 'arn:aws:sagemaker:us-west-2:<account>:hyper-parameter-tuning-job/<name>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}".
The objective name (validation:never-emitted) and the image URI are the variable parts of the message, taken from the request; the surrounding sentence is fixed text. The recorded 200-vs-400 status difference is the divergence, not the generated job name or ARN account/region.

## Steps to Reproduce
1. Create an S3 bucket, put train/data.csv and validation/data.csv into it, and create an IAM role SageMaker may assume that can read the bucket and pull the Region's built-in XGBoost image.
2. Call CreateHyperParameterTuningJob with HyperParameterTuningJobConfig = {Strategy: Random, HyperParameterTuningJobObjective: {Type: Minimize, MetricName: 'validation:never-emitted'}, ResourceLimits: {MaxNumberOfTrainingJobs: 1, MaxParallelTrainingJobs: 1}, ParameterRanges: {...}} and TrainingJobDefinition.AlgorithmSpecification = {TrainingImage: '<registry>.dkr.ecr.<region>.amazonaws.com/sagemaker-xgboost:1.7-1', TrainingInputMode: 'File'} with NO MetricDefinitions.
3. Observe HTTP 200 and a HyperParameterTuningJobArn instead of HTTP 400 ValidationException with 'The objective metric for the hyperparameter tuning job, [validation:never-emitted], isn’t valid for the [<image>] algorithm. Choose a valid objective metric.'
4. Call DescribeHyperParameterTuningJob(HyperParameterTuningJobName=<that name>): AWS answers ResourceNotFound ("Amazon SageMaker can't find a tuning job called <name>. Type another name."); the emulator describes the job it should never have created.
5. Repeat with MetricName = 'validation:logloss' (a metric the built-in algorithm does emit): that request must be accepted.
