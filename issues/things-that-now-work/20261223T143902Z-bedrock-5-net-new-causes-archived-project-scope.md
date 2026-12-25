Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.archived-project-untag-resource-rejected bedrock.get-foundation-model-with-archived-project-rejected bedrock.list-inference-profiles-archived-project-rejected bedrock.default-project-retention-storage-rejected bedrock.retention-storage-destination-mismatch-outranks-archived-project
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.archived-project-untag-resource-rejected|_refusal#14|AssertionError|raise AssertionError(f"the call was accepted: {answer!r}")
Issue-Key: bedrock.get-foundation-model-with-archived-project-rejected|_refused#10|AssertionError|raise AssertionError(f"the read was expected to be refused, got {answer!r}")
Issue-Key: bedrock.list-inference-profiles-archived-project-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {result!r}")
Issue-Key: bedrock.default-project-retention-storage-rejected|run#6|AssertionError|assert got == ("ValidationException", _DEFAULT), f"writing storage for the default project gave {got!r}"
Issue-Key: bedrock.retention-storage-destination-mismatch-outranks-archived-project|run#8|AssertionError|assert active == ("ValidationException", expected), f"{label} write on the active project gave {active!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: a172f4a37eda13dfe11ffa6c3ae5e0eb86fef35e

# bedrock: 5 net-new causes — archived-project scope is unenforced on UntagResource/GetFoundationModel/ListInferenceProfiles, and the two PutProjectDataRetentionStorage ValidationException messages are worded differently from AWS

> _Note: this issue was identified against the code base at commit `a172f4a37eda13dfe11ffa6c3ae5e0eb86fef35e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource, GetFoundationModel, ListInferenceProfiles, PutProjectDataRetentionStorage

## Description
Five net-new root causes in the Bedrock control plane, all reached through the project scope (`projectIdentifier`) and the project data-retention-storage surface. Causes 1-3 are missing refusals: the emulator answers 200 where AWS refuses with ValidationException. Causes 4-5 are refusals with the right class and status but AWS-divergent message text. A fixer must close all five before submitting.

NOTE: the other bedrock project-surface failures in this run are already owned (20261218T123416Z-bedrock-getprojectdataretentionstorage-stub.md, -deleteprojectdataretentionstorage-stub.md, -archiveproject-stub.md, -updateproject-stub.md, -gettrustedaccessprogramprojectenrollment-stub.md, -puttrustedaccessprogramprojectenrollment-stub.md). None of those stub issues covers any of the five causes below: every cause here is reached through an operation that DOES answer, and each failing check got a 200 or a complete refusal, not a NotImplemented.

=== Cause 1 of 5: UntagResource on an ARCHIVED project is accepted instead of refused ===
Failing check: bedrock.archived-project-untag-resource-rejected
AWS: Smithy — UntagResource (POST /untagResource) takes `resourceARN` (@required, TaggableResourcesArn, whose @pattern admits `:project/(proj_[a-z2-7]{20}|default)`) and `tagKeys` (@required), and models ValidationException (httpError 400) among its errors. Recorded behavior: a project that has been archived by ArchiveProject refuses tag mutation with 400 ValidationException and the message `cannot modify tags of an archived project`. That message is entirely fixed text — it carries no value from the request or from state.
Emulator: the same UntagResource call against the archived project's ARN returns HTTP 200 with an empty body (`{}`) and removes the tag. The check's positive control proves the request shape is fine: the identical call on the SAME project while it is still active is accepted by both AWS and the emulator, so the divergence is purely the absence of the archived-state guard, not a parsing or routing problem.
Why: a client that relies on an archived project being frozen loses the guarantee. Archiving is a project's only end state (there is no DeleteProject), so clients archive to make a project's metadata immutable for audit/retention. Against the emulator, tags on archived projects can still be stripped, which both diverges from AWS and lets test suites that assert the freeze pass against the emulator and fail in production.
Fix: the UntagResource handler's validation stage in the bedrock control-plane crate — before applying the tag removal it must resolve a `:project/...` resourceARN to the project record and refuse with ValidationException when that project's status is `archived`. TagResource over the same ARN shape should be checked for the same gap. The refused call must leave the tag set untouched (the check re-reads ListTagsForResource afterwards and expects the pre-call tags).

=== Cause 2 of 5: GetFoundationModel scoped to an ARCHIVED project is accepted instead of refused ===
Failing check: bedrock.get-foundation-model-with-archived-project-rejected
AWS: Smithy — GetFoundationModel (GET /foundation-models/{modelIdentifier}) carries an optional `projectIdentifier` httpQuery member (ProjectIdentifier, @pattern `^([a-zA-Z0-9_-]+|arn:...:project/[a-zA-Z0-9_-]+)$`) and models ValidationException (httpError 400). Recorded behavior: the read scoped to an active project returns the model, and the same read scoped to that project once archived is refused 400 ValidationException with the message `The requested project is not active.` — fixed text with no variable part. The UNSCOPED read (no projectIdentifier) still returns the model.
Emulator: the read scoped to the archived project returns HTTP 200 with the full `modelDetails` projection. The emulator accepts `projectIdentifier` on the wire but never resolves it to a project record or consults its status; the scoped and unscoped reads are indistinguishable.
Why: the project scope is a tenancy/authorization boundary — a caller passing an archived project id gets catalog data AWS would withhold. Code that uses the refusal to detect that its project has been archived (and to stop issuing scoped reads) never fires against the emulator.
Fix: the GetFoundationModel handler, in the stage that resolves the optional `projectIdentifier` — resolve it to the project record and refuse ValidationException when its status is not `active`; leave the unscoped read path answering 200. The project must still read back as `archived` after the refusal (the refusal changes no state).

=== Cause 3 of 5: ListInferenceProfiles scoped to an ARCHIVED project is accepted instead of refused ===
Failing check: bedrock.list-inference-profiles-archived-project-rejected
AWS: Smithy — ListInferenceProfiles (GET /inference-profiles) carries an optional `projectIdentifier` httpQuery member (ProjectIdentifier, same @pattern as above) and models ValidationException (httpError 400). Recorded behavior: the listing scoped to an active project returns its SYSTEM_DEFINED profiles, and the same `typeEquals=SYSTEM_DEFINED` listing naming that project once archived is refused 400 ValidationException with `The requested project is not active.` — the same fixed text as Cause 2, no variable part. The `default` scope still lists.
Emulator: the listing scoped to the archived project returns HTTP 200 with a populated `inferenceProfileSummaries` page (a full catalog of SYSTEM_DEFINED profiles). As in Cause 2, `projectIdentifier` is accepted and then ignored.
Why: same boundary loss as Cause 2, on the listing path. It is listed as a separate cause from Cause 2 because it is a separate handler and a separate replay key, even though the required message is identical — a fix that only touches GetFoundationModel leaves this one answering 200.
Fix: the ListInferenceProfiles handler's `projectIdentifier` resolution stage — same guard as Cause 2. The common fix for Causes 2 and 3 is a shared "resolve projectIdentifier and require status==active" helper in the crate's project state module, applied at every operation that takes the member.

=== Cause 4 of 5: PutProjectDataRetentionStorage / GetProjectDataRetentionStorage default-project refusal message is worded differently from AWS ===
Failing check: bedrock.default-project-retention-storage-rejected
AWS: Smithy — PutProjectDataRetentionStorage (PUT /v1/projects/{projectIdentifier}/data_retention/storage/{modelProvider}) models ValidationException (httpError 400). Recorded behavior: a retention-storage write naming the account's default project (`projectIdentifier="default"`) is refused 400 ValidationException with the message `The default project cannot carry a retention storage configuration; the account scope applies.` The read path (GetProjectDataRetentionStorage) on the default project is refused with the SAME code and message. The whole sentence is fixed text — the default project is named by the literal scope token, so no part of the message comes from the request.
Emulator: the refusal is raised with the right class and status (ValidationException) but the message reads `The default project is not supported. Use the account-level retention storage operations instead.` — different wording for the same error class.
Why: the message is part of the contract. Clients and SDK-level assertions that match on the sentence (or that surface it to a human operator) see text AWS never sends, so a match that holds in production fails against the emulator and vice versa.
Fix: the message constant used by PutProjectDataRetentionStorage's and GetProjectDataRetentionStorage's default-project guard, in the bedrock control-plane crate's retention-storage validation. The surrounding behavior is already correct (right code, right status, write to a NAMED project still passes validation) — only the sentence diverges.

=== Cause 5 of 5: PutProjectDataRetentionStorage destination/configuration mismatch refusal messages are worded differently from AWS ===
Failing check: bedrock.retention-storage-destination-mismatch-outranks-archived-project
AWS: Smithy — PutProjectDataRetentionStorage takes `storageDestination` (@required, DataRetentionStorageDestination enum) and an optional `storageConfiguration` (DataRetentionStorageConfiguration), and models ValidationException (httpError 400). Recorded behavior: the two disagreeing combinations are each refused 400 ValidationException with its own fixed sentence — amazon_managed carrying a storageConfiguration gives `storageConfiguration must not be provided when storageDestination is amazon_managed.`, and customer_managed with no storageConfiguration gives `storageConfiguration with s3BucketArn, kmsKeyArn, and s3BucketOwner is required when storageDestination is customer_managed.` Both sentences are fixed text naming modelled member and enum-value names (`storageConfiguration`, `storageDestination`, `amazon_managed`, `customer_managed`, `s3BucketArn`, `kmsKeyArn`, `s3BucketOwner`), not values from the request. Recorded behavior also fixes the PRECEDENCE: when the project is archived AND the destination/configuration disagree, the mismatch sentence wins over the archived-project sentence, and a well-formed write on an archived project is the one that gets `cannot update an archived project`.
Emulator: the mismatch is detected and refused ValidationException, but worded `You must not provide a storage configuration when the storage destination is amazon_managed.` — prose that paraphrases the rule instead of naming the modelled members, so it diverges from AWS for the same error class. The check fails on the first (active-project, amazon_managed-with-configuration) assertion, so the customer_managed sentence, the `cannot update an archived project` sentence and the precedence ordering are all still unverified behind this divergence and must be checked as part of the fix.
Why: same contract loss as Cause 4. It additionally hides whether the emulator gets the precedence right: a caller that breaks two rules at once must be told about the destination/configuration disagreement, not about the archived state, or it will "fix" the wrong thing.
Fix: the message constants in PutProjectDataRetentionStorage's destination/configuration consistency validation, plus the ordering of that check relative to the archived-project guard (the consistency check must run FIRST). Note the same amazon_managed-with-configuration sentence is required by bedrock.amazon-managed-retention-storage-with-configuration-rejected, which is currently blocked earlier by the DeleteProjectDataRetentionStorage stub — fixing this wording unblocks that check's assertion too.

## Evidence
Cause 1 — bedrock.archived-project-untag-resource-rejected
  Expected: ValidationException / 400, message "cannot modify tags of an archived project"
  Actual:   HTTP 200, body {} — AssertionError: the call was accepted: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}}}
  Positive control in the same check: UntagResource on the SAME project while active is accepted (both AWS and emulator), so only the archived-state guard is missing.

Cause 2 — bedrock.get-foundation-model-with-archived-project-rejected
  Expected: ValidationException / 400, message "The requested project is not active."
  Actual:   HTTP 200 with modelDetails — AssertionError: the read was expected to be refused, got {'modelDetails': {'modelId': 'amazon.nova-lite-v1:0', 'modelName': 'Nova Lite', 'providerName': 'Amazon', ... 'modelLifecycle': {'status': 'ACTIVE', ...}}}
  (The modelId/ARN/date values above are this catalog's content, not part of the requirement; the requirement is that the call is refused at all.)

Cause 3 — bedrock.list-inference-profiles-archived-project-rejected
  Expected: ValidationException / 400, message "The requested project is not active."
  Actual:   HTTP 200, content-length 66170, a full inferenceProfileSummaries page — AssertionError: expected a refusal, but the call returned {'inferenceProfileSummaries': [{'inferenceProfileId': 'us.anthropic.claude-3-haiku-20240307-v1:0', 'status': 'ACTIVE', 'type': 'SYSTEM_DEFINED'}, ...]}

Cause 4 — bedrock.default-project-retention-storage-rejected
  Request: PutProjectDataRetentionStorage(projectIdentifier="default", modelProvider="anthropic", storageDestination="amazon_managed")
  Expected: ('ValidationException', 'The default project cannot carry a retention storage configuration; the account scope applies.')
  Actual:   ('ValidationException', 'The default project is not supported. Use the account-level retention storage operations instead.')
  Code and status agree; only the message text diverges. The same sentence is required on the GetProjectDataRetentionStorage default-project read.

Cause 5 — bedrock.retention-storage-destination-mismatch-outranks-archived-project
  Request: PutProjectDataRetentionStorage(projectIdentifier=<active proj_...>, modelProvider="anthropic", storageDestination="amazon_managed", storageConfiguration={kmsKeyArn, s3BucketArn, s3BucketOwner})
  Expected: ('ValidationException', 'storageConfiguration must not be provided when storageDestination is amazon_managed.')
  Actual:   ('ValidationException', 'You must not provide a storage configuration when the storage destination is amazon_managed.')
  Still unverified behind this first failure, and required by the same check:
    - customer_managed with no configuration -> ValidationException 'storageConfiguration with s3BucketArn, kmsKeyArn, and s3BucketOwner is required when storageDestination is customer_managed.'
    - well-formed write on an ARCHIVED project -> ValidationException 'cannot update an archived project'
    - precedence: with both breaks at once, the destination/configuration sentence wins over the archived sentence, in either direction
    - after the refused writes, GetProjectDataRetentionStorage for each provider -> ResourceNotFoundException 'No retention storage configuration exists for this scope and provider.'

## Steps to Reproduce
Common setup for every cause: CreateProject(name=<unique>, tags=[...]) -> note the returned `id` (proj_<20 chars>) and `arn`.

Cause 1 (UntagResource):
  1. CreateProject with tags {sim2real:..., owner:ops, tier:gold}.
  2. UntagResource(resourceARN=<project arn>, tagKeys=["owner"]) while ACTIVE -> succeeds (control).
  3. ArchiveProject(projectIdentifier=<id>) -> status "archived".
  4. UntagResource(resourceARN=<project arn>, tagKeys=["tier"]).
     Expected 400 ValidationException "cannot modify tags of an archived project"; emulator answers 200 {} and drops the tag.
  5. ListTagsForResource(<arn>) must still read the pre-call tag set.

Cause 2 (GetFoundationModel):
  1. CreateProject; GetFoundationModel(modelIdentifier=<a catalog model id>, projectIdentifier=<id>) -> 200 (control).
  2. ArchiveProject(projectIdentifier=<id>).
  3. GetFoundationModel(modelIdentifier=<same id>, projectIdentifier=<id>).
     Expected 400 ValidationException "The requested project is not active."; emulator answers 200 with modelDetails.
  4. GetFoundationModel(modelIdentifier=<same id>) with NO projectIdentifier must still answer 200.

Cause 3 (ListInferenceProfiles):
  1. CreateProject; ListInferenceProfiles(projectIdentifier=<id>, typeEquals="SYSTEM_DEFINED") -> non-empty page (control).
  2. ArchiveProject(projectIdentifier=<id>).
  3. ListInferenceProfiles(projectIdentifier=<id>, typeEquals="SYSTEM_DEFINED").
     Expected 400 ValidationException "The requested project is not active."; emulator answers 200 with a full page.
  4. ListInferenceProfiles(projectIdentifier="default", typeEquals="SYSTEM_DEFINED") must still list, and must be a superset of step 1's ids.

Cause 4 (default-project retention storage):
  1. PutProjectDataRetentionStorage(projectIdentifier="default", modelProvider="anthropic", storageDestination="amazon_managed").
     Expected ValidationException "The default project cannot carry a retention storage configuration; the account scope applies."
  2. GetProjectDataRetentionStorage(projectIdentifier="default", modelProvider="anthropic") -> same code and message.
  3. The same Put against a NAMED project id must not fail validation.

Cause 5 (destination/configuration mismatch and its precedence):
  1. CreateProject (active).
  2. PutProjectDataRetentionStorage(projectIdentifier=<id>, modelProvider="anthropic", storageDestination="amazon_managed", storageConfiguration={kmsKeyArn, s3BucketArn, s3BucketOwner}).
     Expected ValidationException "storageConfiguration must not be provided when storageDestination is amazon_managed."
  3. PutProjectDataRetentionStorage(projectIdentifier=<id>, modelProvider="openai", storageDestination="customer_managed") with no storageConfiguration.
     Expected ValidationException "storageConfiguration with s3BucketArn, kmsKeyArn, and s3BucketOwner is required when storageDestination is customer_managed."
  4. ArchiveProject(projectIdentifier=<id>).
  5. A WELL-FORMED write (amazon_managed, no configuration) on the archived project -> ValidationException "cannot update an archived project".
  6. Repeat steps 2 and 3 on the archived project -> the SAME mismatch sentences as steps 2-3 (the mismatch rule outranks the archived rule).
  7. GetProjectDataRetentionStorage for "anthropic" and "openai" -> ResourceNotFoundException "No retention storage configuration exists for this scope and provider."
