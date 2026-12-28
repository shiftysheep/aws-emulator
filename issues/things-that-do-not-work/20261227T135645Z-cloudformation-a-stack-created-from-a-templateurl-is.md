Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-changeset-template-url-create-execute
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-changeset-template-url-create-execute cloudformation-changeset-template-url-endpoint-forms cloudformation-changeset-template-url-update-diff cloudformation-changeset-template-url-version-id cloudformation-deletestack-retainresources-non-empty-bucket
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeChangeSet|2xx->4xx|$
Issue-Key: cloudformation|DescribeChangeSet|2xx->4xx|$.DescribeChangeSetResponse
Issue-Key: cloudformation|DescribeChangeSet|2xx->4xx|$.DescribeChangeSetResponse.DescribeChangeSetResult.Status
Issue-Key: cloudformation|DescribeChangeSet|2xx->4xx|status
Issue-Key: cloudformation|DescribeStacks|2xx->4xx|$
Issue-Key: cloudformation|DescribeStacks|2xx->4xx|$.DescribeStacksResponse
Issue-Key: cloudformation|DescribeStacks|2xx->4xx|$.DescribeStacksResponse.DescribeStacksResult.Stacks.member.StackStatus
Issue-Key: cloudformation|DescribeStacks|2xx->4xx|status
Issue-Key: cloudformation|GetTemplate|2xx->4xx|$.GetTemplateResponse
Issue-Key: cloudformation|GetTemplate|2xx->4xx|status
Issue-Key: cloudformation|DeleteStack|2xx->4xx|$.DeleteStackResponse
Issue-Related: 20261120T023502Z-cloudformation-deletestack-refuses-a-delete-aws-accepts-and.md
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# cloudformation: a stack created from a TemplateURL is reported nonexistent by every later call

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeChangeSet

## Description
6 causes. When a stack or change set is requested with an S3 TemplateURL the emulator records nothing, so every subsequent read and the final delete answer 400 ValidationError '<stack> does not exist' instead of operating on the resource. This is the read/lifecycle surface that follows the refused create; it is filed separately from the create itself because each read has its own replay key and each must answer correctly once the create lands. Related open issue: 20261227T092406Z-cloudformation-iam-s3-createchangeset-with-a-templateurl-in.md (does not carry these keys).

Cause 1 of 6: DescribeChangeSet on a change set created from a TemplateURL answers 400 'Stack [<name>] does not exist'.
AWS: Smithy: DescribeChangeSet returns the change set's CreationTime, StackName, ChangeSetName, Status, ExecutionStatus, StackId, ChangeSetId and a Changes list whose ResourceChange carries Action, LogicalResourceId, ResourceType and Scope; AWS answers 200 with Status progressing to CREATE_COMPLETE and ExecutionStatus AVAILABLE. ValidationError 'Stack [<name>] does not exist' is AWS's wording only when the named stack genuinely is absent — fixed text 'Stack [' ... '] does not exist', variable part the StackName from the request.
Emulator: 400 with ErrorResponse.Error {Type Sender, Code ValidationError, Message 'Stack [<name>] does not exist'} for a stack the scenario just asked to create; the poll for Status CREATE_COMPLETE never terminates and is capped at 180s after 37 attempts.
Why: a deploy client that polls the change set for AVAILABLE hangs for the full poll budget and then reports the stack missing, which is indistinguishable from a typo in the stack name.
Fix: the change-set state store — a CreateChangeSet whose template came from S3 must register the stack/change-set records that DescribeChangeSet reads, and DescribeChangeSet must not answer 'does not exist' for a change set the service accepted.
Traces: cloudformation-changeset-template-url-create-execute#task#4; also cloudformation-changeset-template-url-endpoint-forms#task#6..#8, cloudformation-changeset-template-url-update-diff#task#9, cloudformation-changeset-template-url-version-id#task#6.

Cause 2 of 6: DescribeStacks on the executed stack answers 400 'Stack with id <name> does not exist'.
AWS: AWS answers 200 with Stacks.member carrying StackStatus CREATE_COMPLETE, StackName, StackId, CreationTime, LastUpdatedTime, Outputs (here OutputKey 'Marker'), DriftInformation.StackDriftStatus NOT_CHECKED and LastOperations with one OperationType CREATE_STACK entry. Note that AWS words the not-found refusal differently per operation: DescribeStacks uses 'Stack with id <name> does not exist' (fixed text 'Stack with id ' ... ' does not exist') while DescribeChangeSet uses the bracketed form — the emulator reproduces both wordings, so only the fact that it refuses at all is wrong.
Emulator: 400 ValidationError 'Stack with id <name> does not exist'; the poll for StackStatus CREATE_COMPLETE is capped at 180s.
Why: the deploy never observes a terminal stack status, so outputs can never be read back.
Fix: the stack state store, as Cause 1.
Traces: cloudformation-changeset-template-url-create-execute#task#6; also cloudformation-changeset-template-url-update-diff#task#11, cloudformation-changeset-template-url-version-id#task#8.

Cause 3 of 6: GetTemplate on the stack answers 400 instead of returning the stored template.
AWS: AWS answers 200 with GetTemplateResult.TemplateBody equal to the template the stack was created from and StagesAvailable.member ['Original','Processed'].
Emulator: 400, GetTemplateResponse absent.
Why: a client cannot read back the template a stack was deployed with, so drift/diff tooling has no baseline.
Fix: the stack state store must retain the fetched template body against the stack; the GetTemplate handler reads it.
Traces: cloudformation-changeset-template-url-create-execute#task#7; also cloudformation-changeset-template-url-update-diff#task#12, cloudformation-changeset-template-url-version-id#task#9.

Cause 4 of 6: the setup-phase DescribeChangeSet poll for an update change set never settles.
AWS: 200 with DescribeChangeSetResult.Status reaching CREATE_COMPLETE.
Emulator: 400 ValidationError 'Stack [<name>] does not exist'; poll capped at 180s after 37 attempts.
Why: the update half of the change-set workflow cannot be set up at all, so update diffs are never produced.
Fix: as Cause 1.
Traces: cloudformation-changeset-template-url-update-diff#setup#5.

Cause 5 of 6: the setup-phase DescribeStacks poll for the same stack never settles.
AWS: 200 with StackStatus CREATE_COMPLETE.
Emulator: 400 ValidationError 'Stack with id <name> does not exist'; poll capped at 180s.
Why: as Cause 4.
Fix: as Cause 2.
Traces: cloudformation-changeset-template-url-update-diff#setup#7; also cloudformation-deletestack-retainresources-non-empty-bucket#setup#5.

Cause 6 of 6: DeleteStack answers 400 instead of accepting the delete.
AWS: DeleteStack answers 200 with an empty DeleteStackResponse carrying only ResponseMetadata.RequestId; AWS accepts a delete (and a RetainResources list) for any existing stack.
Emulator: 400, DeleteStackResponse absent.
Why: the retain-resources contract is never exercised and the stack cannot be torn down, leaving the account dirty.
Fix: the DeleteStack handler plus the same stack state store.
Traces: cloudformation-deletestack-retainresources-non-empty-bucket#task#6.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator.

Cause 1 — DescribeChangeSet: status expected 200, got 400; actual body {'ErrorResponse': {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': 'Stack [sim2real-probe-cfn-stk-d350f541] does not exist'}}}; $.DescribeChangeSetResponse.DescribeChangeSetResult.Status: poll not in ['CREATE_COMPLETE'] after 37 attempt(s); poll capped at 180s. 6 steps in cluster.

Cause 2 — DescribeStacks: status expected 200, got 400; actual Message 'Stack with id sim2real-probe-cfn-stk-d350f541 does not exist'; expected Stacks.member.StackStatus CREATE_COMPLETE with Outputs.member {OutputKey 'Marker', OutputValue 'from-url'}. 3 steps in cluster.

Cause 3 — GetTemplate: status expected 200, got 400; $.GetTemplateResponse missing (expected TemplateBody of the deployed template and StagesAvailable.member ['Original','Processed']). 3 steps in cluster.

Cause 4 — DescribeChangeSet (setup): status expected 200, got 400; Message 'Stack [sim2real-probe-cfn-stk-3d96e86c] does not exist'; poll capped at 180s.

Cause 5 — DescribeStacks (setup): status expected 200, got 400; Message 'Stack with id sim2real-probe-cfn-stk-3d96e86c does not exist'; poll capped at 180s. 2 steps in cluster.

Cause 6 — DeleteStack: status expected 200, got 400; $.DeleteStackResponse missing (expected only ResponseMetadata.RequestId).

## Steps to Reproduce
1. CreateChangeSet with ChangeSetType CREATE and a TemplateURL pointing at an S3 object, then ExecuteChangeSet.
2. Poll DescribeChangeSet for Status CREATE_COMPLETE — observe 400 ValidationError 'Stack [<name>] does not exist' on every attempt until the 180s poll cap.
3. Call DescribeStacks and GetTemplate for the same stack — observe 400 'Stack with id <name> does not exist' and a missing GetTemplateResponse.
4. Call DeleteStack on it — observe 400 instead of an empty 200.
5. Replay fixture cloudformation-changeset-template-url-create-execute step task#4 plus the fixture#step bindings in trace_ids.
