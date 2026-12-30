Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-data-automation-ingestion-job-arn-length-get-rejected
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-data-automation-ingestion-job-arn-length-get-rejected bedrock-data-automation-library-entity-id-length-get-rejected bedrock-data-automation-library-list-max-results-range bedrock-data-automation-list-libraries-next-token-length bedrock-data-automation-list-projects-library-filter-arn-length bedrock-data-automation-project-list-filter-enum-validation bedrock-data-automation-project-arn-length-delete-rejected bedrock-data-automation-project-audio-pii-entity-type-enum bedrock-data-automation-tags-resource-arn-length-bounds bedrock-data-automation-untag-key-length-bounds
Issue-Shape-Id: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Key: bedrock-data-automation|GetDataAutomationLibraryIngestionJob|4xx->4xx|$.message
Issue-Key: bedrock-data-automation|GetDataAutomationLibraryEntity|4xx->4xx|$.message
Issue-Key: bedrock-data-automation|ListDataAutomationLibraries|4xx->4xx|$.message
Issue-Key: bedrock-data-automation|ListDataAutomationProjects|4xx->4xx|$.message
Issue-Key: bedrock-data-automation|DeleteDataAutomationProject|4xx->4xx|$.message
Issue-Key: bedrock-data-automation|CreateDataAutomationProject|4xx->4xx|$.message
Issue-Key: bedrock-data-automation|ListTagsForResource|4xx->4xx|$.message
Issue-Key: bedrock-data-automation|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Trace-Services: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: c4ec7fcaa46f129d363f8b7edf38c6f587d078f2

# ValidationException messages diverge from AWS constraint-violation wording

> _Note: this issue was identified against the code base at commit `c4ec7fcaa46f129d363f8b7edf38c6f587d078f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataAutomationLibraryIngestionJob

## Description
This issue bundles EIGHT causes, all in bedrock-data-automation's input-validation message renderer. In every one the HTTP status (400) and the error type (ValidationException) are correct and only the ValidationException `message` text diverges, so the whole bundle is one renderer defect with three distinct shapes: (a) the renderer echoes the rejected value where AWS does not, (b) it reports a collection-member violation at an indexed path instead of aggregating the member's constraints at the collection member, and (c) for the taggable-resource ARN it quotes a pattern from the wrong model. A fixer must close all eight before submitting.

Cause 1 of 8 - GetDataAutomationLibraryIngestionJob, over-long jobArn (fixture bedrock-data-automation-ingestion-job-arn-length-get-rejected, step task#2).
AWS: Smithy: GetDataAutomationLibraryIngestionJob.jobArn -> DataAutomationLibraryIngestionJobArn, @length max 128, @pattern ^arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-library-ingestion-job/[a-zA-Z0-9-]{12,36}$; error ValidationException (httpError 400). The message text itself is recorded behavior only: AWS answers 400 with message "1 validation error detected: Value at 'jobArn' failed to satisfy constraint: Member must have length less than or equal to 128". Fixed text: "<n> validation error(s) detected: Value at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <max>". Variable parts: the member path, taken from the request member that failed, and the limit, taken from the model's @length. The rejected value is NOT part of the message for this member.
Emulator: same 400/ValidationException, but message "1 validation error detected: Value '<the submitted 137-character ARN>' at 'jobArn' failed to satisfy constraint: Member must have length less than or equal to 128" - it splices "Value '<value>' at" where AWS emits "Value at".
Why: a client that matches or logs the validation message (or redacts on it) sees a different sentence, and the over-long input is echoed back in the error body where AWS suppresses it.
Fix: the shared ValidationException message renderer used by the operation's input validation - the branch that formats a @length violation.
Traces: bedrock-data-automation-ingestion-job-arn-length-get-rejected#task#2.

Cause 2 of 8 - GetDataAutomationLibraryEntity, over-long entityId (fixture bedrock-data-automation-library-entity-id-length-get-rejected, step task#2).
AWS: Smithy: GetDataAutomationLibraryEntity.entityId -> EntityId, @length min 1 max 128, @pattern ^[a-zA-Z0-9-_]+$; error ValidationException (400). Recorded message: "1 validation error detected: Value at 'entityId' failed to satisfy constraint: Member must have length less than or equal to 128" - same template as cause 1, member path 'entityId'.
Emulator: message echoes the 129-character entityId as "Value '<entityId>' at 'entityId' failed to satisfy constraint: ...".
Why: same as cause 1 - the error body differs from AWS and carries back the rejected value.
Fix: same renderer branch, reached from GetDataAutomationLibraryEntity's input validation.
Traces: bedrock-data-automation-library-entity-id-length-get-rejected#task#2.

Cause 3 of 8 - ListDataAutomationLibraries, maxResults below range (fixture bedrock-data-automation-library-list-max-results-range, step task#5; cluster also covers bedrock-data-automation-library-list-max-results-range#task#6 and three steps of bedrock-data-automation-list-libraries-next-token-length).
AWS: Smithy: ListDataAutomationLibraries.maxResults -> MaxResults, @range min 1 max 1000; error ValidationException (400). Recorded message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1". Fixed text is the whole sentence; variable parts are the member path and the bound from @range.
Emulator: "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" - again the value is spliced in.
Why: same divergence on a numeric @range violation, so the defect is in the shared renderer and not in one member's check.
Fix: the @range branch of the same validation-message renderer.
Traces: bedrock-data-automation-library-list-max-results-range#task#5.

Cause 4 of 8 - ListDataAutomationProjects, over-long libraryFilter.libraryArn (fixture bedrock-data-automation-list-projects-library-filter-arn-length, step task#4; cluster also covers three steps of bedrock-data-automation-project-list-filter-enum-validation).
AWS: Smithy: ListDataAutomationProjects.libraryFilter -> DataAutomationLibraryFilter.libraryArn -> DataAutomationLibraryArn, @length max 128; error ValidationException (400). Recorded message: "1 validation error detected: Value at 'libraryFilter.libraryArn' failed to satisfy constraint: Member must have length less than or equal to 128" - note the member path is the dotted path through the nested structure.
Emulator: splices the rejected ARN in as "Value '<arn>' at 'libraryFilter.libraryArn' ...". The dotted path itself is right.
Why: same as cause 1, on a nested structure member.
Fix: same renderer branch; the nested-path construction is correct and must be preserved.
Traces: bedrock-data-automation-list-projects-library-filter-arn-length#task#4.

Cause 5 of 8 - DeleteDataAutomationProject, over-long projectArn (fixture bedrock-data-automation-project-arn-length-delete-rejected, step task#3).
AWS: Smithy: DeleteDataAutomationProject.projectArn -> DataAutomationProjectArn, @length max 128, @pattern ^arn:aws(|-cn|-us-gov):bedrock:[a-zA-Z0-9-]*:(aws|[0-9]{12}):data-automation-project/[a-zA-Z0-9-]{12,36}$; error ValidationException (400). Recorded message: "1 validation error detected: Value at 'projectArn' failed to satisfy constraint: Member must have length less than or equal to 128".
Emulator: echoes the submitted project ARN into the message.
Why: same as cause 1, reached through an httpLabel-bound member on a DELETE.
Fix: same renderer branch, reached from DeleteDataAutomationProject's input validation.
Traces: bedrock-data-automation-project-arn-length-delete-rejected#task#3.

Cause 6 of 8 - CreateDataAutomationProject, bad PII entity type enum (fixture bedrock-data-automation-project-audio-pii-entity-type-enum, steps task#1 and task#2).
AWS: Smithy: CreateDataAutomationProject.overrideConfiguration -> AudioOverrideConfiguration.sensitiveDataConfiguration -> SensitiveDataConfiguration.piiEntitiesConfiguration -> PIIEntitiesConfiguration.piiEntityTypes (list of PIIEntityType, @length min 1 max 32); error ValidationException (400). AWS reports a list-member enum violation AGGREGATED at the list member, not at the offending index: "1 validation error detected: Value at 'overrideConfiguration.audio.sensitiveDataConfiguration.piiEntitiesConfiguration.piiEntityTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [<the enum values>]]" - fixed text is the sentence plus the nested "Member must satisfy constraint: [...]" wrapper; the variable parts are the member path and the enum value set.
Emulator: emits an indexed path and the unwrapped form: "Value at '...piiEntityTypes.2.member' failed to satisfy constraint: Member must satisfy enum value set: [...]" - the index segment ".2.member" is not in AWS's message and the collection wrapper is missing. The two renderings also list the enum values in different orders; the recorded order is the one AWS emits, so match the recording's rendering rather than the model's declaration order.
Why: a client parsing the member path to point at the offending field gets a path AWS never emits, and the aggregated-constraint form that AWS uses for every list-member violation is absent.
Fix: the collection-member branch of the validation-message renderer - aggregate list-member constraint failures at the list member and wrap them in "Member must satisfy constraint: [...]".
Traces: bedrock-data-automation-project-audio-pii-entity-type-enum#task#1.

Cause 7 of 8 - ListTagsForResource, resourceARN below length bound AND failing the pattern (fixture bedrock-data-automation-tags-resource-arn-length-bounds, steps task#4, task#5, task#7).
AWS: Smithy: ListTagsForResource.resourceARN -> TaggableResourceArn, @length min 20 max 1011, @pattern ^arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-z0-9-]*:[0-9]{12}:(blueprint|data-automation-project|blueprint-optimization-invocation|data-automation-library|data-automation-library-ingestion-job)/[a-zA-Z0-9-]{12,36}$; error ValidationException (400). When both constraints fail AWS emits "2 validation errors detected: " followed by the PATTERN error first and the length error second, joined by "; ", and it renders the pattern WITHOUT the ^ and $ anchors. Variable parts: the count, the member path, the pattern from the model and the bound from @length.
Emulator: emits the two errors in the opposite order (length first, pattern second) AND quotes a pattern that is not this model's: it reproduces the bedrock control-plane ARN alternation (custom-model/(imported)/..., guardrail, automated-reasoning-policy, inference-profile, provisioned-model, ...) instead of TaggableResourceArn's data-automation resource alternation.
Why: the message tells a client the ARN must match a regex the service does not actually enforce, naming resource families (guardrails, inference profiles, custom models) that this API never accepts, so an operator debugging a rejected ARN is sent to the wrong format entirely; and the error ordering differs from AWS.
Fix: the resourceARN validation for the tagging operations - take the pattern from this service's TaggableResourceArn shape, and order multiple validation errors pattern-before-length as AWS does.
Traces: bedrock-data-automation-tags-resource-arn-length-bounds#task#4.

Cause 8 of 8 - UntagResource, over-long tag key (fixture bedrock-data-automation-untag-key-length-bounds, steps task#3 and task#4).
AWS: Smithy: UntagResource.tagKeys -> TagKeyList (@length min 0 max 200) of TagKey; error ValidationException (400). As in cause 6, the list-member violation is aggregated at the list member with ALL of the member's constraints listed: "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*]". Fixed text is the sentence and the wrapper; the constraint list comes from the member shape's traits.
Emulator: emits "Value '<the 129-character key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" - indexed path, only the violated constraint, and the value echoed.
Why: same as cause 6 plus the value echo of cause 1, on the tagging path.
Fix: same collection-member branch of the validation-message renderer, reached from UntagResource's input validation.
Traces: bedrock-data-automation-untag-key-length-bounds#task#3.

No open issue covers these: the open bedrock-data-automation issues concern S3-URI validation on InvokeBlueprintOptimizationAsync, ARN-minting duplication, cross-Region library resolution on project create/update, an entity-operation census claim, and library-removal settling in ListDataAutomationProjects.

## Evidence
All eight causes replayed with the correct status (400) and error type (ValidationException); only $.message diverged.

Cause 1 - expected "1 validation error detected: Value at 'jobArn' failed to satisfy constraint: Member must have length less than or equal to 128"; actual "1 validation error detected: Value 'arn:aws:bedrock:qqqq...:000000000000:data-automation-library-ingestion-job/aaaa...' at 'jobArn' failed to satisfy constraint: Member must have length less than or equal to 128".
Cause 2 - expected "...Value at 'entityId' failed to satisfy constraint: Member must have length less than or equal to 128"; actual splices "Value '<129-char entityId>' at 'entityId'".
Cause 3 - expected "...Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"; actual "...Value '0' at 'maxResults' ..." (cluster of 5 steps).
Cause 4 - expected "...Value at 'libraryFilter.libraryArn' failed to satisfy constraint: Member must have length less than or equal to 128"; actual splices the ARN before "at" (cluster of 4 steps).
Cause 5 - expected "...Value at 'projectArn' failed to satisfy constraint: Member must have length less than or equal to 128"; actual splices the project ARN.
Cause 6 - expected "...Value at '...piiEntityTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [...]]"; actual "...Value at '...piiEntityTypes.2.member' failed to satisfy constraint: Member must satisfy enum value set: [...]" (indexed path, missing collection wrapper, different value ordering).
Cause 7 - expected "2 validation errors detected: Value at 'resourceARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-z0-9-]*:[0-9]{12}:(blueprint|data-automation-project|blueprint-optimization-invocation|data-automation-library|data-automation-library-ingestion-job)/[a-zA-Z0-9-]{12,36}; Value at 'resourceARN' failed to satisfy constraint: Member must have length greater than or equal to 20"; actual reverses the two errors and quotes the bedrock control-plane regex ((^[a-zA-Z0-9][a-zA-Z0-9\\-]*$)|(^arn:aws(-[^:]+)?:bedrock:...custom-model/(imported)/...|guardrail|automated-reasoning-policy|inference-profile|provisioned-model...)).
Cause 8 - expected "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*]"; actual "1 validation error detected: Value '<129-char key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128".

## Steps to Reproduce
Replay the wire corpus against the emulator and inspect $.message on each 400:
1. GET /data-automation-libraries/{libraryArn}/library-ingestion-jobs/{jobArn} with a jobArn longer than 128 characters (fixture bedrock-data-automation-ingestion-job-arn-length-get-rejected, step task#2).
2. GetDataAutomationLibraryEntity with a 129-character entityId (bedrock-data-automation-library-entity-id-length-get-rejected#task#2).
3. ListDataAutomationLibraries with maxResults=0 (bedrock-data-automation-library-list-max-results-range#task#5).
4. ListDataAutomationProjects with libraryFilter.libraryArn longer than 128 characters (bedrock-data-automation-list-projects-library-filter-arn-length#task#4).
5. DeleteDataAutomationProject with a projectArn longer than 128 characters (bedrock-data-automation-project-arn-length-delete-rejected#task#3).
6. CreateDataAutomationProject with overrideConfiguration.audio.sensitiveDataConfiguration.piiEntitiesConfiguration.piiEntityTypes containing an unmodelled enum value at index 2 (bedrock-data-automation-project-audio-pii-entity-type-enum#task#1).
7. ListTagsForResource with a resourceARN shorter than 20 characters that also fails the ARN pattern (bedrock-data-automation-tags-resource-arn-length-bounds#task#4).
8. UntagResource with a 129-character tag key in tagKeys (bedrock-data-automation-untag-key-length-bounds#task#3).
