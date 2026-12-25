Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.project-environment-without-compute-type-defaults-to-small
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.project-environment-without-compute-type-defaults-to-small|run#15|AssertionError|assert got == ("InvalidInputException", "Invalid compute type provided"), f"UpdateProject with {_UNKNOWN}: {got!r}"
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 07c13c5943612b24c69b3be7b6932560e3f4fb1a

# CodeBuild UpdateProject refuses an out-of-enum environment.computeType with the generic Smithy constraint message instead of AWS's "Invalid compute type provided"

> _Note: this issue was identified against the code base at commit `07c13c5943612b24c69b3be7b6932560e3f4fb1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProject

## Description
1 cause.

Cause 1 of 1: UpdateProject called with an environment whose computeType is not a member of the ComputeType enum is refused with the correct status (400) and the correct error code (InvalidInputException), but with the generic Smithy constraint sentence instead of CodeBuild's service-specific message. The message is a requirement, so this is a divergence.

AWS: Smithy (services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): UpdateProject.environment -> ProjectEnvironment; ProjectEnvironment.computeType targets the ComputeType enum (BUILD_GENERAL1_SMALL, BUILD_GENERAL1_MEDIUM, BUILD_GENERAL1_LARGE, BUILD_GENERAL1_XLARGE, BUILD_GENERAL1_2XLARGE, BUILD_LAMBDA_1GB, BUILD_LAMBDA_2GB, BUILD_LAMBDA_4GB, BUILD_LAMBDA_8GB, BUILD_LAMBDA_10GB, ATTRIBUTE_BASED_COMPUTE, CUSTOM_INSTANCE_TYPE, BUILD_MICROVM_BASE_512MB/1GB/2GB/4GB/8GB); UpdateProject models InvalidInputException with httpError 400. Recorded behavior: AWS answers 400 / InvalidInputException with the fixed message "Invalid compute type provided" — the whole string is fixed text, it has NO variable parts: the rejected value is not echoed and the enum is not listed. Recorded behavior also shows AWS accepting an environment with computeType omitted entirely (storing and reading back BUILD_GENERAL1_SMALL) even though the member is @required in the model, and shows the refused update leaving the stored environment unchanged.

Emulator: 400 / InvalidInputException / "1 validation error detected: Value 'BUILD_GENERAL1_TINY' at 'environment.computeType' failed to satisfy constraint: Member must satisfy enum value set: [BUILD_LAMBDA_10GB, BUILD_GENERAL1_SMALL, BUILD_LAMBDA_1GB, BUILD_LAMBDA_2GB, ATTRIBUTE_BASED_COMPUTE, BUILD_LAMBDA_4GB, BUILD_GENERAL1_XLARGE, BUILD_LAMBDA_8GB, BUILD_GENERAL1_2XLARGE, BUILD_MICROVM_BASE_512MB, BUILD_MICROVM_BASE_1GB, BUILD_MICROVM_BASE_2GB, BUILD_MICROVM_BASE_4GB, CUSTOM_INSTANCE_TYPE, BUILD_GENERAL1_LARGE, BUILD_MICROVM_BASE_8GB, BUILD_GENERAL1_MEDIUM]" — the framework rendering, echoing the submitted value, naming a Smithy member path AWS never emits for this operation, and enumerating the enum in an unordered set.

Why: a client or runbook that matches, logs or surfaces CodeBuild's documented refusal text for a bad compute type cannot recognise this refusal. The emulator's text additionally leaks the emulator's internal member path and enum ordering, so a consumer that parses the message to report "which field" gets a shape AWS does not produce.

Fix: UpdateProject input validation for the environment block (the shared CodeBuild validation-message renderer) — the computeType enum check must emit CodeBuild's service message rather than deferring to the generic Smithy constraint renderer. The surrounding behavior this check also exercises (computeType omitted defaults to BUILD_GENERAL1_SMALL on create and update, and a refused update changes nothing) passed and is not part of this report.

Related but NOT covering this cause: open issue 20261217T015810Z-codebuild-refusal-messages-diverge-from-aws-wording-on.md carries StartBuild.computeTypeOverride and UpdateProject.environment.type, and 20261209T141626Z-codebuild-serves-the-generic-smithy-constraint-message-instead.md, 20261216T233226Z-codebuild-validation-errors-carry-the-wrong-invalidinputexception-message.md and 20261216T142117Z-codebuild-createproject-rejects-an-invalid-computetypesallowed-entry-with.md carry other operations/members. None of them carries the replay key for UpdateProject's environment.computeType enum path, so it is net-new and must be closed on its own.

Traces: codebuild.project-environment-without-compute-type-defaults-to-small.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild, check codebuild.project-environment-without-compute-type-defaults-to-small, verdict mismatch.

Assertion that failed (check_codebuild_project_environment_without_compute_type_defaults_to_small.py line 112):
  assert got == ("InvalidInputException", "Invalid compute type provided")

Expected -> actual for UpdateProject(name=<project>, environment={type: LINUX_CONTAINER, image: aws/codebuild/amazonlinux2-x86_64-standard:5.0, computeType: BUILD_GENERAL1_TINY}):
  expected: ('InvalidInputException', 'Invalid compute type provided')
  actual:   ('InvalidInputException', "1 validation error detected: Value 'BUILD_GENERAL1_TINY' at 'environment.computeType' failed to satisfy constraint: Member must satisfy enum value set: [BUILD_LAMBDA_10GB, BUILD_GENERAL1_SMALL, BUILD_LAMBDA_1GB, BUILD_LAMBDA_2GB, ATTRIBUTE_BASED_COMPUTE, BUILD_LAMBDA_4GB, BUILD_GENERAL1_XLARGE, BUILD_LAMBDA_8GB, BUILD_GENERAL1_2XLARGE, BUILD_MICROVM_BASE_512MB, BUILD_MICROVM_BASE_1GB, BUILD_MICROVM_BASE_2GB, BUILD_MICROVM_BASE_4GB, CUSTOM_INSTANCE_TYPE, BUILD_GENERAL1_LARGE, BUILD_MICROVM_BASE_8GB, BUILD_GENERAL1_MEDIUM]")

Fixed vs variable parts of AWS's message: the entire string "Invalid compute type provided" is fixed text. There are no request- or state-derived values in it; 'BUILD_GENERAL1_TINY' in the emulator's message is the value from the request and must not appear, and the bracketed enum list is emulator-authored.

Status and code agree with AWS (400 / InvalidInputException); only the message diverges.

Model evidence (smithy_query, services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): ProjectEnvironment.computeType -> com.amazonaws.codebuild#ComputeType enum with 17 values; UpdateProject models InvalidInputException (httpError 400).

The rest of the check passed, confirming the emulator already defaults an omitted computeType to BUILD_GENERAL1_SMALL on CreateProject and reads it back; the only divergence is the refusal text.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (check codebuild.project-environment-without-compute-type-defaults-to-small).
2. Create an IAM role trusted by codebuild.amazonaws.com.
3. With a botocore codebuild client configured with Config(parameter_validation=False), CreateProject(name=<p>, source={type: NO_SOURCE, buildspec: <spec>}, artifacts={type: NO_ARTIFACTS}, environment={type: LINUX_CONTAINER, image: 'aws/codebuild/amazonlinux2-x86_64-standard:5.0', computeType: 'BUILD_GENERAL1_MEDIUM'}, serviceRole=<role arn>).
4. Call UpdateProject(name=<p>, environment={type: LINUX_CONTAINER, image: <same image>, computeType: 'BUILD_GENERAL1_TINY'}).
5. Read Error.Code and Error.Message from the ClientError: the code is InvalidInputException (correct) but the message is the generic Smithy enum-constraint sentence instead of AWS's 'Invalid compute type provided'.
6. BatchGetProjects(names=[<p>]) confirms the refused update changed nothing (this part already matches AWS).
