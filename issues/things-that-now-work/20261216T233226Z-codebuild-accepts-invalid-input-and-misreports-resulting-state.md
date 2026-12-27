Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-project-batch-report-mode-needs-status-reporting
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-project-batch-report-mode-needs-status-reporting codebuild-report-group-export-encryption-key-min-length codebuild-report-group-name-length-bounds report-group-name-length-and-tag-count-edges codebuild-update-project-visibility-arn-length-floor codebuild-retry-build-id-length-floor codebuild-test-case-page-size-ceiling
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|CreateProject|4xx->2xx|$.__type
Issue-Key: codebuild|CreateProject|4xx->2xx|$.message
Issue-Key: codebuild|CreateProject|4xx->2xx|status
Issue-Key: codebuild|CreateProject|4xx->4xx|$.__type
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projectsNotFound[*]
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projects[*]
Issue-Key: codebuild|CreateProject|2xx->4xx|$.project
Issue-Key: codebuild|CreateProject|2xx->4xx|status
Issue-Key: codebuild|UpdateReportGroup|4xx->2xx|$.__type
Issue-Key: codebuild|UpdateReportGroup|4xx->2xx|$.message
Issue-Key: codebuild|UpdateReportGroup|4xx->2xx|status
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[*].exportConfig.exportConfigType
Issue-Key: codebuild|BatchGetReportGroups|4xx->2xx|$.__type
Issue-Key: codebuild|BatchGetReportGroups|4xx->2xx|$.message
Issue-Key: codebuild|BatchGetReportGroups|4xx->2xx|status
Issue-Key: codebuild|UpdateProjectVisibility|4xx->4xx|$.__type
Issue-Key: codebuild|RetryBuild|2xx->2xx|$.build.environment.customEntrypoint
Issue-Key: codebuild|BatchGetReports|2xx->2xx|$.reports[*].testSummary.durationInNanoSeconds
Issue-Key: codebuild|BatchGetReports|2xx->2xx|$.reports[*].testSummary.statusCounts.ERROR
Issue-Key: codebuild|BatchGetReports|2xx->2xx|$.reports[*].testSummary.statusCounts.FAILED
Issue-Key: codebuild|BatchGetReports|2xx->2xx|$.reports[*].testSummary.statusCounts.SKIPPED
Issue-Key: codebuild|BatchGetReports|2xx->2xx|$.reports[*].testSummary.statusCounts.UNKNOWN
Issue-Related: 20261216T142117Z-codebuild-createproject-rejects-an-invalid-computetypesallowed-entry-with.md
Issue-Related: 20261216T233226Z-codebuild-validation-errors-carry-the-wrong-invalidinputexception-message.md
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# CodeBuild accepts invalid input and misreports resulting state on project, report-group and build reads

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
The emulator fails to enforce several CodeBuild semantic checks — it answers HTTP 200 where AWS answers 400 InvalidInputException — and, where it does fail a request, classifies or reports the result differently from AWS. Because the accepted-but-invalid requests mutate state, several downstream reads in the same fixtures then diverge too. Unlike the message-text family (filed separately), these causes diverge on status and/or error code, so a client's error handling takes the wrong branch entirely.

10 causes.

Cause 1 of 10: CreateProject accepts buildBatchConfig.batchReportMode without source build-status reporting enabled.
AWS: Smithy: CreateProject models buildBatchConfig -> ProjectBuildBatchConfig whose batchReportMode -> BatchReportModeType is documented as only used when the source provider reports build status; CreateProject models InvalidInputException (httpError 400). Recorded behavior: AWS answers 400 with __type InvalidInputException and the fixed message "Cannot override batch report mode when 'Report build statuses to source provider when your builds start and finish' is not selected" (no variable parts).
Emulator: HTTP 200 — the project is created, with no __type and no message.
Why: a client gets a project whose batch reporting configuration AWS would never have created, and the misconfiguration surfaces only at build time (or never).
Fix: CreateProject validation — cross-check batchReportMode against source.reportBuildStatus.
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#2.

Cause 2 of 10: the retry of that create is then refused with the wrong error.
AWS: because the first create was rejected, the retry is validated again and AWS answers 400 / InvalidInputException with the same batch-report-mode message as cause 1.
Emulator: 400 / ResourceAlreadyExistsException with "Project already exists: <project ARN>" (fixed text "Project already exists: " plus the ARN from state).
Why: the error code drives client behavior — ResourceAlreadyExistsException reads as "idempotent, carry on", InvalidInputException as "fix the request".
Fix: CreateProject validation ordering (validate before the existence check) — downstream of cause 1.
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#3.

Cause 3 of 10: BatchGetProjects reports the project that should not exist.
AWS: with the create rejected, the name is returned in projectsNotFound and projects is empty.
Emulator: 200 with projects[0] fully populated (including buildBatchConfig.batchReportMode) and projectsNotFound empty.
Why: a client polling for the project's absence (or cleaning up) sees a resource AWS does not have.
Fix: consequence of cause 1 in the project store.
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#4.

Cause 4 of 10: the corrected CreateProject is then refused.
AWS: the request that fixes the configuration is accepted with 200 and returns the full Project.
Emulator: 400, with no $.project in the body, because the invalid project from cause 1 occupies the name.
Why: the valid request — the one a client issues after reading AWS's error — fails against the emulator, so the whole flow is unrecoverable.
Fix: consequence of cause 1.
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#5.

Cause 5 of 10: UpdateReportGroup accepts an invalid export encryption key.
AWS: Smithy: UpdateReportGroup.exportConfig -> ReportExportConfig (s3Destination.encryptionKey, NonEmptyString @length min 1); UpdateReportGroup models InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / fixed message "Invalid encryption key".
Emulator: HTTP 200 — the update is applied, no __type, no message.
Why: a report group ends up configured with an encryption key AWS rejects, so exports a client believes are encrypted are not validated at all.
Fix: UpdateReportGroup validation of exportConfig.s3Destination.encryptionKey.
Traces: codebuild-report-group-export-encryption-key-min-length#task#6.

Cause 6 of 10: the report group's export type is left mutated by that accepted update.
AWS: with the update rejected, exportConfig.exportConfigType is still NO_EXPORT.
Emulator: BatchGetReportGroups returns exportConfigType 'S3'.
Why: state diverges permanently from AWS for every later read of the group — downstream of cause 5.
Fix: consequence of cause 5 in the report-group store.
Traces: codebuild-report-group-export-encryption-key-min-length#task#7.

Cause 7 of 10: BatchGetReportGroups does not reject a report-group ARN whose name is below the length floor.
AWS: Smithy: ReportGroupName is @length min 2 max 128 and BatchGetReportGroups models InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / fixed message "Report group name length cannot be less than 2 characters" (2 is the modeled minimum).
Emulator: HTTP 200 with no error members at all.
Why: a malformed ARN is silently treated as "not found" instead of being refused, so client validation tests pass against input AWS rejects.
Fix: BatchGetReportGroups ARN/name validation.
Traces: codebuild-report-group-name-length-bounds#task#6 (cluster also covers #task#7 and report-group-name-length-and-tag-count-edges#task#6).

Cause 8 of 10: UpdateProjectVisibility misclassifies a short, non-ARN projectArn.
AWS: Smithy: UpdateProjectVisibility.projectArn is NonEmptyString @length min 1 and the operation models both InvalidInputException and ResourceNotFoundException (both 400). Recorded behavior for a short value that clears the length floor: 400 with __type ResourceNotFoundException and the fixed message "Project does not exist." — AWS resolves it as a missing project rather than a malformed ARN.
Emulator: 400 with __type InvalidInputException and "Invalid projectArn: <value> (expected arn:<partition>:codebuild:<region>:<account>:project/<name>)", a message AWS does not emit for this operation.
Why: callers that retry on ResourceNotFoundException (or treat InvalidInputException as non-retryable client error) branch wrongly.
Fix: UpdateProjectVisibility handler — resolve the project and raise ResourceNotFoundException instead of pre-rejecting the ARN shape.
Traces: codebuild-update-project-visibility-arn-length-floor#task#5.

Cause 9 of 10: RetryBuild's returned build omits environment.customEntrypoint.
AWS: recorded behavior only — the retried Build echoes the originating build's environment, including customEntrypoint=true; the emulator's own model exposes the build environment on RetryBuild's output (Build).
Emulator: $.build.environment.customEntrypoint is absent from the 200 response.
Why: a retry is supposed to reproduce the original build's environment; a client comparing the retried build's environment to the original sees a field vanish.
Fix: RetryBuild handler — copy the full environment of the source build into the new build record.
Traces: codebuild-retry-build-id-length-floor#task#7.

Cause 10 of 10: BatchGetReports fabricates a test summary instead of reporting the empty one.
AWS: Smithy: TestReportSummary requires total, statusCounts (ReportStatusCounts map) and durationInNanoSeconds. For a report with no test cases recorded, AWS reports durationInNanoSeconds 0 and a statusCounts map carrying an explicit zero for each status key (ERROR, FAILED, SKIPPED, UNKNOWN alongside SUCCEEDED).
Emulator: durationInNanoSeconds is a synthesized non-zero value and the zero-valued statusCounts keys are omitted entirely.
Why: a client summing statusCounts keys gets KeyError/absent entries, and a duration that does not correspond to any executed test misleads reporting dashboards.
Fix: BatchGetReports' test-summary serializer/state — emit every status key with its count and do not invent a duration.
Traces: codebuild-test-case-page-size-ceiling#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 89.9%, 68 mismatched steps). Status/code divergences, expected -> actual:
- CreateProject: 400 InvalidInputException "Cannot override batch report mode when 'Report build statuses to source provider when your builds start and finish' is not selected" -> 200, $.__type and $.message absent
- CreateProject (retry): InvalidInputException + that message -> ResourceAlreadyExistsException 'Project already exists: arn:aws:codebuild:<region>:<account>:project/<name>'
- BatchGetProjects: projectsNotFound[0]=<project name>, projects empty -> projects[0] fully populated, projectsNotFound empty
- CreateProject (corrected): 200 with $.project -> 400, $.project missing
- UpdateReportGroup: 400 InvalidInputException 'Invalid encryption key' -> 200, no error members
- BatchGetReportGroups: exportConfig.exportConfigType 'NO_EXPORT' -> 'S3'
- BatchGetReportGroups: 400 InvalidInputException 'Report group name length cannot be less than 2 characters' -> 200
- UpdateProjectVisibility: ResourceNotFoundException 'Project does not exist.' -> InvalidInputException 'Invalid projectArn: <value> (expected arn:<partition>:codebuild:<region>:<account>:project/<name>)'
- RetryBuild: $.build.environment.customEntrypoint true -> missing
- BatchGetReports: testSummary.durationInNanoSeconds 0 -> 30000000; statusCounts.ERROR/FAILED/SKIPPED/UNKNOWN 0 -> missing
Model evidence (smithy_query, com-amazonaws-codebuild-codebuild-20161006): CreateProject/UpdateReportGroup/BatchGetReportGroups all model InvalidInputException at httpError 400; UpdateProjectVisibility models both InvalidInputException and ResourceNotFoundException; ProjectBuildBatchConfig.batchReportMode is documented as source-provider status reporting only; ReportGroupName is @length 2..128; TestReportSummary marks total, statusCounts and durationInNanoSeconds required.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay codebuild-project-batch-report-mode-needs-status-reporting step task#2: CreateProject with buildBatchConfig.batchReportMode set while the source does not report build status — the emulator answers 200 instead of 400 InvalidInputException. Continue through task#3, task#4 and task#5 to see the retry refused as ResourceAlreadyExistsException, the phantom project returned by BatchGetProjects, and the corrected CreateProject rejected.
3. Replay codebuild-report-group-export-encryption-key-min-length steps task#6 and task#7: UpdateReportGroup with an invalid export encryption key is accepted (200) and leaves exportConfigType='S3'.
4. Replay codebuild-report-group-name-length-bounds step task#6: BatchGetReportGroups with a report-group ARN whose name is 1 character returns 200 instead of 400.
5. Replay codebuild-update-project-visibility-arn-length-floor step task#5: UpdateProjectVisibility with a short non-ARN projectArn returns InvalidInputException instead of ResourceNotFoundException 'Project does not exist.'.
6. Replay codebuild-retry-build-id-length-floor step task#7 and codebuild-test-case-page-size-ceiling step task#7 and compare $.build.environment and $.reports[0].testSummary against the fixtures.
