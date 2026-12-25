Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-create-project-environment-image-length-floor
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-create-project-environment-image-length-floor codebuild-create-project-environment-variable-name-length-floor codebuild-create-project-secondary-source-versions-pairing-rules codebuild-project-batch-report-mode-needs-status-reporting
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|CreateProject|4xx->4xx|$.message
Issue-Related: 20261216T233226Z-codebuild-accepts-invalid-input-and-misreports-resulting-state.md
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 483bb73379c9231ed28f439219ba0a8d98f8d2c7

# CodeBuild CreateProject answers invalid project input with the wrong error

> _Note: this issue was identified against the code base at commit `483bb73379c9231ed28f439219ba0a8d98f8d2c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
CreateProject does not answer an invalid project definition the way CodeBuild does: on one path it refuses with the generic Smithy constraint sentence instead of CodeBuild's InvalidInputException wording, and on another it does not refuse at all, so the follow-up request is answered with a completely different error class (ResourceAlreadyExistsException) for a request AWS rejects as invalid input. Both causes are CreateProject input validation and both are net-new replay keys. Related open issues exist for neighbouring families but do NOT carry these replay keys and therefore do not cover them: 20261216T233226Z-codebuild-validation-errors-carry-the-wrong-invalidinputexception-message.md (same message-text family, but its nine causes are BatchGetBuilds, DescribeCodeCoverages, ListSharedProjects, UpdateProjectVisibility, PutResourcePolicy, CreateReportGroup, RetryBuild, StartBuild and StartBuildBatch — not CreateProject), and 20261216T233226Z-codebuild-accepts-invalid-input-and-misreports-resulting-state.md (which owns the accepting step task#2 of the batch-report-mode fixture, but not the diverging error class filed here as Cause 2). Both causes below must be closed.

2 causes.

Cause 1 of 2: CreateProject with an empty environment.image.
AWS: Smithy: CreateProject.environment -> ProjectEnvironment; ProjectEnvironment.image is @required and targets NonEmptyString (@length min 1); CreateProject models InvalidInputException (httpError 400). The recording shows AWS refusing a project whose environment carries no image with HTTP 400, __type InvalidInputException and the message 'Image is required for environment' — that text is entirely fixed, with no variable parts (AWS does not echo the submitted value or the member path for this check).
Emulator: HTTP 400 / InvalidInputException whose message is the framework-rendered constraint sentence "1 validation error detected: Value '' at 'environment.image' failed to satisfy constraint: Member must have length greater than or equal to 1" — it names the Smithy member path and echoes the rejected value, neither of which AWS emits here.
Why: a client or runbook that matches CodeBuild's documented refusal text (or surfaces it to a user as the reason a project definition was rejected) sees framework text naming a member path AWS never reports; the required-image condition is indistinguishable from a schema-shape rejection.
Fix: CreateProject input validation for environment.image — emit the service-specific InvalidInputException message rather than letting the generic constraint renderer produce it.
Traces: codebuild-create-project-environment-image-length-floor#task#2 (cluster also covers codebuild-create-project-environment-variable-name-length-floor#task#2 and codebuild-create-project-secondary-source-versions-pairing-rules#task#3, #task#4, #task#5).

Cause 2 of 2: CreateProject with buildBatchConfig.batchReportMode set while build-status reporting is not enabled on the source.
AWS: Smithy: CreateProject.buildBatchConfig -> ProjectBuildBatchConfig, whose batchReportMode targets the BatchReportModeType enum and is documented as only used when the source provider reports build status; CreateProject models InvalidInputException (400) and ResourceAlreadyExistsException (400) as distinct errors. The recording shows AWS refusing such a request with HTTP 400, __type InvalidInputException and the message "Cannot override batch report mode when 'Report build statuses to source provider when your builds start and finish' is not selected" — fully fixed text, no variable parts. Because AWS refuses the request, no project is created and a repeat of the same invalid request is refused identically.
Emulator: it accepts the invalid request instead of refusing it, creating the project; the repeat of the same invalid request is then answered with __type 'ResourceAlreadyExistsException' and the message 'Project already exists: <project ARN>' (fixed text 'Project already exists: ' plus the ARN taken from the emulator's state), instead of the InvalidInputException above. Status is 400 in both cases, but the error code and message are wrong.
Why: a client branches on the error code. Against AWS it learns its batch-report-mode configuration is invalid and fixes the definition; against the emulator it is told the project already exists, so it concludes the create succeeded earlier and moves on with a project whose batch configuration AWS would never have accepted — and the remaining steps of the fixture (BatchGetProjects seeing a project that should not exist, a later CreateProject failing) all inherit that wrong state.
Fix: CreateProject validation — reject batchReportMode overrides when source build-status reporting is not selected, before the project is written to state, so the duplicate-name check in the create handler is never reached for a request AWS refuses.
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 674 steps, 587 passed, 87 mismatched, score 87.1%). Both causes are mismatch clusters whose service is 'codebuild' and whose stub_path and owned_by are empty.

Cause 1 — fixture codebuild-create-project-environment-image-length-floor, step task#2, CreateProject, expected_status 400, actual_status 400, diverging key $.message:
  expected: 'Image is required for environment'
  actual:   "1 validation error detected: Value '' at 'environment.image' failed to satisfy constraint: Member must have length greater than or equal to 1"
  cluster members: codebuild-create-project-environment-variable-name-length-floor#task#2, codebuild-create-project-secondary-source-versions-pairing-rules#task#3, #task#4, #task#5 (affected_count 5).

Cause 2 — fixture codebuild-project-batch-report-mode-needs-status-reporting, step task#3, CreateProject, expected_status 400, actual_status 400, diverging keys $.__type and $.message:
  expected __type: 'InvalidInputException'; actual __type: 'ResourceAlreadyExistsException'
  expected message: "Cannot override batch report mode when 'Report build statuses to source provider when your builds start and finish' is not selected"
  actual message:   'Project already exists: <arn of the project the emulator created from the invalid request>'

Model evidence (smithy_query on services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): CreateProject input requires name, source, artifacts, environment and serviceRole and models errors AccountLimitExceededException, InvalidInputException and ResourceAlreadyExistsException, all httpError 400; ProjectEnvironment.image is @required targeting NonEmptyString (@length min 1); ProjectBuildBatchConfig.batchReportMode targets BatchReportModeType and its documentation states it is only used when the source provider reports build status.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture codebuild-create-project-environment-image-length-floor, step task#2 — CreateProject with environment.image = "". Observe the 400 body carries the generic Smithy constraint sentence in $.message instead of 'Image is required for environment' ($.__type InvalidInputException and the 400 status already match).
3. Cause 2: replay fixture codebuild-project-batch-report-mode-needs-status-reporting, step task#3 — CreateProject with buildBatchConfig.batchReportMode set while build-status reporting is not selected (the same request step task#2 already sent). Observe the response is __type ResourceAlreadyExistsException with 'Project already exists: <arn>' instead of __type InvalidInputException with "Cannot override batch report mode when 'Report build statuses to source provider when your builds start and finish' is not selected"; the emulator created the project from the invalid request at task#2 instead of refusing it.
4. Compare $.__type and $.message in each response against the fixture's expected body.
