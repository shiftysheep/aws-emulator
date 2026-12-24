Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect.prompt-from-absent-object-rejected
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect.prompt-from-absent-object-rejected|run#41|AssertionError|assert got == gone, f"DescribePrompt after DeletePrompt gave {got!r}"
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 5920ae4cbb3eebdf8a593ad42395f6de6accf684

# connect: the prompt not-found refusal carries the constant "Resource not found" instead of AWS's "Prompt not found: <PromptId>"

> _Note: this issue was identified against the code base at commit `5920ae4cbb3eebdf8a593ad42395f6de6accf684`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePrompt

## Description
One net-new cause in the connect crate, grounded in behavioral check connect.prompt-from-absent-object-rejected.

Note on existing issues: the open issue 20261213T045029Z-connect-prompt-and-quick-connect-lifecycle-reads-survive.md describes the prompt lifecycle read answering HTTP 200 after DeletePrompt. That part is no longer what this check observes: the emulator now correctly refuses the read with HTTP 404 ResourceNotFoundException. What still diverges is only the MESSAGE of that refusal, and the replay reports this check as unowned, so it is filed here. The open issue 20261210T023047Z-connect-input-constraint-and-not-found-refusals-carry.md describes the same constant-"Resource not found" wording for the QUEUE resource (DescribeQueue) only; it does not cover the prompt resource.

Cause 1 of 1 — the prompt not-found message does not name the resource kind or the requested PromptId.
AWS: Smithy (services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json): DescribePrompt -> GET /prompts/{InstanceId}/{PromptId}, output {Prompt}, modeled client errors InvalidParameterException(400), InvalidRequestException(400), ResourceNotFoundException(errorKind client, @httpError 404, member Message). GetPromptFile -> GET /prompts/{InstanceId}/{PromptId}/file and DeletePrompt -> DELETE /prompts/{InstanceId}/{PromptId} model the same ResourceNotFoundException(404). Recorded behavior for the wording: a read of a prompt id that is no longer present is refused 404 ResourceNotFoundException whose Message is "Prompt not found: <PromptId>" — the fixed text is "Prompt not found: " and the single variable part is the PromptId taken verbatim from the request URI (any concrete uuid in a run fills that slot and is not part of the template).
Emulator: the status (404) and the error code (ResourceNotFoundException) are correct, but Message is the constant "Resource not found" — it names neither the resource kind ("Prompt") nor the id that was not found. The check asserts the same message template for GetPromptFile and for a second DeletePrompt on the same id; those two asserts sit behind the DescribePrompt assert that fails first, so only DescribePrompt is directly observed here, and the shared not-found message builder the emulator uses makes it likely the same constant is served on all three paths.
Why: the PromptId in the message is how a caller tells WHICH prompt of several it asked about was missing (a teardown loop, a batch delete, or a reconciliation pass deletes many ids and matches the refusal text to attribute the miss). A constant string makes every prompt 404 indistinguishable, and clients/test suites that match on AWS's sentence do not recognise the refusal.
Fix: the connect crate's DescribePrompt not-found path — and the shared Connect not-found message builder it draws on, which GetPromptFile and DeletePrompt also use — must interpolate the resource kind and the requested PromptId rather than emitting a constant.
Traces: behavioral check connect.prompt-from-absent-object-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check connect.prompt-from-absent-object-rejected ([mismatch]):

  AssertionError: DescribePrompt after DeletePrompt gave ('ResourceNotFoundException', 'Resource not found')

The check masks the prompt id in the message before grading, so it compares templates, not run values:
  expected (Error.Code, Error.Message) == ('ResourceNotFoundException', 'Prompt not found: <prompt-id>')
  got                                   == ('ResourceNotFoundException', 'Resource not found')

Everything the check exercises before this point passed against the emulator: CreatePrompt from an absent S3 key refused ('InvalidRequestException', 'The specified key does not exist.') leaving no prompt in ListPrompts, CreatePrompt from the stored key returning a uuid PromptId and PromptARN = <instance ARN>/prompt/<PromptId>, DescribePrompt/ListPrompts round-trip, and GetPromptFile serving 8 kHz mono 8-bit mu-law audio. The sole divergence is the wording of the post-delete not-found refusal; its HTTP status and error code are correct.

Model basis: DescribePrompt / GetPromptFile / DeletePrompt each bind ResourceNotFoundException with errorKind client and @httpError 404 (member Message) in services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json.

## Steps to Reproduce
1. CreateInstance(IdentityManagementType=CONNECT_MANAGED, InstanceAlias=<alias>, InboundCallsEnabled=false, OutboundCallsEnabled=false) and wait for InstanceStatus=ACTIVE.
2. Put a WAV object into an S3 bucket, then CreatePrompt(InstanceId, Name=<n>, S3Uri=s3://<bucket>/<key>) -> 200 {PromptId, PromptARN}.
3. DeletePrompt(InstanceId, PromptId) -> 200.
4. DescribePrompt(InstanceId, PromptId): expect 404 ResourceNotFoundException with Message 'Prompt not found: <PromptId>' (the id copied from the request URI); observe 404 ResourceNotFoundException with the constant Message 'Resource not found'.
5. GetPromptFile(InstanceId, PromptId) and a second DeletePrompt(InstanceId, PromptId): AWS refuses both with the same 'Prompt not found: <PromptId>' message; check these too once step 4 is fixed.
