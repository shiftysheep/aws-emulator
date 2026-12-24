Issue-Source: trace-sweep-divergence
Issue-Trace: advanced-prompt-optimization-job-stop-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: advanced-prompt-optimization-job-stop-refusals bedrock-cancel-build-workflow-identifier-validation bedrock-ar-policy-get-arn-length-bound bedrock-archived-project-data-retention-storage-delete bedrock-project-data-retention-storage-refusals bedrock-project-retention-storage-destination-mismatch bedrock-project-retention-storage-not-found-forms project-retention-storage-unset-reads-and-idempotent-delete bedrock-project-retention-storage-validation-before-lookup bedrock-automated-reasoning-import-build-assets-and-annotations bedrock-prompt-optimization-job-get-identifier-pattern-edge
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|StopAdvancedPromptOptimizationJob|4xx->4xx|$.message
Issue-Key: bedrock|CancelAutomatedReasoningPolicyBuildWorkflow|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicy|4xx->4xx|$.message
Issue-Key: bedrock|GetProjectDataRetentionStorage|4xx->4xx|$.message
Issue-Key: bedrock|GetProjectDataRetentionStorage|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|GetProjectDataRetentionStorage|4xx->4xx|status
Issue-Key: bedrock|PutProjectDataRetentionStorage|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|4xx->4xx|$.message
Issue-Key: bedrock|GetAdvancedPromptOptimizationJob|4xx->4xx|$.message
Issue-Related: 20261222T152004Z-bedrock-cross-account-resource-arns-are-answered-404.md
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 396c96947aa3576486f255fcb90199ecd105118a

# bedrock error responses diverge in constraint order, message wording and status class (8 causes)

> _Note: this issue was identified against the code base at commit `396c96947aa3576486f255fcb90199ecd105118a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopAdvancedPromptOptimizationJob

## Description
The bedrock control plane answers eight distinct classes of refusal differently from AWS. Each cause below is an independent defect and must be closed on its own; a fixer must close all EIGHT before submitting.

Cause 1 of 8: StopAdvancedPromptOptimizationJob orders the two constraint violations of one member backwards.
AWS: Smithy: StopAdvancedPromptOptimizationJob.jobIdentifier is @httpLabel @required with @length max 1011 and @pattern ^((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:advanced-prompt-optimization-job/)?[a-z0-9]{12})$; modeled error ValidationException (httpError 400). When one member violates both constraints AWS emits one 400 ValidationException whose message is "<N> validation errors detected: " followed by one clause per violation joined with "; ", with the LENGTH clause first and the PATTERN clause second: "2 validation errors detected: Value at 'jobIdentifier' failed to satisfy constraint: Member must have length less than or equal to <max>; Value at 'jobIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text: "validation errors detected:", "failed to satisfy constraint: Member must have length less than or equal to", "failed to satisfy constraint: Member must satisfy regular expression pattern:". Variable parts: the violation count, the member name, the @length max and the @pattern, all taken from the model and the request.
Emulator: status 400 and both clauses are present, but they are emitted in the reverse order - the pattern clause first, the length clause second.
Why: a client or SDK test that compares the ValidationException message, or that parses the first clause to decide which input rule it broke, is told the value's shape is wrong when AWS tells it the value is too long. The two orders are different messages for the same request.
Fix: the shared bedrock ValidationException message builder that renders the per-member constraint clauses - it must order a member's violations length-before-pattern.
Traces: advanced-prompt-optimization-job-stop-refusals#task#1.

Cause 2 of 8: CancelAutomatedReasoningPolicyBuildWorkflow orders the same two violations backwards for buildWorkflowId.
AWS: Smithy: CancelAutomatedReasoningPolicyBuildWorkflow.buildWorkflowId is @httpLabel @required with @length max 36 and @pattern ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$; modeled error ValidationException (400). AWS reports "2 validation errors detected: Value at 'buildWorkflowId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'buildWorkflowId' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" - length clause first.
Emulator: pattern clause first, length clause second.
Why: same as cause 1, on a second operation, which shows the ordering is a property of the shared builder and not of one handler.
Fix: the same shared ValidationException clause ordering; verify after the cause-1 fix that this operation also reorders.
Traces: bedrock-cancel-build-workflow-identifier-validation#task#3.

Cause 3 of 8: GetAutomatedReasoningPolicy answers a malformed policyArn with the generic constraint template instead of AWS's ARN sentence.
AWS: Smithy: GetAutomatedReasoningPolicy.policyArn is @httpLabel @required with @length 1..2048 and @pattern ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$; modeled error ValidationException (400). Recorded behavior: for a policyArn that is not a well-formed automated-reasoning-policy ARN, AWS answers 400 ValidationException with the fixed sentence "The provided ARN is invalid." and emits no per-member constraint clause at all. The whole message is fixed text with no variable part.
Emulator: 400 with "1 validation error detected: Value at 'policyArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?".
Why: a client that keys off AWS's ARN sentence sees an unrecognized message, and the emulator leaks the raw model pattern into a message AWS never puts it in.
Fix: GetAutomatedReasoningPolicy's input validation / refusal mapping - identifier-shaped members must raise the ARN sentence, not the generic per-member template. Open issue 20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md records this same fault family for other bedrock operations but does not carry this operation's replay key, so this cause is net-new and is NOT closed by it.
Traces: bedrock-ar-policy-get-arn-length-bound#task#5.

Cause 4 of 8: GetProjectDataRetentionStorage reports a missing project when the project exists but has no retention-storage configuration.
AWS: Smithy: GetProjectDataRetentionStorage (GET /v1/projects/{projectIdentifier}/data_retention/storage/{modelProvider}) models ResourceNotFoundException (httpError 404). Recorded behavior only: when the named project resolves but no retention-storage configuration is set for the requested scope and modelProvider - including a project that was archived, and a project whose configuration was just deleted by an idempotent delete - AWS answers 404 with the fixed sentence "No retention storage configuration exists for this scope and provider." The whole sentence is fixed text; nothing in it comes from the request.
Emulator: 404 with "The requested project was not found.", which is AWS's wording for a projectIdentifier that resolves to no project at all.
Why: the two conditions are conflated, so a client cannot tell an existing-but-unconfigured project from a nonexistent one. Provisioning code that branches on this 404 will try to (re)create a project that already exists instead of writing the retention configuration.
Fix: the GetProjectDataRetentionStorage handler's lookup order and error selection - resolve the project first and, when it resolves, report configuration-absent rather than project-absent.
Traces: 13 steps in this cluster - bedrock-archived-project-data-retention-storage-delete#task#7; bedrock-project-data-retention-storage-refusals#task#2, #task#9, #task#12, #task#14; bedrock-project-retention-storage-destination-mismatch#task#6, #task#7; bedrock-project-retention-storage-not-found-forms#task#2, #task#3, #task#5, #task#6; project-retention-storage-unset-reads-and-idempotent-delete#task#2, #task#4.

Cause 5 of 8: GetProjectDataRetentionStorage answers a wrong-region project ARN 404 ResourceNotFoundException where AWS refuses it 400 ValidationException before any lookup.
AWS: Smithy: projectIdentifier @pattern ^([a-zA-Z0-9_-]+|arn:aws(-[^:]+)?:bedrock:[0-9a-z-]{1,20}:[0-9]{12}:project/[a-zA-Z0-9_-]+)$; modeled errors ValidationException (400) and ResourceNotFoundException (404). Recorded behavior: a projectIdentifier that is a syntactically valid project ARN whose region is not the endpoint's region is refused 400 ValidationException with the fixed sentence "The provided ARN is invalid for the service region" - the region check runs as request validation, before the project is looked up.
Emulator: 404 with x-amzn-errortype: ResourceNotFoundException and message "The requested project was not found.".
Why: both the HTTP status and the error code differ, so a client's retry/branch logic takes the not-found path for what AWS calls a malformed request; a caller that pointed at the wrong region is told the project is missing and may create a duplicate.
Fix: the request-validation stage for projectIdentifier on this operation - the ARN region check must precede the state lookup and raise ValidationException.
Traces: bedrock-project-data-retention-storage-refusals#task#13.

Cause 6 of 8: PutProjectDataRetentionStorage rewords the amazon_managed/storageConfiguration conflict refusal.
AWS: Smithy: PutProjectDataRetentionStorage.storageDestination (@required enum DataRetentionStorageDestination) and the optional storageConfiguration; modeled error ValidationException (400). Recorded behavior: when storageConfiguration is supplied while storageDestination is amazon_managed, AWS answers 400 ValidationException with "storageConfiguration must not be provided when storageDestination is amazon_managed." Fixed text: "must not be provided when" and "is"; the variable parts are the two member names (storageConfiguration, storageDestination) and the destination token taken from the request (amazon_managed).
Emulator: 400 with the paraphrase "You must not provide a storage configuration when the storage destination is amazon_managed." - prose instead of member names.
Why: AWS names the exact wire members a client must change; the emulator's sentence names neither, so a client (or a generated error-mapping test) cannot locate the offending member from the message.
Fix: PutProjectDataRetentionStorage's input validation message - emit the member-named sentence.
Traces: bedrock-project-data-retention-storage-refusals#task#7, #task#8; bedrock-project-retention-storage-destination-mismatch#task#2, #task#3; bedrock-project-retention-storage-validation-before-lookup#task#2, #task#3.

Cause 7 of 8: GetAutomatedReasoningPolicyBuildWorkflowResultAssets rewords the missing-asset 404.
AWS: Smithy: GetAutomatedReasoningPolicyBuildWorkflowResultAssets takes assetType (@httpQuery, @required) and optional assetId and models ResourceNotFoundException (httpError 404). Recorded behavior only: when the requested result asset does not exist for the build workflow, AWS answers 404 with the fixed sentence "Build result asset was not found". The sentence is entirely fixed text.
Emulator: 404 with "No assets found".
Why: the message a client surfaces or matches on differs from AWS's, and the emulator's plural phrasing describes the workflow as having no assets at all rather than this asset being absent.
Fix: the ResourceNotFoundException message for this operation's asset lookup. Open issue 20261219T115617Z-bedrock-getautomatedreasoningpolicybuildworkflowresultassets-refuses-with-the-wrong-error-class.md records other refusal defects on this operation but does not carry this replay key, so this cause is net-new and is NOT closed by it.
Traces: bedrock-automated-reasoning-import-build-assets-and-annotations#task#8.

Cause 8 of 8: GetAdvancedPromptOptimizationJob answers a cross-account job ARN 404 ResourceNotFoundException where AWS denies it 403.
AWS: Smithy: GetAdvancedPromptOptimizationJob.jobIdentifier accepts a full advanced-prompt-optimization-job ARN; the operation models AccessDeniedException (httpError 403) and ResourceNotFoundException (httpError 404). Recorded behavior: when jobIdentifier is a well-formed job ARN whose account is not the caller's, AWS answers 403 with the fixed sentence "The provided resource ARN is from a different account." - the account mismatch is decided before the resource is looked up. The sentence is entirely fixed text.
Emulator: 404 with x-amzn-errortype: ResourceNotFoundException and "Cannot find advanced prompt optimization job <jobArn>.", i.e. it looks the ARN up in its own account and reports absence.
Why: status and error class both differ. A client distinguishing "not authorized for another account's resource" from "resource gone" takes the wrong branch, and a cross-account probe is told the resource does not exist, which also leaks a negative existence answer AWS withholds.
Fix: the identifier-resolution stage for this operation - compare the ARN's account to the caller's and raise AccessDeniedException before the state lookup. Open issue 20261222T152004Z-bedrock-cross-account-resource-arns-are-answered-404.md records this family for other bedrock operations but does not carry this operation's replay key, so this cause is net-new and is NOT closed by it.
Traces: bedrock-prompt-optimization-job-get-identifier-pattern-edge#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (137 fixtures, 768 steps, 659 passed, score 85.8%). Eight net-new divergence clusters on service bedrock, none carrying stub_path or owned_by:

1) StopAdvancedPromptOptimizationJob, advanced-prompt-optimization-job-stop-refusals#task#1, status 400 -> 400, $.message:
   expected: "2 validation errors detected: Value at 'jobIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1011; Value at 'jobIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:advanced-prompt-optimization-job/)?[a-z0-9]{12})"
   actual:   "2 validation errors detected: Value at 'jobIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:advanced-prompt-optimization-job/)?[a-z0-9]{12}); Value at 'jobIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1011"

2) CancelAutomatedReasoningPolicyBuildWorkflow, bedrock-cancel-build-workflow-identifier-validation#task#3, status 400 -> 400, $.message:
   expected: "2 validation errors detected: Value at 'buildWorkflowId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'buildWorkflowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}"
   actual:   the same two clauses with the pattern clause first and the length clause second

3) GetAutomatedReasoningPolicy, bedrock-ar-policy-get-arn-length-bound#task#5, status 400 -> 400, $.message:
   expected: 'The provided ARN is invalid.'
   actual:   "1 validation error detected: Value at 'policyArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?"

4) GetProjectDataRetentionStorage, bedrock-archived-project-data-retention-storage-delete#task#7 (13 steps in the cluster), status 404 -> 404, $.message:
   expected: 'No retention storage configuration exists for this scope and provider.'
   actual:   'The requested project was not found.'

5) GetProjectDataRetentionStorage, bedrock-project-data-retention-storage-refusals#task#13:
   expected: status 400, $.message 'The provided ARN is invalid for the service region'
   actual:   status 404, $headers.x-amzn-errortype 'ResourceNotFoundException', $.message 'The requested project was not found.'

6) PutProjectDataRetentionStorage, bedrock-project-data-retention-storage-refusals#task#7 (6 steps in the cluster), status 400 -> 400, $.message:
   expected: 'storageConfiguration must not be provided when storageDestination is amazon_managed.'
   actual:   'You must not provide a storage configuration when the storage destination is amazon_managed.'

7) GetAutomatedReasoningPolicyBuildWorkflowResultAssets, bedrock-automated-reasoning-import-build-assets-and-annotations#task#8, status 404 -> 404, $.message:
   expected: 'Build result asset was not found'
   actual:   'No assets found'

8) GetAdvancedPromptOptimizationJob, bedrock-prompt-optimization-job-get-identifier-pattern-edge#task#3:
   expected: status 403, $.message 'The provided resource ARN is from a different account.'
   actual:   status 404, $headers.x-amzn-errortype 'ResourceNotFoundException', $.message 'Cannot find advanced prompt optimization job <jobArn>.'

Model grounding (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json): jobIdentifier @length max 1011 + @pattern; buildWorkflowId @length max 36 + @pattern; policyArn @length 1..2048 + @pattern; projectIdentifier @pattern accepting a bare name or a project ARN; every operation above models ValidationException (400), ResourceNotFoundException (404) and AccessDeniedException (403).

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and inspect these steps:

Cause 1: fixture advanced-prompt-optimization-job-stop-refusals, step task#1 - POST /advanced-prompt-optimization-jobs/{jobIdentifier}/stop with a jobIdentifier that is both longer than 1011 characters and not matching the job-identifier pattern; compare the order of the two clauses in $.message.
Cause 2: fixture bedrock-cancel-build-workflow-identifier-validation, step task#3 - POST .../build-workflows/{buildWorkflowId}/cancel with a buildWorkflowId longer than 36 characters that is also not a v4 UUID; compare clause order.
Cause 3: fixture bedrock-ar-policy-get-arn-length-bound, step task#5 - GET /automated-reasoning-policies/{policyArn} with a policyArn that is not a well-formed automated-reasoning-policy ARN; expect 400 'The provided ARN is invalid.'
Cause 4: fixture bedrock-archived-project-data-retention-storage-delete, step task#7 (also bedrock-project-retention-storage-not-found-forms#task#2 and project-retention-storage-unset-reads-and-idempotent-delete#task#2) - GET /v1/projects/{projectIdentifier}/data_retention/storage/{modelProvider} for an existing project with no retention-storage configuration; expect 404 'No retention storage configuration exists for this scope and provider.'
Cause 5: fixture bedrock-project-data-retention-storage-refusals, step task#13 - same GET with a projectIdentifier that is a project ARN in another region; expect 400 ValidationException 'The provided ARN is invalid for the service region'.
Cause 6: fixture bedrock-project-data-retention-storage-refusals, step task#7 - PUT /v1/projects/{projectIdentifier}/data_retention/storage/{modelProvider} with storageDestination amazon_managed and a storageConfiguration present; expect 400 'storageConfiguration must not be provided when storageDestination is amazon_managed.'
Cause 7: fixture bedrock-automated-reasoning-import-build-assets-and-annotations, step task#8 - GET .../result-assets?assetType=... for an asset the workflow did not produce; expect 404 'Build result asset was not found'.
Cause 8: fixture bedrock-prompt-optimization-job-get-identifier-pattern-edge, step task#3 - GET /advanced-prompt-optimization-jobs/{jobIdentifier} with a well-formed job ARN belonging to another account; expect 403 'The provided resource ARN is from a different account.'
