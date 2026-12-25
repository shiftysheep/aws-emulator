Issue-Source: trace-sweep-divergence
Issue-Trace: glue-custom-entity-type-regex-string-length-bound
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-custom-entity-type-regex-string-length-bound glue-batch-delete-connection-list-and-catalog-id-edges glue-table-optimizer-column-statistics-source-control-not-found-errors glue-data-quality-ruleset-evaluation-run-cancel-and-recancel glue-workflow-trigger-lifecycle
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreateCustomEntityType|2xx->4xx|$.Name
Issue-Key: glue|CreateCustomEntityType|2xx->4xx|status
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-568bcb03-25.ErrorMessage
Issue-Key: glue|UpdateSourceControlFromJob|4xx->4xx|$.Message
Issue-Key: glue|UpdateSourceControlFromJob|4xx->4xx|$.__type
Issue-Key: glue|StartDataQualityRulesetEvaluationRun|2xx->2xx|$.RunId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].DestinationId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].SourceId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Nodes[*].UniqueId
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 64ea61cbc294f7b508bd41f9d8764f8113c28826

# glue: 5 net-new wire causes — valid-length CreateCustomEntityType refused, rewritten BatchDeleteConnection and UpdateSourceControlFromJob refusals, short minted ids

> _Note: this issue was identified against the code base at commit `64ea61cbc294f7b508bd41f9d8764f8113c28826`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCustomEntityType

## Description
Five net-new root causes found by replaying the simparity-wire-aws-v1 wire corpus against the emulator built from this checkout. All five clusters were reported with an EMPTY owned_by and an EMPTY stub_path, so no open issue carries their replay keys; where a similar open issue exists it is named under the cause and does NOT cover it. A fixer must close all five before submitting.

Cause 1 of 5 — CreateCustomEntityType refuses a RegexString that sits inside the modelled length bound.
AWS: Smithy — CreateCustomEntityType input Name and RegexString are both @required and target NameString with @length min 1 / max 255 and @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$; the output is a single Name (NameString). A request whose RegexString is exactly at the 255-character maximum and matches the pattern violates no constraint, so AWS accepts it with HTTP 200 and echoes the created Name. The operation's refusal classes are AccessDeniedException / AlreadyExistsException / IdempotentParameterMismatchException / InvalidInputException / OperationTimeoutException / ResourceNumberLimitExceededException — none of which applies to an in-bound value.
Emulator: the create is refused with HTTP 400 and no Name member in the body, so the custom entity type is never created. The refusal is the emulator's own bound check firing one character early (or on a byte/char miscount) for a value the model admits; the two follow-on steps in the same fixture (GetCustomEntityType, DeleteCustomEntityType) then also answer 400 because the entity never exists.
Why: a client that legitimately uses the full 255-character regex allowance cannot create the entity type at all against the emulator, and the whole custom-entity-type lifecycle built on it is unreachable — a boundary value that works in AWS fails here, which is the opposite of the usual safe direction.
Fix: the input-validation layer of the CreateCustomEntityType handler in the glue service crate — the NameString length check applied to RegexString (and Name) must admit the inclusive maximum of 255 rather than rejecting it.
Traces: glue-custom-entity-type-regex-string-length-bound#task#3. The downstream steps task#4 and teardown#5 of the same fixture are already owned by 20261217T143916Z-glue-refuses-requests-that-sit-inside-the-modelled.md; that issue does NOT carry task#3's key, and task#3 is the create that causes them.

Cause 2 of 5 — BatchDeleteConnection re-words the per-name not-found entry.
AWS: Smithy — BatchDeleteConnection takes CatalogId plus the @required ConnectionNameList and returns Succeeded plus Errors, a map keyed by connection name whose values are ErrorDetail (ErrorCode/ErrorMessage); only InternalServiceException and OperationTimeoutException are modelled, so an unresolvable name is reported inside Errors at HTTP 200, not as a top-level error. The per-entry text is not modelled, so recorded behavior only: AWS words it as the fixed text "Connection not found " followed by the connection name exactly as supplied in ConnectionNameList — the name is the only variable part, taken from the request; AWS names no account id and no catalog id.
Emulator: the status and the Errors keying are right, but every entry's ErrorMessage is replaced by the emulator's own sentence "Connection with name <ConnectionName> in account <AccountId> is not found", splicing in the resolved account id that AWS does not mention. One request re-words up to 25 entries (the modelled ConnectionNameList maximum) the same way.
Why: BatchDeleteConnection is a partial-success API — the caller cannot read success from the status code and must classify each entry by its message. A client matching the service's text sees a sentence that never occurs in AWS, and the injected account id makes the message environment-dependent where AWS's is not.
Fix: the per-name not-found branch of the BatchDeleteConnection handler in the glue service crate — build the ErrorDetail with AWS's fixed text plus the requested name, not an emulator-authored sentence naming the account.
Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2 (25 names in one batch, every ErrorMessage diverging). 20261218T100139Z-glue-batchdeleteconnection-not-found-entries-carry-emulator-authored.md describes the same wording fault but its recorded keys are per-run probe names, so it does not own this replay key; 20261217T130719Z-glue-refusal-messages-are-re-worded-by-the.md covers the crawler/tag/connection refusal paths and does not own it either.

Cause 3 of 5 — UpdateSourceControlFromJob answers the wrong error class with an emulator-authored message for an absent job.
AWS: Smithy — UpdateSourceControlFromJob models both ValidationException and EntityNotFoundException (plus AccessDenied/AlreadyExists/InvalidInput/InternalService/OperationTimeout), all client errors at HTTP 400. Recorded behavior: when the named JobName cannot be read for source control, AWS answers HTTP 400 with __type ValidationException and Message of the fixed form "SourceControlException: Unable to get job with name " followed by the JobName from the request — the fixed prefix "SourceControlException: Unable to get job with name " is the requirement, the job name is the only variable part.
Emulator: HTTP 400 with __type EntityNotFoundException and the message "Job not found." — a different error class and a generic sentence that neither names the job nor carries AWS's SourceControlException prefix.
Why: clients branch on __type; code that handles ValidationException for a source-control linkage failure (and that parses the job name back out of the message) takes the wrong branch, and a retry/repair path keyed on EntityNotFoundException runs where AWS would not have it run.
Fix: the not-found branch of the UpdateSourceControlFromJob handler in the glue service crate — it must raise the modelled ValidationException carrying AWS's SourceControlException text with the requested JobName interpolated, instead of reusing the generic entity-not-found refusal.
Traces: glue-table-optimizer-column-statistics-source-control-not-found-errors#task#3. The open issue 20261209T190429Z-glue-input-validation-refusals-answer-validationexception-instead-of.md covers the opposite substitution (ValidationException where InvalidInputException is due) and does not own this key.

Cause 4 of 5 — StartDataQualityRulesetEvaluationRun mints a RunId of the wrong shape.
AWS: the model types RunId as a plain HashString (@length 1..255), so recorded behavior only: a Glue data-quality RunId is the fixed prefix 'dqrun-' followed by 64 lowercase hex digits. The recording asserts the identifier by shape rather than by literal value (the fixture's expected value is the placeholder '<shaped-not-asserted>'), and the emulator's value fails that shape.
Emulator: mints 'dqrun-' plus only 32 hex digits, so the identifier is half the required length.
Why: clients that validate, key or route on the identifier's form reject an id AWS would have produced, and any fixture or assertion pinning the id's shape fails against the emulator even though the call itself succeeded.
Fix: data-quality run id minting in the glue service crate's data-quality run state — the hex digest must be 64 characters wide, not 32.
Traces: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9 (got 'dqrun-de325262225b1121ac3f8dc4d9177d59' — the concrete digits are a per-run value, the 64-hex width is the requirement). The same minting defect is described behaviorally in the open issue 20261216T225108Z-glue-iam-glue-ignores-iam-authorization-including-iam-passrole-and.md (cause 2), which carries only behavioral check ids and does not own this wire replay key.

Cause 5 of 5 — workflow graph node and edge identifiers are short digests of the wrong shape.
AWS: Smithy — Node.UniqueId and Edge.SourceId/Edge.DestinationId all target NameString (@length 1..255) and the model states no format, so recorded behavior only: GetWorkflow with IncludeGraph returns node identifiers of the form AWS mints for workflow components, which the recording asserts by shape (expected value '<shaped-not-asserted>'); every node UniqueId and the edge SourceId/DestinationId referring to it must be that same identifier.
Emulator: emits a 32-hex-digit lowercase digest for each node UniqueId and echoes it in the edge endpoints, and that value does not satisfy the recorded shape, so all four identifier keys in the graph diverge at HTTP 200. Hypothesis: the workflow graph is built with the same 32-hex id helper that produces Glue's short 'dqrun-'/'dqresult-'/MLTransform identifiers (cause 4 above), where AWS's identifiers are 64 hex digits wide.
Why: a client that stores, validates or cross-references workflow graph node ids (for example to join Edges to Nodes, or to assert an id's form) sees identifiers that cannot occur in AWS; code generating a graph layout from these ids is exercised against a shape AWS never serves.
Fix: node/edge identifier minting in the workflow graph builder of the glue service crate's workflow state — the same id helper cause 4 points at.
Traces: glue-workflow-trigger-lifecycle#task#7 (Nodes[0].UniqueId/Edges[0].SourceId got '0c50ba1f58cb6fa0f869fe41bbfd9c1b', Nodes[1].UniqueId/Edges[0].DestinationId got 'b1358e7e8996725956c25942b859352b'; the concrete digests are per-run values, the shape is the requirement). The open issue 20261216T225108Z-glue-mints-malformed-mltransform-ids-and-skips-validation.md covers MLTransform ids and does not own this key.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 3129 steps, score 84.0%). Each cause below is one divergence cluster reported with owned_by=[] and stub_path="".

Cause 1 — glue-custom-entity-type-regex-string-length-bound#task#3, CreateCustomEntityType:
  status: expected 200, got 400
  $.Name: missing (expected the created entity-type name, got None)
  The request's RegexString is a 255-character value ('\\d' repeated 127 times followed by 'x'), exactly the NameString @length maximum. Follow-on steps task#4 (GetCustomEntityType) and teardown#5 (DeleteCustomEntityType) of the same fixture also answer 400 because the entity was never created; those two are already owned.

Cause 2 — glue-batch-delete-connection-list-and-catalog-id-edges#task#2, BatchDeleteConnection, expected 200 / actual 200 with 25 diverging keys, one per name in ConnectionNameList:
  $.Errors.<connection-name>.ErrorMessage: value_mismatch
    expected: 'Connection not found <connection-name>'
    actual:   'Connection with name <connection-name> in account <account-id> is not found'
  Fixed text: 'Connection not found '. Variable part: the connection name echoed from ConnectionNameList. The account id in the emulator's sentence comes from emulator state and appears nowhere in AWS's message.

Cause 3 — glue-table-optimizer-column-statistics-source-control-not-found-errors#task#3, UpdateSourceControlFromJob, expected 400 / actual 400:
  $.__type:  value_mismatch (expected 'ValidationException', got 'EntityNotFoundException')
  $.Message: value_mismatch (expected 'SourceControlException: Unable to get job with name <JobName>', got 'Job not found.')
  Fixed text: 'SourceControlException: Unable to get job with name '. Variable part: the JobName taken from the request.

Cause 4 — glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9, StartDataQualityRulesetEvaluationRun, expected 200 / actual 200:
  $.RunId: value_mismatch (expected '<shaped-not-asserted>', got 'dqrun-de325262225b1121ac3f8dc4d9177d59')
  The emulator's id carries 32 hex digits after the 'dqrun-' prefix where AWS's carries 64; the digits themselves are per-run and not part of the requirement.

Cause 5 — glue-workflow-trigger-lifecycle#task#7, GetWorkflow, expected 200 / actual 200, four diverging keys:
  $.Workflow.Graph.Nodes[0].UniqueId:        value_mismatch (expected '<shaped-not-asserted>', got '0c50ba1f58cb6fa0f869fe41bbfd9c1b')
  $.Workflow.Graph.Nodes[1].UniqueId:        value_mismatch (expected '<shaped-not-asserted>', got 'b1358e7e8996725956c25942b859352b')
  $.Workflow.Graph.Edges[0].SourceId:        value_mismatch (expected '<shaped-not-asserted>', got '0c50ba1f58cb6fa0f869fe41bbfd9c1b')
  $.Workflow.Graph.Edges[0].DestinationId:   value_mismatch (expected '<shaped-not-asserted>', got 'b1358e7e8996725956c25942b859352b')
  All four are 32-hex-digit digests; the recorded expectation is a shape assertion, so the digests' literal values are not the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: call glue CreateCustomEntityType with a Name inside bounds and a RegexString of exactly 255 pattern-legal characters. Expected HTTP 200 echoing Name; actual HTTP 400 with no Name, after which GetCustomEntityType and DeleteCustomEntityType on that name also fail.
3. Cause 2: call glue BatchDeleteConnection with a ConnectionNameList of names that do not exist (up to the modelled 25) and read Errors.<name>.ErrorMessage. Expected 'Connection not found <name>'; actual 'Connection with name <name> in account <account-id> is not found'.
4. Cause 3: call glue UpdateSourceControlFromJob naming a JobName that does not exist. Expected HTTP 400 ValidationException 'SourceControlException: Unable to get job with name <JobName>'; actual HTTP 400 EntityNotFoundException 'Job not found.'.
5. Cause 4: call glue StartDataQualityRulesetEvaluationRun and inspect RunId. Expected 'dqrun-' + 64 lowercase hex digits; actual 'dqrun-' + 32.
6. Cause 5: create a workflow with a trigger and a job, then call glue GetWorkflow with IncludeGraph=true and inspect Workflow.Graph.Nodes[*].UniqueId and Workflow.Graph.Edges[*].SourceId/DestinationId. Actual: 32-hex-digit digests that do not match the recorded identifier shape.
7. Equivalent replay: replay_wire_corpus and inspect glue-custom-entity-type-regex-string-length-bound#task#3, glue-batch-delete-connection-list-and-catalog-id-edges#task#2, glue-table-optimizer-column-statistics-source-control-not-found-errors#task#3, glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9 and glue-workflow-trigger-lifecycle#task#7.

## Resolution

Causes 1 and 2 were already served by the checkout this fix branched from, and replaying their
units confirms it: `CreateCustomEntityType` admits every `RegexString` inside the member's
modelled length (its compile ceiling is wide enough for a 255-character class run, pinned by
`tests/all/custom_entity_type_regex_length_bound.rs`), and `BatchDeleteConnection` words a
per-entry miss as the delete's own fixed text plus the requested name, naming no account
(`state::messages::connection_not_found_in_batch`). Both units now replay clean with no change
of this fix.

Cause 3 is FIXED. A synchronization between a job and the remote repository holding its
artifacts has to read that job out of this service's stores before it can run, and when it
cannot, the refusal is the synchronization component's own — the operation's modelled
`ValidationException` whose message states that it was unable to get the job, with the
requested `JobName` as its one variable part — not the job surface's generic entity miss. Both
directions are held to it (`UpdateSourceControlFromJob` and `UpdateJobFromSourceControl`), since
both read the job before they do anything; the wording lives in one place
(`state::messages::source_control_cannot_read_job`) and `tests/all/source_control_job_miss.rs`
pins it over a table of job names and of reasons a name resolves to nothing.

Causes 4 and 5 are DECLINED: both are values the SERVICE generates per creation — the data
quality `RunId` and the workflow graph `Node$UniqueId` with the `Edge$SourceId`/`DestinationId`
that reference it. Neither member's shape fixes a form (`HashString`/`NameString`, a length and
a printable-character class, no pattern), and the emulator's values keep every invariant such a
value has: minted once where the record is created or the node enters the graph, stored with it,
reported unchanged by every later read, unique in their scope, opaque, and the handle every later
call addresses the record by — the run id additionally carrying the grammar the service's own
refusal states for it. The recorded expectations are shape assertions over one environment's
generated digits: as the resolved report
20261216T053331Z-glue-identifier-allocators-startdataqualityrulesetevaluationrun-runid-and-getworkflow-graph.md
records for these same two replay keys, `dqrun-` over 32 and over 64 hexadecimal characters and
a v4 UUID were each replayed for the run id, and ten forms for the graph node ids, and every one
diverged identically; the 64-character width this report asks for was replayed again here and
diverges as before. `tests/all/generated_identifier_form.rs` pins the rule both identifiers do
follow.
