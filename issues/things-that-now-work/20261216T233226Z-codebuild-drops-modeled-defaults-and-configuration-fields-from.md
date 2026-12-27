Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-create-project-environment-variable-name-length-floor
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-create-project-environment-variable-name-length-floor codebuild-report-group-export-packaging-values codebuild-project-batch-report-mode-needs-status-reporting codebuild-project-visibility-empty-and-unassumable-role codebuild-update-project-visibility-arn-length-floor
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|CreateProject|2xx->2xx|$.project.environment.environmentVariables[*].type
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projects[*].environment.environmentVariables[*].type
Issue-Key: codebuild|CreateReportGroup|2xx->2xx|$.reportGroup.exportConfig.s3Destination.encryptionKey
Issue-Key: codebuild|CreateReportGroup|2xx->2xx|$.reportGroup.exportConfig.s3Destination.packaging
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgdef-f8d58740"].exportConfig.s3Destination.encryptionKey
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgdef-f8d58740"].exportConfig.s3Destination.packaging
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgzip-a875df4e"].exportConfig.s3Destination.encryptionKey
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projects[*].buildBatchConfig.restrictions
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projects[*].buildBatchConfig.timeoutInMins
Issue-Key: codebuild|UpdateProject|2xx->2xx|$.project.buildBatchConfig.restrictions
Issue-Key: codebuild|UpdateProjectVisibility|2xx->2xx|$.publicProjectAlias
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projects[*].publicProjectAlias
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# CodeBuild drops modeled defaults and configuration fields from project and report-group responses and state

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
Across CreateProject, UpdateProject, BatchGetProjects, CreateReportGroup, BatchGetReportGroups and UpdateProjectVisibility the emulator returns HTTP 200 with a body that omits fields AWS always serves: documented defaults it is supposed to materialize, sub-structures the request supplied that it never persisted, and an output member it never produces at all. Every cause below is a 200->200 mismatch on a missing (or wrong) response member, so a client reading the response cannot see configuration it just set.

10 causes.

Cause 1 of 10: CreateProject does not materialize the default environment-variable type.
AWS: Smithy: ProjectEnvironment.environmentVariables -> EnvironmentVariables of EnvironmentVariable; EnvironmentVariable.type -> EnvironmentVariableType, documented "PLAINTEXT: An environment variable in plain text format. This is the default value." AWS echoes type=PLAINTEXT in the created project when the request omits it.
Emulator: $.project.environment.environmentVariables[0].type is absent from the 200 response.
Why: a client that reads back the project to decide whether a variable is a secret reference or plaintext sees no type at all and must guess.
Fix: CreateProject's response serializer/state — apply the modeled default when storing the environment variable.
Traces: codebuild-create-project-environment-variable-name-length-floor#task#4.

Cause 2 of 10: the same missing default survives into BatchGetProjects.
AWS: BatchGetProjects returns the stored Project, so environmentVariables[].type is PLAINTEXT there too.
Emulator: $.projects[0].environment.environmentVariables[0].type is absent.
Why: confirms the default is missing from stored state, not only from the create response, so no read path ever reports it.
Fix: the project store's environment-variable record.
Traces: codebuild-create-project-environment-variable-name-length-floor#task#5.

Cause 3 of 10: CreateReportGroup drops s3Destination.encryptionKey.
AWS: Smithy: ReportExportConfig.s3Destination -> S3ReportExportConfig.encryptionKey (NonEmptyString, @length min 1). Recorded behavior: AWS returns the export configuration's encryption key in reportGroup.exportConfig.s3Destination.encryptionKey — the default S3 KMS alias ARN for the account/region when the request does not name one (arn:aws:kms:<region>:<account>:alias/aws/s3; the region and account are environment values, the alias path is fixed).
Emulator: that member is missing from the 200 body.
Fix: CreateReportGroup's export-config handling/serializer.
Traces: codebuild-report-group-export-packaging-values#task#4.

Cause 4 of 10: CreateReportGroup also drops s3Destination.packaging.
AWS: Smithy: S3ReportExportConfig.packaging -> ReportPackagingType, documented "NONE: CodeBuild creates the raw data in the output bucket. This is the default if packaging is not specified." AWS returns packaging=NONE (plus the encryptionKey of cause 3) when the request omits packaging.
Emulator: both packaging and encryptionKey are missing from the 200 body.
Why: the default-vs-explicit distinction AWS exposes is invisible, so a client cannot tell whether reports will be zipped.
Fix: CreateReportGroup export-config defaulting.
Traces: codebuild-report-group-export-packaging-values#task#5.

Cause 5 of 10: BatchGetReportGroups serves the same report groups without those export fields.
AWS: BatchGetReportGroups returns each stored ReportGroup, so exportConfig.s3Destination.encryptionKey (and packaging where defaulted) are present.
Emulator: encryptionKey missing for both report groups in the batch and packaging missing for the one that defaulted it.
Why: shows the export config is stored incomplete, so the omission is permanent.
Fix: the report-group store / BatchGetReportGroups serializer.
Traces: codebuild-report-group-export-packaging-values#task#6.

Cause 6 of 10: buildBatchConfig.restrictions is dropped and buildBatchConfig.timeoutInMins is not honored.
AWS: Smithy: ProjectBuildBatchConfig.restrictions -> BatchRestrictions (maximumBuildsAllowed, computeTypesAllowed, fleetsAllowed) and ProjectBuildBatchConfig.timeoutInMins -> WrapperInt. A project created with restrictions and an explicit timeoutInMins reports exactly those values back.
Emulator: $.projects[0].buildBatchConfig.restrictions is missing, and timeoutInMins is the emulator's own value (2160) rather than the value the request set.
Why: a batch build's concurrency ceiling and timeout silently revert, so a client cannot verify the guardrails it configured.
Fix: the project store's ProjectBuildBatchConfig record (persist restrictions; stop overwriting timeoutInMins with a default).
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#6.

Cause 7 of 10: UpdateProject's own response omits buildBatchConfig.restrictions.
AWS: UpdateProject returns the updated Project including buildBatchConfig.restrictions as submitted.
Emulator: $.project.buildBatchConfig.restrictions is missing from the 200 body.
Why: the update appears to have applied while the restriction block was discarded.
Fix: UpdateProject handler/serializer for ProjectBuildBatchConfig.
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#7.

Cause 8 of 10: BatchGetProjects after that update still omits buildBatchConfig.restrictions.
AWS: the read-back project carries restrictions.
Emulator: $.projects[0].buildBatchConfig.restrictions is missing.
Why: confirms cause 7 is a persistence loss rather than a response-only omission.
Fix: the project store.
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#8.

Cause 9 of 10: UpdateProjectVisibility never returns publicProjectAlias.
AWS: Smithy: UpdateProjectVisibility output members are projectArn, publicProjectAlias (NonEmptyString @length min 1) and projectVisibility. When a project is made publicly readable, AWS returns the generated public alias (its exact value is per-environment and is not asserted; its presence is).
Emulator: $.publicProjectAlias is absent from the 200 response.
Why: the alias is the only way a caller learns the public build-badge/landing URL for the project; without it the public-visibility flow has no usable result.
Fix: UpdateProjectVisibility handler — generate and return the alias.
Traces: codebuild-project-visibility-empty-and-unassumable-role#task#6 (cluster also covers codebuild-update-project-visibility-arn-length-floor#task#6).

Cause 10 of 10: BatchGetProjects omits Project.publicProjectAlias for a public project.
AWS: the project read back after a PUBLIC_READ visibility change carries publicProjectAlias (the same alias returned by UpdateProjectVisibility).
Emulator: $.projects[0].publicProjectAlias is missing.
Why: no API path exposes the alias, so a client cannot correlate a project with its public endpoint.
Fix: the project store / BatchGetProjects serializer.
Traces: codebuild-project-visibility-empty-and-unassumable-role#task#7 (cluster also covers codebuild-update-project-visibility-arn-length-floor#task#7).

## Evidence
Replay of trace set simparity-wire-aws-v1. All ten clusters are verdict=mismatch with expected_status 200 and actual_status 200; the diverging keys are response members:
- CreateProject: $.project.environment.environmentVariables[0].type missing (expected 'PLAINTEXT')
- BatchGetProjects: $.projects[0].environment.environmentVariables[0].type missing (expected 'PLAINTEXT')
- CreateReportGroup: $.reportGroup.exportConfig.s3Destination.encryptionKey missing (expected the account/region aws/s3 alias ARN)
- CreateReportGroup: ...s3Destination.encryptionKey AND ...s3Destination.packaging missing (expected 'NONE')
- BatchGetReportGroups: encryptionKey missing on two report groups, packaging missing on one
- BatchGetProjects: $.projects[0].buildBatchConfig.restrictions missing (expected {'maximumBuildsAllowed': 100}); $.projects[0].buildBatchConfig.timeoutInMins value_mismatch (expected 30, got 2160)
- UpdateProject: $.project.buildBatchConfig.restrictions missing
- BatchGetProjects: $.projects[0].buildBatchConfig.restrictions missing
- UpdateProjectVisibility: $.publicProjectAlias missing
- BatchGetProjects: $.projects[0].publicProjectAlias missing
Model evidence (smithy_query, com-amazonaws-codebuild-codebuild-20161006): EnvironmentVariable.type documents PLAINTEXT as the default; S3ReportExportConfig documents packaging NONE as the default and models encryptionKey; ProjectBuildBatchConfig models restrictions (BatchRestrictions) and timeoutInMins; UpdateProjectVisibility's output models publicProjectAlias.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay codebuild-create-project-environment-variable-name-length-floor steps task#4 and task#5: CreateProject with an environmentVariables entry that omits type, then BatchGetProjects — neither response carries type=PLAINTEXT.
3. Replay codebuild-report-group-export-packaging-values steps task#4, task#5, task#6: CreateReportGroup with an S3 export config (one omitting packaging), then BatchGetReportGroups — s3Destination.encryptionKey (and packaging) are absent.
4. Replay codebuild-project-batch-report-mode-needs-status-reporting steps task#6, task#7, task#8: read back and update a project with buildBatchConfig.restrictions and timeoutInMins — restrictions never appears and timeoutInMins reverts to 2160.
5. Replay codebuild-project-visibility-empty-and-unassumable-role steps task#6 and task#7: UpdateProjectVisibility to a public visibility, then BatchGetProjects — publicProjectAlias is absent from both.
