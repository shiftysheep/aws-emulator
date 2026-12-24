Issue-Source: trace-sweep-divergence
Issue-Trace: batch-get-builds-empty-id-member-refused
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-get-builds-empty-id-member-refused codebuild-code-coverage-empty-and-malformed-report-arn codebuild-coverage-sort-key-enum codebuild-list-shared-projects-next-token-length-bound list-shared-projects-page-size-ceiling codebuild-project-visibility-empty-and-unassumable-role codebuild-update-project-visibility-arn-length-floor codebuild-put-resource-policy-resource-arn-length codebuild-report-group-name-length-bounds report-group-name-length-and-tag-count-edges codebuild-retry-build-id-length-floor start-build-environment-variable-type-outside-enum codebuild-start-build-batch-secondary-override-count-ceiling codebuild-start-build-batch-service-role-override-length-floor start-build-batch-queued-timeout-override-bounds
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|BatchGetBuilds|4xx->4xx|$.message
Issue-Key: codebuild|DescribeCodeCoverages|4xx->4xx|$.message
Issue-Key: codebuild|ListSharedProjects|4xx->4xx|$.message
Issue-Key: codebuild|UpdateProjectVisibility|4xx->4xx|$.message
Issue-Key: codebuild|PutResourcePolicy|4xx->4xx|$.message
Issue-Key: codebuild|CreateReportGroup|4xx->4xx|$.message
Issue-Key: codebuild|RetryBuild|4xx->4xx|$.message
Issue-Key: codebuild|StartBuild|4xx->4xx|$.message
Issue-Key: codebuild|StartBuildBatch|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# CodeBuild validation errors carry the wrong InvalidInputException message text across nine operations

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetBuilds

## Description
The emulator answers CodeBuild input-validation failures with the generic Smithy constraint-violation sentence ("N validation error detected: Value '<v>' at '<member>' failed to satisfy constraint: Member must ...") rather than the service-specific InvalidInputException message AWS words for that check. The HTTP status (400) and the error code (InvalidInputException) are already correct in every cause below; only the message text diverges, and the message is a requirement. An open issue, 20261209T141626Z-codebuild-serves-the-generic-smithy-constraint-message-instead.md, already owns this family for BatchDeleteBuilds, BatchGetReportGroups, BatchGetReports, DeleteResourcePolicy, ListProjects and ListSharedReportGroups; it does NOT carry the replay keys of the nine causes here, so they are filed as net-new and must each be closed.

9 causes.

Cause 1 of 9: BatchGetBuilds with an empty ids list.
AWS: Smithy: BatchGetBuilds.ids -> BuildIds, errors InvalidInputException (httpError 400). Recorded behavior shows AWS rejecting the empty/blank build id with HTTP 400, __type InvalidInputException and the fixed message "Build ID cannot be empty" (no variable parts).
Emulator: HTTP 400 / InvalidInputException with "1 validation error detected: Value '[]' at 'ids' failed to satisfy constraint: Member must satisfy constraint: [Member must have length greater than or equal to 1]".
Why: a client that matches on CodeBuild's documented message (or surfaces it to a user) sees framework text naming a Smithy member path that AWS never emits for this operation.
Fix: BatchGetBuilds input validation — emit the service-specific InvalidInputException message instead of letting the generic constraint renderer produce it.
Traces: batch-get-builds-empty-id-member-refused#task#1 (cluster also covers #task#3).

Cause 2 of 9: DescribeCodeCoverages with an empty reportArn.
AWS: Smithy: DescribeCodeCoverages.reportArn targets NonEmptyString (@length min 1), error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / fixed message "Invalid report ARN".
Emulator: 400 with "1 validation error detected: Value '' at 'reportArn' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: the same empty/malformed-ARN condition is reported with text no AWS SDK sample or runbook matches.
Fix: DescribeCodeCoverages validation.
Traces: codebuild-code-coverage-empty-and-malformed-report-arn#task#2 (cluster also covers codebuild-coverage-sort-key-enum#task#1 and #task#2).

Cause 3 of 9: ListSharedProjects with an empty nextToken.
AWS: Smithy: ListSharedProjects.nextToken targets NonEmptyString (@length min 1), error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / fixed message "Invalid continuation token specified." (trailing period is part of the fixed text).
Emulator: 400 with "1 validation error detected: Value '' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: pagination code that distinguishes an expired/!invalid token from a schema error cannot classify the failure.
Fix: ListSharedProjects pagination-token validation.
Traces: codebuild-list-shared-projects-next-token-length-bound#task#1 (cluster also covers list-shared-projects-page-size-ceiling#task#2).

Cause 4 of 9: UpdateProjectVisibility with an empty resourceAccessRole.
AWS: Smithy: UpdateProjectVisibility.resourceAccessRole targets NonEmptyString (@length min 1), error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / fixed message "Service role cannot be empty".
Emulator: 400 with "1 validation error detected: Value '' at 'resourceAccessRole' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: the message names the wire member name instead of the role concept AWS reports, so operators debugging a public-project rollout get a different diagnosis.
Fix: UpdateProjectVisibility validation.
Traces: codebuild-project-visibility-empty-and-unassumable-role#task#3 (cluster also covers #task#4 and codebuild-update-project-visibility-arn-length-floor#task#3, #task#4).

Cause 5 of 9: PutResourcePolicy with an empty resourceArn.
AWS: Smithy: PutResourcePolicy.resourceArn targets NonEmptyString (@length min 1), error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / fixed message "Resource ARN is invalid".
Emulator: 400 with "1 validation error detected: Value '' at 'resourceArn' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: resource-sharing clients cannot distinguish a malformed ARN from a schema rejection.
Fix: PutResourcePolicy validation.
Traces: codebuild-put-resource-policy-resource-arn-length#task#2.

Cause 6 of 9: CreateReportGroup with a name shorter than the floor.
AWS: Smithy: CreateReportGroup.name -> ReportGroupName @length min 2 max 128, error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / fixed message "Report group name length cannot be less than 2 characters" (the limit 2 is the modeled minimum, not a per-run value).
Emulator: 400 with "1 validation error detected: Value 's' at 'name' failed to satisfy constraint: Member must have length greater than or equal to 2" — it also echoes the submitted name, which AWS's message for this check does not.
Fix: CreateReportGroup name validation.
Traces: codebuild-report-group-name-length-bounds#task#1 (cluster also covers #task#4 and report-group-name-length-and-tag-count-edges#task#3).

Cause 7 of 9: RetryBuild with an empty id.
AWS: Smithy: RetryBuild.id targets NonEmptyString (@length min 1), error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / fixed message "Build ID cannot be empty".
Emulator: 400 with "1 validation error detected: Value '' at 'id' failed to satisfy constraint: Member must have length greater than or equal to 1".
Fix: RetryBuild validation.
Traces: codebuild-retry-build-id-length-floor#task#5.

Cause 8 of 9: StartBuild with an environmentVariablesOverride entry whose type is outside the enum.
AWS: Smithy: StartBuild.environmentVariablesOverride -> EnvironmentVariables; EnvironmentVariable.type -> EnvironmentVariableType enum (PARAMETER_STORE, SECRETS_MANAGER, PLAINTEXT); error InvalidInputException (400). Recorded behavior: 400 / InvalidInputException / message "Invalid environment variable type provided: <value>" — fixed text "Invalid environment variable type provided: " followed by the rejected value taken verbatim from the request (the recording shows it with "plaintext", i.e. a case-sensitive rejection of a lowercase enum value).
Emulator: 400 with "1 validation error detected: Value 'plaintext' at 'environmentVariablesOverride.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [PARAMETER_STORE, SECRETS_MANAGER, PLAINTEXT]".
Fix: StartBuild override validation (environment-variable type check).
Traces: start-build-environment-variable-type-outside-enum#task#3 (cluster also covers #task#4).

Cause 9 of 9: StartBuildBatch with more secondarySourcesOverride entries than the ceiling — the inverse spelling of the same defect.
AWS: Smithy: StartBuildBatch secondary-source override lists are @length min 0 max 12. Here the recording shows AWS DOES answer with the Java-rendered constraint sentence, whose variable part is the whole submitted list serialized as ProjectSource(type=..., location=..., gitCloneDepth=..., gitSubmodulesConfig=..., buildspec=..., auth=..., reportBuildStatus=..., buildStatusConfig=..., insecureSsl=..., sourceIdentifier=<id>) elements, one per submitted override, at the overridden member, with the ceiling (12) as the limit.
Emulator: 400 / InvalidInputException whose message differs from that rendering (the replay detail records the expected text and flags $.message as a value_mismatch).
Why: taken with the eight causes above, the emulator's message generator is simply not the CodeBuild one: it invents framework text where AWS is service-specific, and fails to reproduce AWS's rendering where AWS is framework-shaped. Clients and tests pinned to either form break.
Fix: StartBuildBatch override validation / the shared CodeBuild error-message renderer.
Traces: codebuild-start-build-batch-secondary-override-count-ceiling#task#1 (cluster also covers codebuild-start-build-batch-service-role-override-length-floor#task#5 and start-build-batch-queued-timeout-override-bounds#task#4, #task#5).

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 89.9%, 68 mismatched steps). Each cause is a mismatch cluster whose expected_status and actual_status are both 400 and whose only diverging key is $.message. Examples, expected -> actual:
- BatchGetBuilds: 'Build ID cannot be empty' -> "1 validation error detected: Value '[]' at 'ids' failed to satisfy constraint: Member must satisfy constraint: [Member must have length greater than or equal to 1]"
- DescribeCodeCoverages: 'Invalid report ARN' -> "1 validation error detected: Value '' at 'reportArn' failed to satisfy constraint: Member must have length greater than or equal to 1"
- ListSharedProjects: 'Invalid continuation token specified.' -> "1 validation error detected: Value '' at 'nextToken' ..."
- UpdateProjectVisibility: 'Service role cannot be empty' -> "1 validation error detected: Value '' at 'resourceAccessRole' ..."
- PutResourcePolicy: 'Resource ARN is invalid' -> "1 validation error detected: Value '' at 'resourceArn' ..."
- CreateReportGroup: 'Report group name length cannot be less than 2 characters' -> "1 validation error detected: Value 's' at 'name' failed to satisfy constraint: Member must have length greater than or equal to 2"
- RetryBuild: 'Build ID cannot be empty' -> "1 validation error detected: Value '' at 'id' ..."
- StartBuild: 'Invalid environment variable type provided: plaintext' -> "1 validation error detected: Value 'plaintext' at 'environmentVariablesOverride.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [PARAMETER_STORE, SECRETS_MANAGER, PLAINTEXT]"
- StartBuildBatch: AWS's ProjectSource(...)-rendered constraint message -> a different message
Model evidence: smithy_query on com-amazonaws-codebuild-codebuild-20161006 confirms every one of these members is modeled (NonEmptyString @length min 1, ReportGroupName @length 2..128, EnvironmentVariableType enum) and that each operation models InvalidInputException with httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture batch-get-builds-empty-id-member-refused, step task#1 (BatchGetBuilds with ids=[""]); observe the 400 body's message is the generic Smithy constraint sentence instead of 'Build ID cannot be empty'.
3. Replay the other causes the same way: codebuild-code-coverage-empty-and-malformed-report-arn#task#2, codebuild-list-shared-projects-next-token-length-bound#task#1, codebuild-project-visibility-empty-and-unassumable-role#task#3, codebuild-put-resource-policy-resource-arn-length#task#2, codebuild-report-group-name-length-bounds#task#1, codebuild-retry-build-id-length-floor#task#5, start-build-environment-variable-type-outside-enum#task#3, codebuild-start-build-batch-secondary-override-count-ceiling#task#1.
4. Compare $.message in each response against the fixture's expected message; $.__type and the 400 status already match.
