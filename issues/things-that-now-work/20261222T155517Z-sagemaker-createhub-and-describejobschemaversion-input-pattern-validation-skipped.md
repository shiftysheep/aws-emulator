Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-hub-name-and-description-pattern-edges
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-hub-name-and-description-pattern-edges sagemaker-job-schema-version-describe-relations
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateHub|4xx->4xx|$.message
Issue-Key: sagemaker|DescribeJobSchemaVersion|2xx->2xx|$.JobConfigSchema
Issue-Related: 20261217T032737Z-sagemaker-name-and-arn-constraint-checks-are-skipped.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 13f995deed5fa9634c19c9a53eb18e13609dac88

# SageMaker CreateHub and DescribeJobSchemaVersion: input pattern validation skipped and job-config schema stubbed

> _Note: this issue was identified against the code base at commit `13f995deed5fa9634c19c9a53eb18e13609dac88`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHub

## Description
Two net-new SageMaker causes from the wire replay. Both must be closed before this issue is submitted.

Cause 1 of 2: CreateHub does not enforce the HubDescription @pattern constraint and evaluates hub-name conflict before input validation (fixture sagemaker-hub-name-and-description-pattern-edges, step task#4).
  AWS: Smithy: CreateHub input HubDescription -> HubDescription, @required, @length(min 0, max 1023), @pattern ".*" (HubDisplayName carries the same @pattern). CreateHub's only modeled errors are ResourceInUse and ResourceLimitExceeded, so a constraint failure surfaces as the protocol-common ValidationException. AWS evaluates input-constraint validation BEFORE resource-conflict checks, and its pattern engine evaluates ".*" without DOTALL, so a HubDescription containing a newline fails the pattern. The recorded response is HTTP 400 with __type "ValidationException" and message "1 validation error detected: Value '<rejected value>' at 'hubDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: .*". Fixed text of that message: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the rejected value taken verbatim from the request, the lowerCamel member path of the offending member ("hubDescription"), and the pattern from the model. The multi-line description value in the recording fills that template; it is not part of it.
  Emulator: HTTP 400 but with __type "ResourceInUse" and message "A hub with name <hubName> already exists. Please use a different name and try again." The @pattern check on HubDescription is never run; the handler reaches the hub-name uniqueness check first and reports that instead.
  Why: a client that sends a malformed (newline-bearing) description is told the NAME is taken. SDK handling keyed on the error type never enters its ValidationException branch, and a retry with a fresh hub name fails the same way forever because the real defect is in the description. A client also cannot learn WHICH member it must fix, since the emulator's message names no member.
  Fix: CreateHub's input validation in the sagemaker handler - apply the modeled @pattern/@length constraints to HubDescription and HubDisplayName, emit the common ValidationException in AWS's "1 validation error detected: ..." form, and order input-constraint validation ahead of the hub-name-conflict (ResourceInUse) check. The open issue 20261217T032737Z-sagemaker-name-and-arn-constraint-checks-are-skipped.md covers name/ARN constraint checks on other operations; it does NOT carry this cluster's replay key and does not cover HubDescription or the validation-before-conflict ordering.
  Traces: sagemaker-hub-name-and-description-pattern-edges#task#4.

Cause 2 of 2: DescribeJobSchemaVersion returns one hardcoded placeholder JSON-Schema document instead of the schema for the requested job category and version (fixture sagemaker-job-schema-version-describe-relations, steps task#2 and task#3).
  AWS: Smithy: DescribeJobSchemaVersion input JobCategory -> JobCategory enum (AgentRFT, SyntheticDataGeneration, DataQualityEvaluation, AgentRFTEvaluation, GenAIEvaluation, GapAnalysis, DataTransformation) and JobConfigSchemaVersion -> JobSchemaVersion (@length 5..16, @pattern "^\\d+\\.\\d+\\.\\d+$"); output JobConfigSchema -> JobConfigDocument, a string @length(1, 262144), @required. The model does not state the document's contents, so: recorded behavior only - the recording shows AWS returning a JSON-Schema document specific to the requested (JobCategory, JobConfigSchemaVersion) pair, and the step asserts that document's shape rather than its literal bytes. Status 200 in both the recording and the emulator.
  Emulator: 200, but $.JobConfigSchema is the same fixed placeholder for every category and version - a draft-07 object schema whose properties are only AgentConfig / InputDataConfig / ModelPackageConfig / OutputDataConfig / TrainingConfig, all five listed as required, with additionalProperties false. The replay reports $.JobConfigSchema value_mismatch against the recorded shaped expectation on both task#2 and task#3, i.e. the emulator serves one document where the recording distinguishes the describes.
  Why: DescribeJobSchemaVersion exists so a client can fetch the schema and validate a job configuration locally before submitting it. Against this emulator every category resolves to the same five-member schema with additionalProperties false, so any category-specific member is rejected client-side as unknown and any config missing one of those five is rejected as incomplete - configs AWS would accept are refused, and configs AWS would refuse pass. Tooling that caches or diffs the schema per category sees them as identical.
  Fix: the DescribeJobSchemaVersion handler and the job-schema catalog/state it reads in the sagemaker crate, which must key the returned JobConfigDocument on the requested JobCategory and JobConfigSchemaVersion instead of returning one hardcoded document.
  Traces: sagemaker-job-schema-version-describe-relations#task#2, sagemaker-job-schema-version-describe-relations#task#3.

## Evidence
Cause 1 of 2 - CreateHub, fixture sagemaker-hub-name-and-description-pattern-edges step task#4 (status 400 expected, 400 actual):
  Expected: $.__type = "ValidationException"; $.message = "1 validation error detected: Value 'first line\nsecond line' at 'hubDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: .*"
  Actual:   $.__type = "ResourceInUse"; $.message = "A hub with name sim2real-probe-sm-hubpat-7f4541e1 already exists. Please use a different name and try again."
  (The hub name and the description text are per-run values filling AWS's message template; the requirement is the error type ValidationException and the "1 validation error detected: Value '<v>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" wording, with the member path hubDescription.)
  Model cited: CreateHub.HubDescription @required @length(0,1023) @pattern ".*"; modeled errors ResourceInUse, ResourceLimitExceeded.

Cause 2 of 2 - DescribeJobSchemaVersion, fixture sagemaker-job-schema-version-describe-relations steps task#2 and task#3 (status 200 expected, 200 actual):
  Expected: $.JobConfigSchema - category/version-specific schema document, shape-asserted
  Actual:   $.JobConfigSchema = '{"$schema":"http://json-schema.org/draft-07/schema#","type":"object","properties":{"AgentConfig":{"type":"object"},"InputDataConfig":{"type":"object"},"ModelPackageConfig":{"type":"object"},"OutputDataConfig":{"type":"object"},"TrainingConfig":{"type":"object"}},"required":["AgentConfig","InputDataConfig","ModelPackageConfig","OutputDataConfig","TrainingConfig"],"additionalProperties":false}' - identical on both steps
  Verdict: value_mismatch on $.JobConfigSchema (divergence_key service=sagemaker|DescribeJobSchemaVersion|status=200->200|keys=$.JobConfigSchema)
  Model cited: DescribeJobSchemaVersion output JobConfigSchema -> JobConfigDocument (string, @length 1..262144, @required); JobCategory enum with 7 values.

Replay context: trace set simparity-wire-aws-v1, 2132 steps, 1902 passed, score 89.2%, emulator_up true, bootstrap_signal false. Both clusters carry empty stub_path and empty owned_by, so neither is already filed.

## Steps to Reproduce
Cause 1 of 2 (CreateHub):
1. Replay fixture sagemaker-hub-name-and-description-pattern-edges against the emulator and stop at step task#4.
2. The step calls CreateHub with a HubName that already exists AND a HubDescription containing a newline character (e.g. "first line\nsecond line").
3. Observe HTTP 400 with __type "ResourceInUse" and the "A hub with name <name> already exists..." message.
4. AWS instead answers HTTP 400 with __type "ValidationException" and "1 validation error detected: Value '<description>' at 'hubDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: .*", because the @pattern constraint is evaluated before the name-conflict check.

Cause 2 of 2 (DescribeJobSchemaVersion):
1. Replay fixture sagemaker-job-schema-version-describe-relations and stop at steps task#2 and task#3.
2. Each step calls DescribeJobSchemaVersion for a different JobCategory / JobConfigSchemaVersion.
3. Observe HTTP 200 with the identical hardcoded draft-07 placeholder document in $.JobConfigSchema for both, with additionalProperties false and only the five AgentConfig/InputDataConfig/ModelPackageConfig/OutputDataConfig/TrainingConfig properties.
4. AWS returns the schema document registered for the requested (JobCategory, JobConfigSchemaVersion) pair, so the two describes differ.
