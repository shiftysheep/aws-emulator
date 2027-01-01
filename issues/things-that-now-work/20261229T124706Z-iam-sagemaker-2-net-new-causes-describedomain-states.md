Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sagemaker.domain-tag-propagation-absent-until-set iam__sagemaker.tuning-config-without-parameter-ranges-rejected
Issue-Key: iam__sagemaker.domain-tag-propagation-absent-until-set|run#15|AssertionError|assert "TagPropagation" not in ready, (
Issue-Key: iam__sagemaker.tuning-config-without-parameter-ranges-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 1781c76032057eb3a60d0d91d8df0dd6352207a2

# iam__sagemaker: 2 net-new causes — DescribeDomain states TagPropagation AWS omits, and CreateHyperParameterTuningJob accepts a tuning config with no ParameterRanges

> _Note: this issue was identified against the code base at commit `1781c76032057eb3a60d0d91d8df0dd6352207a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
2 net-new causes in the sagemaker crate, both reached through IAM-backed flows.

Cause 1 of 2: DescribeDomain reports TagPropagation for a domain that was created without it. Failing check: iam__sagemaker.domain-tag-propagation-absent-until-set.
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): DescribeDomainResponse.TagPropagation targets the TagPropagation enum and is NOT required and carries NO @default; CreateDomain and UpdateDomain both take TagPropagation as an optional member. A member that is neither required nor defaulted is omitted from the response when the service holds no value for it, which is what the recording shows: a domain created with no TagPropagation describes with the member ABSENT from the payload (not present with any value), and only after UpdateDomain(TagPropagation=ENABLED) / (TagPropagation=DISABLED) does the member appear and read back as exactly the value last set.
Emulator: a domain created without TagPropagation describes with TagPropagation present and set to the string 'DISABLED'.
Why: 'absent' and 'DISABLED' are different facts to a client. Code that tests membership (`'TagPropagation' in domain`) to decide whether the setting has ever been configured — or that renders "not configured" vs "off" — reads the emulator's answer as an explicit opt-out, and a differ that compares a describe before and after the first UpdateDomain sees no change where AWS shows a member appearing.
Fix: DescribeDomain's serializer/state for Studio domains must keep TagPropagation as an Option that is only populated once CreateDomain or UpdateDomain supplied it, and must not substitute a synthetic 'DISABLED'. UpdateDomain setting ENABLED and then DISABLED must each read back on the next DescribeDomain.

Cause 2 of 2: CreateHyperParameterTuningJob accepts a HyperParameterTuningJobConfig with no ParameterRanges. Failing check: iam__sagemaker.tuning-config-without-parameter-ranges-rejected.
AWS: Smithy: HyperParameterTuningJobConfig.ParameterRanges is optional in the model (only Strategy and ResourceLimits are required), and CreateHyperParameterTuningJob declares only ResourceInUse and ResourceLimitExceeded — so this refusal is not modelled and is recorded behavior only. The recording shows that a tuning job whose config names an objective and resource limits but NO ParameterRanges (and no TrainingJobDefinitions carrying their own ranges) is refused synchronously with HTTP 400, code ValidationException and the message `Hyperparameter ranges are required. Provide them in the tuning job configuration.` — that whole string is fixed text with no variable part and no echoed member name. The refused name is not created: DescribeHyperParameterTuningJob then answers ResourceNotFound with `Amazon SageMaker can't find a tuning job called <name>. Type another name.`
Emulator: the call is ACCEPTED — HTTP 200 with a HyperParameterTuningJobArn and no error.
Why: without ranges there is nothing to tune, so AWS refuses at create time; a client that depends on that refusal to catch a dropped/empty ParameterRanges block instead gets an accepted job and a silently degenerate tuning run, plus a resource AWS would never have created.
Fix: CreateHyperParameterTuningJob's input validation must refuse a config carrying no hyperparameter ranges (neither HyperParameterTuningJobConfig.ParameterRanges nor per-definition ranges) with ValidationException and AWS's sentence, before any state is written, so the name stays absent from DescribeHyperParameterTuningJob and ListHyperParameterTuningJobs.

Traces: the two failing checks listed in trace_ids.

## Evidence
Cause 1 — check iam__sagemaker.domain-tag-propagation-absent-until-set, assertion at check line 9000:
  `assert "TagPropagation" not in ready`
  AssertionError: "a domain created without TagPropagation reports 'DISABLED'".
  The CreateDomain call under test passes AuthMode=IAM, DefaultUserSettings.ExecutionRole, VpcId, SubnetIds and Tags, and NO TagPropagation; the domain reached Status InService and its ExecutionRole read back correctly, so only the presence of the TagPropagation member diverges. Expected: the member absent. Actual: the member present with value 'DISABLED'.

Cause 2 — check iam__sagemaker.tuning-config-without-parameter-ranges-rejected, assertion at check line 9314:
  expected: ('ValidationException', 'Hyperparameter ranges are required. Provide them in the tuning job configuration.')
  actual:   the call SUCCEEDED — AssertionError: "expected a refusal, but the call succeeded: {'HyperParameterTuningJobArn': 'arn:aws:sagemaker:us-west-2:<account>:hyper-parameter-tuning-job/<name>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}".
  The expected message is fixed text in full; the divergence is the 200 where AWS answers 400 ValidationException.

## Steps to Reproduce
Cause 1:
1. Create a VPC with a subnet and an IAM role SageMaker may assume.
2. Call CreateDomain(DomainName=<name>, AuthMode='IAM', DefaultUserSettings={'ExecutionRole': <role arn>}, VpcId=<vpc>, SubnetIds=[<subnet>], Tags=[...]) with NO TagPropagation, and poll DescribeDomain until Status is InService.
3. Inspect the DescribeDomain payload: the emulator includes TagPropagation='DISABLED'; AWS omits the member entirely.
4. Call UpdateDomain(DomainId=<id>, TagPropagation='ENABLED'), then DescribeDomain — the member must now be present and read 'ENABLED'; repeat with 'DISABLED' and it must read 'DISABLED'.

Cause 2:
1. Create a bucket with train/ and validation/ CSV objects and an IAM role SageMaker may assume.
2. Call CreateHyperParameterTuningJob with HyperParameterTuningJobConfig = {Strategy: 'Random', HyperParameterTuningJobObjective: {Type: 'Minimize', MetricName: 'validation:logloss'}, ResourceLimits: {MaxNumberOfTrainingJobs: 1, MaxParallelTrainingJobs: 1}} and NO ParameterRanges, plus a TrainingJobDefinition naming a built-in training image.
3. Observe HTTP 200 with a HyperParameterTuningJobArn instead of HTTP 400 ValidationException 'Hyperparameter ranges are required. Provide them in the tuning job configuration.'
4. Call DescribeHyperParameterTuningJob for that name: AWS answers ResourceNotFound; the emulator describes the job.
5. Re-send the same request WITH ParameterRanges.IntegerParameterRanges=[{Name:'max_depth',MinValue:'2',MaxValue:'4',ScalingType:'Linear'}] — that request must be accepted.
