Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-model-monitor-config-executions-listing
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-model-monitor-config-executions-listing
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateModelMonitorConfig|4xx->2xx|$.__type
Issue-Key: sagemaker|CreateModelMonitorConfig|4xx->2xx|$.message
Issue-Key: sagemaker|CreateModelMonitorConfig|4xx->2xx|status
Issue-Key: sagemaker|CreateModelMonitorConfig|4xx->4xx|$.__type
Issue-Key: sagemaker|CreateModelMonitorConfig|4xx->4xx|$.message
Issue-Key: sagemaker|GetModelMonitorConfig|4xx->2xx|$.Message
Issue-Key: sagemaker|GetModelMonitorConfig|4xx->2xx|$.__type
Issue-Key: sagemaker|GetModelMonitorConfig|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 16272c75cc66abd84063587e7215db51f1a588c0

# sagemaker model-monitor-config create/get skip validation and existence checks: CreateModelMonitorConfig accepts invalid input and a missing endpoint, GetModelMonitorConfig answers 200 for a config that does not exist

> _Note: this issue was identified against the code base at commit `16272c75cc66abd84063587e7215db51f1a588c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateModelMonitorConfig

## Description
The emulator's model-monitor-config surface performs no request validation and no resource-existence checking: CreateModelMonitorConfig admits a request AWS refuses, admits a monitoring source that does not resolve, and GetModelMonitorConfig serves a config that was never created. 3 causes, all on service sagemaker, all in fixture sagemaker-model-monitor-config-executions-listing. No open issue covers them (list_existing_issues finds no model-monitor issue at all; the open sagemaker wording issues 20261217T032737Z-sagemaker-validation-messages-elide-the-offending-value-instead.md and 20261210T034307Z-sagemaker-create-time-refusal-messages-use-emulator-wording.md are about truncating/rewording messages the emulator does emit, not about refusals it never emits).

Cause 1 of 3: CreateModelMonitorConfig does not enforce the exactly-one-evaluation-configuration rule (fixture sagemaker-model-monitor-config-executions-listing, step task#2).
AWS: a CreateModelMonitorConfig whose evaluation configuration is not exactly one choice is refused with HTTP 400 and __type ValidationException, message (all fixed text, no variable parts) 'Exactly one of EvaluationConfig or DataDriftConfig is required'. Smithy: CreateModelMonitorConfig input member EvaluationConfig targets the union com.amazonaws.sagemaker#EvaluationConfig, documented 'Specify exactly one member'; CreateModelMonitorConfig's modeled errors are ConflictException, ResourceInUse, ResourceLimitExceeded, ResourceNotFound (ValidationException is a service-common error). The model as checked out exposes no DataDriftConfig member, so the exactly-one-of pairing of EvaluationConfig with DataDriftConfig and the message text are recorded behavior only, taken from the recorded 400 response.
Emulator: answers HTTP 200 with a created ModelMonitorConfigArn. The replay reports 'status: expected 400, got 200; $.__type: missing (expected ValidationException, got None); $.message: missing'.
Why: a client that relies on AWS rejecting an under-specified monitor configuration instead gets a config object back. It is created in emulator state with no evaluation criteria, so a caller cannot discover its request was malformed, and every later step that reasons about that name — including the two causes below — is reasoning about a resource AWS would never have made.
Fix: CreateModelMonitorConfig's input validation in the sagemaker service's model-monitor-config handler — the evaluation-configuration arity check must run before the config is admitted to state, and must emit a 400 ValidationException with the lowercase 'message' key.
Traces: sagemaker-model-monitor-config-executions-listing#task#2.

Cause 2 of 3: CreateModelMonitorConfig does not check that its MonitoringSource endpoint exists, and reports a name conflict instead (fixture sagemaker-model-monitor-config-executions-listing, step task#3).
AWS: a CreateModelMonitorConfig whose MonitoringSource names a SageMaker endpoint that is not present in the caller's account is refused with HTTP 400 and __type ValidationException, message 'Endpoint [<endpointName>] does not exist in the caller's account'. Fixed text: 'Endpoint [', '] does not exist in the caller's account'. Variable part: <endpointName>, the endpoint name taken from the request's MonitoringSource.SageMakerEndpoint (the recording happened to carry sim2real-probe-mmc-ep-11fa4e9e; that value fills the template and is not part of it). Smithy: MonitoringSource is a required union with members SageMakerEndpoint (SageMakerEndpointSource) and BedrockModel, documented 'Specify exactly one member'; ResourceNotFound/ResourceInUse are modeled on the operation, and ValidationException is service-common. The exact message text is recorded behavior only.
Emulator: answers HTTP 400 but with __type 'ResourceInUse' and message 'The ID or Name specified is already in use.' — it never looks at the monitoring source, and instead trips a config-name collision against the config Cause 1 wrongly admitted.
Why: the status matches but the error class and message do not, so a client branching on the error cannot tell 'you pointed at an endpoint that does not exist' from 'that monitor-config name is taken'. SDK retry/remediation logic keyed on ResourceInUse will try a new config name forever, because the real fault is the dangling endpoint and renaming cannot fix it.
Fix: CreateModelMonitorConfig's handler in the sagemaker service — resolve MonitoringSource against endpoint state and refuse with ValidationException before the name-uniqueness check, so the source check is not masked by a conflict verdict.
Traces: sagemaker-model-monitor-config-executions-listing#task#3.

Cause 3 of 3: GetModelMonitorConfig returns 200 for a model monitor config that does not exist (fixture sagemaker-model-monitor-config-executions-listing, step task#4).
AWS: GetModelMonitorConfig for a ModelMonitorConfigNameOrArn that resolves to no config is refused with HTTP 400 and __type ResourceNotFound, carrying the error body key 'Message' (capitalised), value 'Config [<modelMonitorConfigArn>] does not exist'. Fixed text: 'Config [', '] does not exist'. Variable part: <modelMonitorConfigArn>, the full model-monitor-config ARN the request's ModelMonitorConfigNameOrArn resolves to in the caller's account and region (recording: arn:aws:sagemaker:us-west-2:000000000000:model-monitor-config/sim2real-probe-mmc-30d9500f — an example, not a requirement). Smithy: GetModelMonitorConfig declares exactly one error, ResourceNotFound (errorKind client, httpError 400), and its input ModelMonitorConfigNameOrArn is required with pattern '^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:model-monitor-config/\S+|[a-zA-Z][a-zA-Z0-9-_]{0,127})$'. The message text is recorded behavior only.
Emulator: answers HTTP 200 with a config body. The replay reports 'status: expected 400, got 200; $.__type: missing (expected ResourceNotFound, got None); $.Message: missing'. Hypothesis: the config is visible because Cause 1 admitted it, so the lookup succeeds on state AWS would not hold — but the defect stands on its own: the handler has no not-found path at all, so a genuinely absent name would also be served a 200.
Why: existence probing is broken in the direction that silently corrupts callers. A client that uses GetModelMonitorConfig to decide whether to create a config will always conclude one exists, and code that catches ResourceNotFound to branch to create-or-update never takes the create branch.
Fix: GetModelMonitorConfig's handler and its lookup against model-monitor-config state in the sagemaker service — a miss must raise ResourceNotFound (400) with the capitalised 'Message' key, not fall through to a 200 body.
Traces: sagemaker-model-monitor-config-executions-listing#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, bootstrap_signal=false, 2132 steps, 1849 passed, score 86.7%). Three divergence clusters carry an empty owned_by and an empty stub_path, i.e. nothing already filed covers them; all three are service=sagemaker, verdict=mismatch, in fixture sagemaker-model-monitor-config-executions-listing.

Cause 1 — CreateModelMonitorConfig, step task#2, divergence_key 'service=sagemaker|CreateModelMonitorConfig|status=400->200|keys=$.__type,$.message,status':
  expected_status 400, actual_status 200
  detail: status: expected 400, got 200
          $.__type: missing (expected 'ValidationException', got None)
          $.message: missing (expected 'Exactly one of EvaluationConfig or DataDriftConfig is required', got None)

Cause 2 — CreateModelMonitorConfig, step task#3, divergence_key 'service=sagemaker|CreateModelMonitorConfig|status=400->400|keys=$.__type,$.message':
  expected_status 400, actual_status 400
  detail: $.__type: value_mismatch (expected 'ValidationException', got 'ResourceInUse')
          $.message: value_mismatch (expected "Endpoint [sim2real-probe-mmc-ep-11fa4e9e] does not exist in the caller's account", got 'The ID or Name specified is already in use.')

Cause 3 — GetModelMonitorConfig, step task#4, divergence_key 'service=sagemaker|GetModelMonitorConfig|status=400->200|keys=$.Message,$.__type,status':
  expected_status 400, actual_status 200
  detail: status: expected 400, got 200
          $.__type: missing (expected 'ResourceNotFound', got None)
          $.Message: missing (expected 'Config [arn:aws:sagemaker:us-west-2:000000000000:model-monitor-config/sim2real-probe-mmc-30d9500f] does not exist', got None)

Model grounding (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json):
  CreateModelMonitorConfig input: ModelMonitorConfigName (required, length 1..128, pattern ^[a-zA-Z][a-zA-Z0-9-_]{0,127}$), MonitoringSource (required, union SageMakerEndpoint|BedrockModel, 'Specify exactly one member'), EvaluationConfig (union EvalCriteria|EvalCriteriaList, 'Specify exactly one member'), ScheduleConfig (required), RoleArn (required); errors ConflictException, ResourceInUse, ResourceLimitExceeded, ResourceNotFound, all client/400.
  GetModelMonitorConfig input: ModelMonitorConfigNameOrArn (required, length 1..2048, pattern ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:model-monitor-config/\S+|[a-zA-Z][a-zA-Z0-9-_]{0,127})$); sole modeled error ResourceNotFound (client, httpError 400); readonly.
  No DataDriftConfig member is present in the checked-out model, so Cause 1's exactly-one-of pairing and message are recorded behavior only.

## Steps to Reproduce
1. git_clone() the repository and boot the emulator built from the checkout.
2. Replay the simparity-wire-aws-v1 fixture sagemaker-model-monitor-config-executions-listing (replay_wire_corpus()).
3. Cause 1 — step task#2: call CreateModelMonitorConfig with a monitor configuration that does not specify exactly one evaluation configuration (neither EvaluationConfig nor DataDriftConfig resolved). Observe HTTP 200 with a ModelMonitorConfigArn; AWS answers HTTP 400, __type ValidationException, message 'Exactly one of EvaluationConfig or DataDriftConfig is required'.
4. Cause 2 — step task#3: call CreateModelMonitorConfig with MonitoringSource.SageMakerEndpoint naming an endpoint that does not exist in the account. Observe HTTP 400 with __type ResourceInUse and message 'The ID or Name specified is already in use.'; AWS answers HTTP 400, __type ValidationException, message "Endpoint [<endpointName>] does not exist in the caller's account" with <endpointName> taken from the request.
5. Cause 3 — step task#4: call GetModelMonitorConfig with a ModelMonitorConfigNameOrArn for a config that was never created. Observe HTTP 200 with a config body; AWS answers HTTP 400, __type ResourceNotFound, Message 'Config [<modelMonitorConfigArn>] does not exist' with the ARN resolved from the request.
6. After the fix, re-replay sagemaker-model-monitor-config-executions-listing#task#2, #task#3 and #task#4 — all three must pass before the issue is closed.
