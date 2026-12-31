Issue-Source: trace-sweep-divergence
Issue-Trace: glue-asset-and-attachment-not-found
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-asset-and-attachment-not-found glue-not-found-error-paths glue-glossary-and-term-lifecycle glue-glossary-error-paths glue-glossary-term-crud-lifecycle glue-glossary-term-lifecycle glue-glossary-crud-lifecycle glue-glossary-idempotent-create-and-invalid-delete
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetAsset|4xx->4xx|$.Message
Issue-Key: glue|PutAttachment|4xx->4xx|$.Message
Issue-Key: glue|DeleteAttachment|4xx->4xx|$.Message
Issue-Key: glue|GetGlossaryTerm|4xx->4xx|$.Message
Issue-Key: glue|GetGlossary|4xx->4xx|$.Message
Issue-Key: glue|CreateGlossaryTerm|4xx->4xx|$.Message
Issue-Key: glue|CreateGlossary|4xx->4xx|$.Message
Issue-Key: glue|GetAssetType|4xx->4xx|$.Message
Issue-Key: glue|GetFormType|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 079f2fc79fb315838cce8b773f1cb2332dcfe5aa

# glue asset, attachment and glossary refusals drop the JSON Message envelope (9 causes)

> _Note: this issue was identified against the code base at commit `079f2fc79fb315838cce8b773f1cb2332dcfe5aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAsset

## Description
NINE net-new root causes in the Glue (sdkId glue, com.amazonaws.glue#AWSGlue) business-metadata surface — the asset/attachment reads and writes and the glossary/glossary-term/form-type operations. All nine replayed with verdict=mismatch and NONE of them was marked owned_by or stub-blocked by the replay, so none is covered by an open issue. Each cause must be closed before this issue is submitted.

The shared fault: on these operations the exception body's `Message` member is, on the wire, a one-key JSON DOCUMENT whose only key is `Message` and whose value is the sentence — i.e. the serialized body reads {"__type":"EntityNotFoundException","Message":"{\"Message\":\"<sentence>\"}"}. The emulator serializes the bare sentence as `Message` instead. In every one of the nine clusters the HTTP status (400) and the `__type` error code matched exactly; only `$.Message` diverged, and it diverged only by the missing envelope — the sentence inside it is already correct. So the fix is one serialization rule applied on these operations' refusal paths, not nine different messages.

Smithy evidence common to all nine (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): EntityNotFoundException {Message: MessageString, FromFederationSource} and AlreadyExistsException {Message: MessageString}, both errorKind client, httpError 400 (defaulted); both are bound to the operations below. The model says nothing about the envelope or the sentence wording — those are recorded behavior only, taken from the recorded 400 responses in the fixtures named per cause.

IMPORTANT, read before fixing: resolved issue 20261227T092052Z-glue-getasset-getassettype-not-found-messages-are-wrapped.md asserted the OPPOSITE direction for GetAsset and GetAssetType (envelope removed, bare sentence wanted) from behavioral checks, and the emulator now serves the bare sentence there. A resolved issue never covers a failure, and the wire corpus recorded for these same two operations shows the enveloped body, so the recorded wire body is the ground truth for what goes over the wire here. Reconcile the two rather than flipping the whole surface again: whichever way it is fixed, the body served for these nine operations must match the recording below. Also related but NOT covering these: open issue 20261225T202222Z-glue-5-net-new-causes-refusal-wording-for.md (its cause 1 is UpdateGlossary's enveloped not-found, a different operation).

Cause 1 of 9 — GetAsset's not-found refusal.
AWS: Smithy: GetAsset.Identifier @required @length 1..1087 @pattern ^[a-zA-Z0-9\-\:\/\.\_\*]+$; errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, __type EntityNotFoundException, and Message is the document {"Message":"Asset not found: <Identifier>"}. Fixed text inside the envelope: `Asset not found: `; the single variable part is the asset identifier copied verbatim from the request's Identifier.
Emulator: status 400 and __type EntityNotFoundException are right; Message is the bare sentence `Asset not found: <Identifier>` with no {"Message":...} envelope.
Why: every SDK surfaces Error.Message verbatim. A client that decodes this member as the JSON document these metadata-catalog APIs return gets a parse failure where it expected a not-found, so its "asset is absent" branch never runs.
Fix: the Glue error serializer behind the asset handlers, on GetAsset's not-found path.
Traces: glue-asset-and-attachment-not-found#task#2, glue-not-found-error-paths#task#1.

Cause 2 of 9 — PutAttachment's unknown-asset refusal.
AWS: Smithy: PutAttachment.AssetIdentifier @required (AssetId, @length 1..1087), AttachmentName and Content @required; errors include EntityNotFoundException (client, 400). Recorded behavior only: writing an attachment to an asset that does not exist is refused with HTTP 400, __type EntityNotFoundException, Message = {"Message":"Asset not found: <AssetIdentifier>"} — same fixed text and same single variable part (the identifier from the request) as cause 1, inside the envelope.
Emulator: 400 and EntityNotFoundException are right, Message is the bare sentence.
Why: a writer reconciling a failed attachment write cannot decode the member as the document AWS returns, so it cannot distinguish "asset gone" from a malformed refusal.
Fix: the same Glue error serializer, on PutAttachment's asset-lookup failure path.
Traces: glue-asset-and-attachment-not-found#task#4, glue-not-found-error-paths#task#7.

Cause 3 of 9 — DeleteAttachment's unknown-asset refusal.
AWS: Smithy: DeleteAttachment.AssetIdentifier and AttachmentName @required; errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, __type EntityNotFoundException, Message = {"Message":"Asset not found: <AssetIdentifier>"} (fixed text `Asset not found: ` plus the request's identifier), enveloped.
Emulator: 400 and EntityNotFoundException are right, Message is the bare sentence.
Why: a teardown that deletes attachments best-effort branches on this refusal's decoded body; the bare sentence breaks that branch.
Fix: the same serializer, on DeleteAttachment's asset-lookup failure path.
Traces: glue-asset-and-attachment-not-found#task#5, glue-not-found-error-paths#task#6.

Cause 4 of 9 — GetGlossaryTerm's not-found refusal.
AWS: Smithy: GetGlossaryTerm.Identifier @required @length 1..36 @pattern ^[a-z0-9]+$; errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, __type EntityNotFoundException, Message = {"Message":"Business glossary term <Identifier> not found."} — fixed text `Business glossary term ` and the trailing ` not found.`, with the term id copied from the request.
Emulator: 400 and EntityNotFoundException are right, Message is the bare sentence.
Why: as above — the member is prose where the client decodes a document.
Fix: the same serializer, on the glossary-term read path.
Traces: glue-glossary-and-term-lifecycle#task#8 (cluster of 6: also glue-glossary-error-paths#task#2, glue-glossary-term-crud-lifecycle#task#7 and #task#9, glue-glossary-term-lifecycle#task#9, glue-not-found-error-paths#task#5).

Cause 5 of 9 — GetGlossary's not-found refusal.
AWS: Smithy: GetGlossary.Identifier @required @length 1..36 @pattern ^[a-z0-9]+$; errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, __type EntityNotFoundException, Message = {"Message":"Business glossary <Identifier> not found."} — fixed text `Business glossary ` and ` not found.`, with the glossary id from the request.
Emulator: 400 and EntityNotFoundException are right, Message is the bare sentence.
Why: the same decode failure, on the read a deletion-confirming client issues.
Fix: the same serializer, on the glossary read path.
Traces: glue-glossary-crud-lifecycle#teardown#5 (cluster of 6: also glue-glossary-error-paths#task#1, glue-glossary-idempotent-create-and-invalid-delete#task#4 and #task#6, glue-glossary-term-lifecycle#teardown#11, glue-not-found-error-paths#task#4).

Cause 6 of 9 — CreateGlossaryTerm's refusal when the named glossary does not exist.
AWS: Smithy: CreateGlossaryTerm.GlossaryIdentifier @required (GlossaryId, @length 1..36 @pattern ^[a-z0-9]+$) and Name @required; errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, __type EntityNotFoundException, Message = {"Message":"Business glossary <GlossaryIdentifier> not found."} — fixed text as in cause 5, the variable part being the glossary identifier the create named.
Emulator: 400 and EntityNotFoundException are right, Message is the bare sentence.
Why: a client creating terms under a glossary it believes exists cannot read the refusal it must act on.
Fix: the same serializer, on CreateGlossaryTerm's parent-glossary lookup failure path.
Traces: glue-glossary-error-paths#task#3, glue-glossary-term-lifecycle#task#7.

Cause 7 of 9 — CreateGlossary's duplicate-name refusal.
AWS: Smithy: CreateGlossary.Name @required @length 1..256, ClientToken @idempotencyToken; errors include AlreadyExistsException (client, 400). Recorded behavior only: creating a second glossary with a name already in use is refused with HTTP 400, __type AlreadyExistsException, Message = {"Message":"A glossary with name '<Name>' already exists."} — fixed text `A glossary with name '` and `' already exists.` (the name single-quoted), with the name copied verbatim from the request's Name.
Emulator: 400 and AlreadyExistsException are right, Message is the bare sentence `A glossary with name '<Name>' already exists.` with no envelope.
Why: an idempotent-create path keys on this refusal to fall back to a read; the undecodable member sends it down the error path instead.
Fix: the same serializer, on CreateGlossary's name-conflict path.
Traces: glue-glossary-idempotent-create-and-invalid-delete#task#2.

Cause 8 of 9 — GetAssetType's not-found refusal.
AWS: Smithy: GetAssetType.Identifier @required @length 1..256; errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, __type EntityNotFoundException, Message = {"Message":"Asset type <Identifier> not found."} — fixed text `Asset type ` and ` not found.`, with the identifier from the request.
Emulator: 400 and EntityNotFoundException are right, Message is the bare sentence. (This is the operation resolved issue 20261227T092052Z drove in the opposite direction — see the note above.)
Fix: the same serializer, on the asset-type read path.
Traces: glue-not-found-error-paths#task#2.

Cause 9 of 9 — GetFormType's not-found refusal.
AWS: Smithy: GetFormType.Identifier @required @length 1..256 @pattern ^(?![\.:])([\w.]+(::))?[A-Z]\w*$; errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, __type EntityNotFoundException, Message = {"Message":"Metadata form type <Identifier> not found."} — fixed text `Metadata form type ` and ` not found.`, with the form-type identifier from the request.
Emulator: 400 and EntityNotFoundException are right, Message is the bare sentence.
Fix: the same serializer, on the form-type read path.
Traces: glue-not-found-error-paths#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 386 fixtures, 3133 steps, score 89.7%). All nine clusters below are verdict=mismatch with expected_status 400 == actual_status 400 and a matching __type; the ONLY diverging key is $.Message, and it diverges only by the missing {"Message":...} envelope.

Cause 1 — glue-asset-and-attachment-not-found#task#2 (GetAsset, 2 steps): $.Message expected '{"Message":"Asset not found: <assetIdentifier>"}', got 'Asset not found: <assetIdentifier>'.
Cause 2 — glue-asset-and-attachment-not-found#task#4 (PutAttachment, 2 steps): expected '{"Message":"Asset not found: <assetIdentifier>"}', got 'Asset not found: <assetIdentifier>'.
Cause 3 — glue-asset-and-attachment-not-found#task#5 (DeleteAttachment, 2 steps): expected '{"Message":"Asset not found: <assetIdentifier>"}', got 'Asset not found: <assetIdentifier>'.
Cause 4 — glue-glossary-and-term-lifecycle#task#8 (GetGlossaryTerm, 6 steps): expected '{"Message":"Business glossary term <termId> not found."}', got 'Business glossary term <termId> not found.'.
Cause 5 — glue-glossary-crud-lifecycle#teardown#5 (GetGlossary, 6 steps): expected '{"Message":"Business glossary <glossaryId> not found."}', got 'Business glossary <glossaryId> not found.'.
Cause 6 — glue-glossary-error-paths#task#3 (CreateGlossaryTerm, 2 steps): expected '{"Message":"Business glossary <glossaryIdentifier> not found."}', got 'Business glossary <glossaryIdentifier> not found.'.
Cause 7 — glue-glossary-idempotent-create-and-invalid-delete#task#2 (CreateGlossary, AlreadyExistsException): expected '{"Message":"A glossary with name \'<name>\' already exists."}', got "A glossary with name '<name>' already exists.".
Cause 8 — glue-not-found-error-paths#task#2 (GetAssetType): expected '{"Message":"Asset type <assetTypeId> not found."}', got 'Asset type <assetTypeId> not found.'.
Cause 9 — glue-not-found-error-paths#task#3 (GetFormType): expected '{"Message":"Metadata form type <formTypeId> not found."}', got 'Metadata form type <formTypeId> not found.'.

(The asset ids, glossary ids, term ids, names and form-type ids in the recorded bodies are this run's generated values — e.g. the probe asset id and the 14-character lowercase glossary/term ids. The requirement is the envelope plus the fixed text, with the identifier/name taken verbatim from the request or the emulator's state; no recorded identifier is itself part of the contract.)

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (trace set simparity-wire-aws-v1); the nine clusters above report verdict=mismatch on $.Message.
2. Cause 1: glue.get_asset(Identifier='<an identifier no PutAsset created>') and read the raw 400 body — AWS's Message member is the document '{"Message":"Asset not found: <identifier>"}', the emulator's is the bare sentence.
3. Causes 2 and 3: glue.put_attachment(AssetIdentifier='<absent asset>', AttachmentName='Att', Content=...) and glue.delete_attachment(AssetIdentifier='<absent asset>', AttachmentName='Att') — compare the Message member of each 400 body the same way.
4. Causes 4 and 5: glue.get_glossary_term(Identifier='<absent term id>') and glue.get_glossary(Identifier='<absent glossary id>') — expect the enveloped 'Business glossary term <id> not found.' / 'Business glossary <id> not found.'.
5. Cause 6: glue.create_glossary_term(GlossaryIdentifier='<absent glossary id>', Name='Term') — expect the enveloped 'Business glossary <id> not found.'.
6. Cause 7: glue.create_glossary(Name='g') twice — the second call must answer AlreadyExistsException with Message '{"Message":"A glossary with name \'g\' already exists."}'.
7. Causes 8 and 9: glue.get_asset_type(Identifier='<absent asset type>') and glue.get_form_type(Identifier='<absent form type>') — expect the enveloped 'Asset type <id> not found.' / 'Metadata form type <id> not found.'.
8. Re-replay the fixture steps listed in Issue-Trace/Issue-Step and Issue-Trace-Ids to confirm all nine are closed.
