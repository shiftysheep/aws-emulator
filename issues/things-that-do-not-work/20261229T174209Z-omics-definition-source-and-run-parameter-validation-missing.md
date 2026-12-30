Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: omics.create-workflow-with-zip-and-s3-definition-rejected omics.create-workflow-version-with-two-definition-sources-rejected omics.sequence-store-fallback-location-set-at-create-or-by-update omics.start-run-undeclared-workflow-parameter-rejected omics.start-run-without-required-workflow-parameter-rejected
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics.create-workflow-with-zip-and-s3-definition-rejected|_refused#14|AssertionError|raise AssertionError(f"the request was accepted, answering {answer!r}")
Issue-Key: omics.create-workflow-version-with-two-definition-sources-rejected|_error#19|AssertionError|raise AssertionError(f"expected a refusal, got {answer!r}")
Issue-Key: omics.sequence-store-fallback-location-set-at-create-or-by-update|_refusal_of#6|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {reply!r}")
Issue-Key: omics.start-run-undeclared-workflow-parameter-rejected|run#28|AssertionError|assert refusal == ("ValidationException", "Unexpected workflow parameters: lane_id"), (
Issue-Key: omics.start-run-without-required-workflow-parameter-rejected|_start_refusal#30|AssertionError|raise AssertionError(f"StartRun started a run it should refuse: {accepted!r}")
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 996e06bdeeb5eff337d081d8de0a25baaf3742d8

# omics: definition-source and run-parameter validation missing or misworded (CreateWorkflow, CreateWorkflowVersion, StartRun, CreateSequenceStore)

> _Note: this issue was identified against the code base at commit `996e06bdeeb5eff337d081d8de0a25baaf3742d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkflow, CreateWorkflowVersion, StartRun, CreateSequenceStore

## Description
Five net-new root causes in the omics emulator, all grounded in failing behavioral checks. Four are MISSING refusals (the emulator accepts and materialises resources AWS refuses with HTTP 400 ValidationException), one is a refusal whose message text does not match AWS's. None of these are covered by the open issues 20261212T104607Z-omics-listreferenceimportjobs-emits-an-empty-importjobs-list-where.md, 20261213T143000Z-omics-sequence-store-s3-access-point-is-not-addressable-at-the.md or 20261224T144110Z-omics-s3-access-policy-plane-diverges-default-document.md, which concern a list serialization, the access-point address and the access-policy plane respectively.

=== Cause 1 of 5: CreateWorkflow accepts two definition sources ===
Failing check: omics.create-workflow-with-zip-and-s3-definition-rejected
AWS: CreateWorkflow takes its workflow definition from exactly ONE source. Smithy (services/service-com-amazonaws-omics-omics/smithy-model/com-amazonaws-omics-omics.json): CreateWorkflow input declares definitionZip (Blob), definitionUri (WorkflowDefinition) and definitionRepository (DefinitionRepository) as independent optional members — the model expresses no mutual exclusion, so the rule is service-side. Recorded behavior: a CreateWorkflow carrying BOTH definitionZip and definitionUri is refused with HTTP 400, error code ValidationException (modeled, httpError 400) and the message "A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again." That message is entirely fixed text — it has no variable parts taken from the request. No workflow is created under the request's name.
Emulator: answers HTTP 201 with a created workflow (arn/id/status CREATING/uuid), i.e. it accepts the ambiguous request and materialises a workflow.
Why: a client that sends two definition sources by mistake (a common mis-merge of a zip upload path and an S3 path) gets a silently created workflow built from whichever source the emulator happened to prefer, instead of the deterministic 400 AWS returns. Code written against the emulator never exercises its error path, and on real AWS the same request fails; worse, the emulator leaves a stray workflow the client does not know about.
Fix: CreateWorkflow's request validation in the omics handler — reject before any state is written when more than one of definitionZip / definitionUri / definitionRepository is present, with ValidationException and the message above.

=== Cause 2 of 5: CreateWorkflowVersion accepts two definition sources ===
Failing check: omics.create-workflow-version-with-two-definition-sources-rejected
AWS: the same one-source rule applies to CreateWorkflowVersion. Smithy: CreateWorkflowVersion input declares definitionZip, definitionUri and definitionRepository as independent optional members. Recorded behavior: a CreateWorkflowVersion carrying both definitionZip and definitionUri is refused with HTTP 400, ValidationException, message "A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again." (all fixed text). No version is added: GetWorkflowVersion for that versionName then answers ResourceNotFoundException with message "Workflow <workflowId> with version name <versionName> not found" — fixed text around the request's workflowId and versionName — and ListWorkflowVersions does not list it.
Emulator: answers HTTP 201 and creates the version (arn .../workflow/<id>/version/<name>, status CREATING).
Why: identical to cause 1, plus the version namespace is polluted — a subsequent CreateWorkflowVersion with the same versionName and a single valid source will now collide instead of succeeding, which is what AWS does.
Fix: CreateWorkflowVersion's request validation in the omics handler — same mutual-exclusion check, applied before the version is inserted into state.

=== Cause 3 of 5: CreateSequenceStore does not validate that HealthOmics may write to fallbackLocation ===
Failing check: omics.sequence-store-fallback-location-set-at-create-or-by-update
AWS: CreateSequenceStore validates the fallbackLocation bucket at create time — it must exist, be owned by the same account as the store, and have a bucket policy letting the HealthOmics service principal write objects into it. Smithy: CreateSequenceStore.fallbackLocation has @pattern "^$|^s3://([a-z0-9][a-z0-9-.]{1,61}[a-z0-9])/?((.{1,1024})/)?$" and the operation declares ValidationException (httpError 400); the writability rule itself is service-side, recorded behavior only. Recorded behavior: a fallbackLocation pointing at a bucket with no such policy is refused with HTTP 400, ValidationException and the message "Invalid input for field fallbackLocation. Ensure the location is valid, the bucket is owned by the same account as the store, and the service is allowed to write to that location." — entirely fixed text apart from the member name fallbackLocation, which names the offending input member. No sequence store is created (ListSequenceStores filtered by that name returns nothing).
Emulator: answers HTTP 200 and creates an ACTIVE store that echoes the ungranted fallbackLocation.
Why: the check proves the emulator performs no fallbackLocation writability check at all. A client that forgets the bucket policy sees success on the emulator and a 400 on AWS; conversely, a client that handles this 400 by granting the policy and retrying never has that path exercised. The pre-create validation also guards the no-stray-store invariant AWS holds.
Fix: CreateSequenceStore's validation in the omics handler — resolve the fallbackLocation bucket, check same-account ownership and the s3:PutObject grant for the omics service principal, and refuse with the ValidationException above before the store is written to state.

=== Cause 4 of 5: StartRun's undeclared-parameter refusal uses the wrong message ===
Failing check: omics.start-run-undeclared-workflow-parameter-rejected
AWS: StartRun refuses a run whose parameters include a name the workflow's parameterTemplate does not declare. Smithy: StartRun.parameters targets RunParameters (a document) and the operation declares ValidationException (httpError 400); the message is recorded behavior. Recorded behavior: HTTP 400, ValidationException, message "Unexpected workflow parameters: <names>" — the fixed text is "Unexpected workflow parameters: " and the variable part is the comma-separated list of the undeclared parameter names taken from the request (in the recorded case a single name).
Emulator: refuses with the right code but the message "parameters names [<names>], which the workflow's parameterTemplate does not define" — different fixed text and a bracketed list where AWS writes a bare comma-separated one.
Why: the error message is part of the contract. Clients and test suites that match on, log, or surface this message (it is the only place the offending parameter name is reported) read a string AWS never emits, and any assertion or parser keyed on AWS's wording fails against the emulator.
Fix: the message produced by StartRun's parameter validation in the omics handler — emit "Unexpected workflow parameters: " followed by the undeclared names from the request.

=== Cause 5 of 5: StartRun does not refuse a run missing a required workflow parameter ===
Failing check: omics.start-run-without-required-workflow-parameter-rejected
AWS: StartRun refuses a run that omits any workflow parameter the workflow's parameterTemplate marks non-optional (optional=false, i.e. a WDL input with no default). Smithy: StartRun declares ValidationException (httpError 400); the rule and message are recorded behavior. Recorded behavior: HTTP 400, ValidationException, message "Missing workflow parameters: <names>" — fixed text "Missing workflow parameters: " plus the comma-separated names of the required parameters absent from the request. AWS answers this both when the request supplies only the optional parameters and when it supplies no parameters member at all, and starts no run.
Emulator: answers HTTP 201 and starts a PENDING run (arn/id/uuid/runOutputUri/networkingMode) for a request that supplies only the optional parameter. The emulator therefore validates undeclared parameters (cause 4) but not missing required ones.
Why: the run proceeds without a value the workflow needs. A client relying on AWS's pre-flight refusal instead gets an accepted run that can only fail later (or produce wrong output), and the failure surfaces as a run-level failure rather than a synchronous 400 at StartRun — a different error channel, status code and recovery path.
Fix: StartRun's parameter validation in the omics handler — cross-check the request's parameters against the resolved workflow/version parameterTemplate and refuse with the ValidationException above, alongside the existing undeclared-parameter check, before any run is created.

## Evidence
All five are replay output from suite simparity-behavioral-aws-v1 against this checkout.

Cause 1 — omics.create-workflow-with-zip-and-s3-definition-rejected:
  Expected: ClientError ('ValidationException', 'A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again.')
  Actual:   AssertionError: the request was accepted, answering {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'arn': 'arn:aws:omics:<region>:<account>:workflow/<id>', 'id': '<id>', 'status': 'CREATING', 'uuid': '<uuid>'}

Cause 2 — omics.create-workflow-version-with-two-definition-sources-rejected:
  Expected: ('ValidationException', 'A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again.')
  Actual:   AssertionError: expected a refusal, got {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'arn': 'arn:aws:omics:<region>:<account>:workflow/<id>/version/both-sources', 'workflowId': '<id>', 'versionName': 'both-sources', 'status': 'CREATING', 'uuid': '<uuid>'}

Cause 3 — omics.sequence-store-fallback-location-set-at-create-or-by-update:
  Expected: ('ValidationException', 'Invalid input for field fallbackLocation. Ensure the location is valid, the bucket is owned by the same account as the store, and the service is allowed to write to that location.')
  Actual:   AssertionError: the request was accepted, expected a refusal: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'id': '<store-id>', 'arn': 'arn:aws:omics:<region>:<account>:sequenceStore/<store-id>', 'name': '<name>', 'creationTime': <ts>, 'fallbackLocation': 's3://<bucket>/fallback/', 'status': 'ACTIVE', ...}
  (the refused create is the FIRST CreateSequenceStore in the check, issued before any bucket policy grants omics.amazonaws.com s3:PutObject)

Cause 4 — omics.start-run-undeclared-workflow-parameter-rejected:
  Expected: ('ValidationException', 'Unexpected workflow parameters: lane_id')
  Actual:   ('ValidationException', "parameters names [lane_id], which the workflow's parameterTemplate does not define")
  (lane_id is the request's undeclared parameter name — the variable part; the surrounding text is what diverges)

Cause 5 — omics.start-run-without-required-workflow-parameter-rejected:
  Expected: ('ValidationException', 'Missing workflow parameters: sample_id')
  Actual:   AssertionError: StartRun started a run it should refuse: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'arn': 'arn:aws:omics:<region>:<account>:run/<run-id>', 'id': '<run-id>', 'status': 'PENDING', 'uuid': '<uuid>', 'runOutputUri': 's3://<bucket>/out/<run-id>', 'networkingMode': 'RESTRICTED'}
  (the workflow's parameterTemplate was read back correctly as {'sample_id': optional False, 'read_group': optional True}, so the template is right and only the StartRun cross-check is missing)

Host, port, generated ids/uuids, bucket and role names and timestamps above are per-run values, not requirements.

## Steps to Reproduce
Replay the behavioral suite against the emulator and re-run the five checks listed in trace_ids. Per cause:

1. CreateWorkflow(name=<n>, engine=WDL, definitionZip=<zip of a one-step WDL>, definitionUri=s3://<bucket>/<key>, requestId=<token>) -> expect 400 ValidationException 'A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again.'; then ListWorkflows(name=<n>, type=PRIVATE) must return nothing.
2. CreateWorkflow with only definitionZip, wait ACTIVE, then CreateWorkflowVersion(workflowId=<id>, versionName=both-sources, engine=WDL, definitionZip=<zip>, definitionUri=s3://<bucket>/<key>, requestId=<token>) -> expect the same 400 ValidationException; GetWorkflowVersion must then answer ResourceNotFoundException 'Workflow <id> with version name both-sources not found' and ListWorkflowVersions must not list it.
3. Create an S3 bucket with NO bucket policy, then CreateSequenceStore(name=<n>, fallbackLocation=s3://<bucket>/fallback/) -> expect 400 ValidationException 'Invalid input for field fallbackLocation. Ensure the location is valid, the bucket is owned by the same account as the store, and the service is allowed to write to that location.'; ListSequenceStores(filter={name:<n>}) must return nothing. After putting a bucket policy allowing omics.amazonaws.com s3:PutObject on arn:aws:s3:::<bucket>/* with aws:SourceAccount=<account>, the same call must succeed.
4. Create a WDL workflow whose only input is sample_tag (with a default), wait ACTIVE, then StartRun(workflowId=<id>, roleArn=<role>, outputUri=s3://<bucket>/out/, requestId=<token>, parameters={'lane_id': <value>}) -> expect 400 ValidationException with message exactly 'Unexpected workflow parameters: lane_id'.
5. Create a WDL workflow with inputs `String sample_id` (no default, required) and `String read_group = "rg0"` (optional), wait ACTIVE and confirm parameterTemplate marks sample_id optional=false. Then StartRun(..., parameters={'read_group': 'rg7'}) and StartRun(... with no parameters member) -> both must be refused 400 ValidationException 'Missing workflow parameters: sample_id' and must start no run; StartRun(..., parameters={'sample_id': 'S9'}) must still be accepted and complete.
