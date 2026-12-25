Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-batch-compute-types-allowed-unknown-type
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-batch-compute-types-allowed-unknown-type codebuild-cbnv-batch-get-by-arn-region-and-account-mistakes codebuild-cbnv-batch-get-malformed-requests codebuild-cbnv-batch-get-name-case-and-duplicates codebuild-cbnv-list-projects-enum-casing-then-describe codebuild-cbnv-reference-batch-get-by-name codebuild-cbnv-stale-project-after-delete codebuild-project-visibility-empty-and-unassumable-role update-project-batch-compute-type-empty-member-refused update-project-build-timeout-bounds codebuild-report-group-config-and-trend codebuild-report-group-create-get-delete codebuild-report-group-duplicate-name-refused codebuild-report-group-export-encryption-key-min-length codebuild-report-group-s3-export-bucket-length codebuild-report-group-update-invalid-input report-group-export-encryption-key-length codebuild-project-batch-report-mode-needs-status-reporting codebuild-report-group-export-packaging-values
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projects[*].tags
Issue-Key: codebuild|UpdateProject|2xx->2xx|$.project.tags
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[*].tags
Issue-Key: codebuild|UpdateReportGroup|2xx->2xx|$.reportGroup.tags
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgdef-b1a9de97"].exportConfig.s3Destination.encryptionKey
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgdef-b1a9de97"].exportConfig.s3Destination.packaging
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgzip-a6fb91f1"].exportConfig.s3Destination.encryptionKey
Issue-Related: 20261216T233226Z-codebuild-accepts-invalid-input-and-misreports-resulting-state.md
Issue-Related: 20261216T233226Z-codebuild-drops-modeled-defaults-and-configuration-fields-from.md
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: d7763e9e90bbd731e0fd0390a3f893979638d70f

# CodeBuild project and report-group reads omit the empty tags list and lose persisted configuration

> _Note: this issue was identified against the code base at commit `d7763e9e90bbd731e0fd0390a3f893979638d70f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetProjects

## Description
Every read-back and update path for CodeBuild projects and report groups answers HTTP 200 with a body that is missing members AWS always serves. The fault all ten causes share is that the Project/ReportGroup serializer only emits members whose stored value is non-empty: a project or report group with no tags omits `tags` entirely instead of serving the empty list AWS returns, and the same shape-level omission hides configuration sub-structures (buildBatchConfig.restrictions, s3Destination.encryptionKey/packaging, publicProjectAlias) and, where the emulator substitutes its own value, reports configuration the caller never asked for (buildBatchConfig.timeoutInMins, exportConfig.exportConfigType).

10 causes.

Cause 1 of 10: BatchGetProjects omits Project.tags for an untagged project.
AWS: Smithy: Project.tags -> TagList (@length min 0, max 50), "A list of tag key and value pairs associated with this build project". Recorded behavior: AWS serves `tags: []` for a project created without tags — the member is present and empty, never absent.
Emulator: $.projects[0].tags is absent from the 200 body.
Why: a client that reads `project.tags` to diff or reconcile tags gets a null where AWS gives an empty list, so tag-reconciliation code either NPEs or treats the project as un-queryable rather than untagged.
Fix: the BatchGetProjects response serializer / the project record's tag field — emit TagList even when empty.
Traces: codebuild-batch-compute-types-allowed-unknown-type#task#6 (cluster covers 14 steps across 11 fixtures, e.g. codebuild-cbnv-batch-get-name-case-and-duplicates#task#4, codebuild-cbnv-stale-project-after-delete#task#3).

Cause 2 of 10: UpdateProject omits project.tags in its own response.
AWS: UpdateProject returns the updated Project, so `tags: []` is present for an untagged project.
Emulator: $.project.tags is absent from the 200 body.
Why: the update response is the caller's confirmation of the post-update project; a missing tags member makes an untagged project indistinguishable from one whose tags the emulator failed to read.
Fix: UpdateProject's response serializer (same Project serializer as cause 1).
Traces: update-project-batch-compute-type-empty-member-refused#task#6 (cluster also covers update-project-build-timeout-bounds#task#6 and #task#7).

Cause 3 of 10: BatchGetReportGroups omits ReportGroup.tags for an untagged report group.
AWS: Smithy: ReportGroup.tags -> TagList (@length min 0, max 50). Recorded behavior: AWS serves `tags: []`.
Emulator: $.reportGroups[0].tags is absent.
Why: same client-side null-vs-empty break as cause 1, on the report-group read path.
Fix: the ReportGroup serializer / report-group store tag field.
Traces: codebuild-report-group-config-and-trend#task#2 (cluster covers 8 steps, e.g. codebuild-report-group-create-get-delete#task#2, codebuild-report-group-update-invalid-input#task#4).

Cause 4 of 10: UpdateReportGroup omits reportGroup.tags in its own response.
AWS: UpdateReportGroup returns the updated ReportGroup with `tags: []` when it has no tags.
Emulator: $.reportGroup.tags is absent.
Why: an UpdateReportGroup that clears or never set tags cannot be confirmed from the response.
Fix: UpdateReportGroup's response serializer.
Traces: codebuild-report-group-config-and-trend#task#3 (cluster also covers codebuild-report-group-export-encryption-key-min-length#task#8).

Cause 5 of 10: BatchGetProjects drops buildBatchConfig.restrictions and reports a timeoutInMins the request never set (also omits tags).
AWS: Smithy: ProjectBuildBatchConfig.restrictions -> BatchRestrictions (maximumBuildsAllowed, computeTypesAllowed, fleetsAllowed) and ProjectBuildBatchConfig.timeoutInMins -> WrapperInt. A project created with a restrictions block and an explicit batch timeout reads back with exactly those values.
Emulator: $.projects[0].buildBatchConfig.restrictions is missing, $.projects[0].buildBatchConfig.timeoutInMins is the emulator's own ceiling (2160) instead of the value the CreateProject request carried, and $.projects[0].tags is absent.
Why: the batch concurrency ceiling and batch timeout a client configured silently revert, so guardrails it believes it set are not in effect and cannot be verified.
Fix: the project store's ProjectBuildBatchConfig record — persist restrictions and stop overwriting timeoutInMins with a default.
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#6.

Cause 6 of 10: UpdateProject's response omits buildBatchConfig.restrictions (and tags).
AWS: UpdateProject echoes the submitted buildBatchConfig, including restrictions.
Emulator: $.project.buildBatchConfig.restrictions and $.project.tags are both absent from the 200 body.
Why: the update reports success while the restriction block it carried was discarded.
Fix: UpdateProject's buildBatchConfig handling/serializer.
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#7.

Cause 7 of 10: BatchGetProjects after that update still omits buildBatchConfig.restrictions (and tags).
AWS: the read-back project carries the restrictions set by the preceding UpdateProject.
Emulator: $.projects[0].buildBatchConfig.restrictions is missing, confirming the loss is in stored state and not only in the update response.
Fix: the project store (persistence of BatchRestrictions).
Traces: codebuild-project-batch-report-mode-needs-status-reporting#task#8.

Cause 8 of 10: BatchGetProjects omits Project.publicProjectAlias for a publicly visible project (and omits tags).
AWS: Smithy: Project.publicProjectAlias -> NonEmptyString (@length min 1), "Contains the project identifier used with the public build APIs". After the project's visibility is made public, AWS returns that alias on every read; its exact value is generated per environment, its presence is the requirement.
Emulator: $.projects[0].publicProjectAlias is absent.
Why: the alias is the only handle a caller has on the project's public build endpoint, so no API path exposes it and the public-visibility flow has no usable result.
Fix: the project store / BatchGetProjects serializer — persist and emit the alias minted when visibility becomes public.
Traces: codebuild-project-visibility-empty-and-unassumable-role#task#7.

Cause 9 of 10: BatchGetReportGroups reports exportConfig.exportConfigType=S3 for a report group whose export configuration is NO_EXPORT (and omits tags).
AWS: Smithy: ReportExportConfig.exportConfigType -> ReportExportConfigType, values S3 | NO_EXPORT, documented "NO_EXPORT: The report results are not exported." The read-back report group reports the configured type verbatim.
Emulator: $.reportGroups[0].exportConfigType is 'S3' where 'NO_EXPORT' was configured — the emulator appears to infer the type from the presence of a previously supplied s3Destination instead of storing the configured exportConfigType.
Why: a client that reads the report group to confirm reports are NOT being exported to S3 is told they are, inverting a data-residency decision.
Fix: the report-group store / UpdateReportGroup export-config handling — store exportConfigType as configured rather than deriving it.
Traces: codebuild-report-group-export-encryption-key-min-length#task#7.

Cause 10 of 10: BatchGetReportGroups omits s3Destination.encryptionKey, and the defaulted s3Destination.packaging, on report-group read-back.
AWS: Smithy: S3ReportExportConfig.encryptionKey -> NonEmptyString (@length min 1) and S3ReportExportConfig.packaging -> ReportPackagingType, documented "NONE: CodeBuild creates the raw data in the output bucket. This is the default if packaging is not specified." Recorded behavior: AWS serves the export encryption key (the account/region managed S3 KMS alias ARN of the form arn:aws:kms:<region>:<account>:alias/aws/s3 when the request named none — region and account are environment values, the alias path is fixed) and packaging=NONE where it defaulted.
Emulator: encryptionKey is missing for both report groups in the batch and packaging is missing for the one that defaulted it.
Why: a client cannot tell whether exported report data is encrypted or whether it will be zipped, and the default-vs-explicit distinction AWS exposes is invisible.
Fix: the report-group export-config defaulting/serializer.
Traces: codebuild-report-group-export-packaging-values#task#6.

Related open issues, none of which owns these replay keys (the replay reports owned_by empty for all ten clusters, because the diverging key set now includes the tags omission): 20261216T233226Z-codebuild-drops-modeled-defaults-and-configuration-fields-from.md describes the restrictions/timeoutInMins/publicProjectAlias/export-field omissions on neighbouring steps, and 20261218T074107Z-codebuild-batchgetreportgroups-omits-s3destination-encryptionkey-and-packaging.md / 20261217T061822Z-codebuild-batchgetreportgroups-omits-s3destination-encryptionkey-and-packaging-on-report.md describe the s3Destination omission; the tags omission of causes 1-4 is covered by none of them.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 674 steps, 578 passed, score 85.8%). All ten clusters are verdict=mismatch with expected_status 200 and actual_status 200; the diverging keys are response members:
- BatchGetProjects: $.projects[0].tags missing (expected []) — 14 affected steps across 11 fixtures
- UpdateProject: $.project.tags missing (expected []) — 3 affected steps
- BatchGetReportGroups: $.reportGroups[0].tags missing (expected []) — 8 affected steps
- UpdateReportGroup: $.reportGroup.tags missing (expected []) — 2 affected steps
- BatchGetProjects: $.projects[0].buildBatchConfig.restrictions missing (expected {'maximumBuildsAllowed': 100}); $.projects[0].buildBatchConfig.timeoutInMins value_mismatch (expected 30, got 2160); $.projects[0].tags missing
- UpdateProject: $.project.buildBatchConfig.restrictions missing; $.project.tags missing
- BatchGetProjects: $.projects[0].buildBatchConfig.restrictions missing; $.projects[0].tags missing
- BatchGetProjects: $.projects[0].publicProjectAlias missing; $.projects[0].tags missing
- BatchGetReportGroups: $.reportGroups[0].exportConfig.exportConfigType value_mismatch (expected 'NO_EXPORT', got 'S3'); $.reportGroups[0].tags missing
- BatchGetReportGroups: $.reportGroups[...pkgzip...].exportConfig.s3Destination.encryptionKey missing, $.reportGroups[...pkgdef...].exportConfig.s3Destination.encryptionKey missing and ...s3Destination.packaging missing (expected 'NONE')
Model evidence (smithy_query on services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): Project.tags and ReportGroup.tags target TagList with @length min 0; ProjectBuildBatchConfig models restrictions (BatchRestrictions) and timeoutInMins; Project.publicProjectAlias is modeled as NonEmptyString; ReportExportConfigType values are S3 and NO_EXPORT; S3ReportExportConfig models encryptionKey and documents packaging default NONE.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1/2: replay codebuild-batch-compute-types-allowed-unknown-type task#6 (BatchGetProjects on an untagged project) and update-project-batch-compute-type-empty-member-refused task#6 (UpdateProject) — neither body contains a `tags` member where AWS returns [].
3. Cause 3/4: replay codebuild-report-group-config-and-trend task#2 (BatchGetReportGroups) and task#3 (UpdateReportGroup) — no `tags` member.
4. Cause 5/6/7: replay codebuild-project-batch-report-mode-needs-status-reporting task#6, task#7, task#8 — a project configured with buildBatchConfig.restrictions and an explicit timeoutInMins reads back with no restrictions and timeoutInMins=2160.
5. Cause 8: replay codebuild-project-visibility-empty-and-unassumable-role task#7 — BatchGetProjects on the now-public project returns no publicProjectAlias.
6. Cause 9: replay codebuild-report-group-export-encryption-key-min-length task#7 — the report group reads back exportConfigType='S3' where 'NO_EXPORT' was configured.
7. Cause 10: replay codebuild-report-group-export-packaging-values task#6 — BatchGetReportGroups omits s3Destination.encryptionKey for both groups and packaging for the group that defaulted it.
