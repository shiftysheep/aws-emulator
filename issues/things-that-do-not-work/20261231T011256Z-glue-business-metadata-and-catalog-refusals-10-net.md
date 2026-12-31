Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.glossary-lifecycle-create-get-delete glue.glossary-lifecycle-create-get-delete-404 glue.glossary-delete-with-terms-attached-accepted glue.delete-glossary-with-terms-conflict-accepted glue.delete-glossary-with-terms-conflict-allowed glue.concurrent-glossary-delete-conflict-detected glue.glossary-create-duplicate-name-rejected glue.create-glossary-concurrent-create-race-rejected glue.concurrent-glossary-create-conflict-rejected glue.glossary-term-create-against-missing-glossary-rejected glue.glossary-term-create-missing-glossary-rejected glue.glossary-term-missing-glossary-rejected glue.concurrent-glossary-term-create-conflict-rejected glue.glossary-term-lifecycle-create-get-delete glue.e2e-glossary-term-association-workflow glue.glossary-term-update-nonexistent-rejected glue.form-type-lifecycle-put-get-delete glue.form-type-lifecycle-put-get-delete-404 glue.form-type-invalid-name-pattern-rejected glue.get-mapping-absent-source-table-rejected glue.data-quality-model-trains-on-row-count-history
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.glossary-lifecycle-create-get-delete|run#15|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-lifecycle-create-get-delete-404|run#15|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-delete-with-terms-attached-accepted|run#12|AssertionError|assert gone_message == expected, f"expected message {expected!r}, got {gone_message!r}"
Issue-Key: glue.delete-glossary-with-terms-conflict-accepted|run#12|AssertionError|assert gone_message == expected, f"expected {expected!r}, got {gone_message!r}"
Issue-Key: glue.delete-glossary-with-terms-conflict-allowed|run#9|AssertionError|assert glossary_gone == ("EntityNotFoundException", f'{{"Message":"Business glossary {glossary_id} not found."}}'), glossary_gone
Issue-Key: glue.concurrent-glossary-delete-conflict-detected|run#16|AssertionError|assert get_error == not_found, f"expected {not_found}, got {get_error}"
Issue-Key: glue.glossary-create-duplicate-name-rejected|run#9|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.create-glossary-concurrent-create-race-rejected|run#10|AssertionError|assert failures[0][1] == expected, f"expected {expected!r}, got {failures[0][1]!r}"
Issue-Key: glue.concurrent-glossary-create-conflict-rejected|run#12|AssertionError|assert failures == [already_exists], (
Issue-Key: glue.glossary-term-create-against-missing-glossary-rejected|run#9|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-create-missing-glossary-rejected|run#7|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-missing-glossary-rejected|run#6|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.concurrent-glossary-term-create-conflict-rejected|run#9|AssertionError|assert failures == [already_exists], (
Issue-Key: glue.glossary-term-lifecycle-create-get-delete|run#21|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.e2e-glossary-term-association-workflow|run#28|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-update-nonexistent-rejected|run#6|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.form-type-lifecycle-put-get-delete|run#17|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.form-type-lifecycle-put-get-delete-404|run#17|AssertionError|assert get_message == expected, f"expected message {expected!r}, got {get_message!r}"
Issue-Key: glue.form-type-invalid-name-pattern-rejected|run#8|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.get-mapping-absent-source-table-rejected|run#17|AssertionError|assert never == (400, "EntityNotFoundException", _NOT_FOUND), (
Issue-Key: glue|GetDataQualityModelResult|EntityNotFoundException
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: f5b3297bc87515ed5f03952e64b05d1253031153

# glue business-metadata and catalog refusals: 10 net-new causes — glossary/term/form-type refusals drop the JSON Message envelope, GetMapping's not-found sentence is emulator-authored, and a DetectAnomalies profile trains no model

> _Note: this issue was identified against the code base at commit `f5b3297bc87515ed5f03952e64b05d1253031153`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlossary

## Description
TEN net-new root causes in the Glue (sdkId glue, com.amazonaws.glue#AWSGlue) business-metadata and catalog surface. All ten come from behavioral checks the replay reported as failing and marked NEITHER "ALREADY FILED" NOR "OWNED by", so none of them is covered by an open issue. Each cause must be closed before this issue is submitted.

Causes 1-8 share one fault: on these business-metadata operations the exception body's `Message` member is, on the wire, a one-key JSON DOCUMENT whose only key is `Message` and whose value is the sentence — the client therefore reads Error.Message as the literal text `{"Message":"<sentence>"}`. The emulator serves the bare sentence instead. In every one of those eight clusters the HTTP status (400) and the error code already match exactly, and the sentence inside the envelope is already correct; only the envelope is missing. So causes 1-8 are one serialization rule applied on eight distinct refusal paths — each path must be closed, but the change is the same shape on each.

RELATED BUT NOT COVERING THESE: open wire issue 20261230T190411Z-glue-asset-attachment-and-glossary-refusals-drop-the.md reports the same envelope defect for GetAsset/GetAssetType/PutAttachment/DeleteAttachment and for the GetGlossary, GetGlossaryTerm, CreateGlossary (duplicate name) and CreateGlossaryTerm (absent parent) and GetFormType not-found paths, from the WIRE corpus. The replay did not report any of the behavioral clusters below as owned by it, so they are filed here with their own behavioral check ids; and causes 4, 6 and 8 (CreateGlossaryTerm's duplicate-term refusal, UpdateGlossaryTerm's not-found refusal and PutFormType's validation refusal) are paths that issue does not name at all. Open issue 20261225T202222Z-glue-5-net-new-causes-refusal-wording-for.md covers UpdateGlossary's enveloped not-found — a different operation. Open issues 20261228T085354Z-glue-job-bookmark-and-data-quality-model-reads.md and 20261228T012020Z-glue-the-data-quality-profile-reads-refuse-an.md cover the data-quality profile reads' refusal WORDING for an unknown ProfileId; cause 10 below is a different defect (a known profile whose model is never trained).

Cause 1 of 10 — GetGlossary's not-found refusal drops the envelope.
AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): GetGlossary.Identifier @required, target GlossaryId @length 1..36 @pattern ^[a-z0-9]+$; errors include EntityNotFoundException (errorKind client, httpError 400 defaulted). The model says nothing about the message — recorded behavior only: HTTP 400, code EntityNotFoundException, Error.Message is the document {"Message":"Business glossary <Identifier> not found."}. Fixed text: the `{"Message":"` envelope, `Business glossary ` and the trailing ` not found."}`; the single variable part is the glossary id copied verbatim from the request's Identifier.
Emulator: 400 and EntityNotFoundException are right; Error.Message is the bare sentence `Business glossary <id> not found.` with no envelope.
Why: every SDK surfaces Error.Message verbatim. A client that decodes this member as the JSON document these metadata-catalog APIs return gets a parse failure where it expected a not-found, so its "glossary is absent" branch (the deletion-confirming read every one of these checks performs) never runs.
Fix: the Glue error serializer behind the glossary handlers, on GetGlossary's not-found path.
Traces: glue.glossary-lifecycle-create-get-delete, glue.glossary-lifecycle-create-get-delete-404, glue.glossary-delete-with-terms-attached-accepted, glue.delete-glossary-with-terms-conflict-accepted, glue.delete-glossary-with-terms-conflict-allowed, glue.concurrent-glossary-delete-conflict-detected.

Cause 2 of 10 — CreateGlossary's duplicate-name refusal drops the envelope.
AWS: Smithy: CreateGlossary.Name @required @length 1..256, ClientToken @idempotencyToken; errors include AlreadyExistsException (client, 400). Recorded behavior only: a second CreateGlossary with a name already in use is refused HTTP 400, code AlreadyExistsException, Error.Message = {"Message":"A glossary with name '<Name>' already exists."}. Fixed text: the envelope plus `A glossary with name '` and `' already exists.`; the single variable part is the name copied verbatim from the request's Name.
Emulator: 400 and AlreadyExistsException are right; Error.Message is the bare sentence `A glossary with name '<Name>' already exists.`
Why: an idempotent-create path keys on this refusal to fall back to a read; an undecodable member sends it down the generic error path instead. Two of the three checks race two creates concurrently and require that exactly one of them carries this message.
Fix: the same Glue error serializer, on CreateGlossary's name-conflict path.
Traces: glue.glossary-create-duplicate-name-rejected, glue.create-glossary-concurrent-create-race-rejected, glue.concurrent-glossary-create-conflict-rejected.

Cause 3 of 10 — CreateGlossaryTerm's absent-parent-glossary refusal drops the envelope.
AWS: Smithy: CreateGlossaryTerm.GlossaryIdentifier @required (GlossaryId, @length 1..36 @pattern ^[a-z0-9]+$) and Name @required; errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, EntityNotFoundException, Error.Message = {"Message":"Business glossary <GlossaryIdentifier> not found."} — same fixed text as cause 1 inside the envelope, with the glossary identifier the create named as the variable part.
Emulator: 400 and EntityNotFoundException are right; Error.Message is the bare sentence.
Why: a client creating terms under a glossary it believes exists cannot decode the refusal it must act on, so it cannot distinguish "parent gone" from a malformed response.
Fix: the same serializer, on CreateGlossaryTerm's parent-glossary lookup failure path.
Traces: glue.glossary-term-create-against-missing-glossary-rejected, glue.glossary-term-create-missing-glossary-rejected, glue.glossary-term-missing-glossary-rejected.

Cause 4 of 10 — CreateGlossaryTerm's duplicate-term refusal drops the envelope.
AWS: Smithy: CreateGlossaryTerm declares AlreadyExistsException (client, 400) alongside EntityNotFoundException. Recorded behavior only: creating a second term with a name already used inside the same glossary is refused HTTP 400, AlreadyExistsException, Error.Message = {"Message":"A glossary term with name '<Name>' already exists in glossary '<GlossaryIdentifier>'."}. Fixed text: the envelope plus `A glossary term with name '`, `' already exists in glossary '` and `'.`; the two variable parts are the term name from the request and the parent glossary id from the request/state.
Emulator: 400 and AlreadyExistsException are right; Error.Message is the bare sentence `A glossary term with name '<Name>' already exists in glossary '<id>'.`
Why: same decode failure, on the conflict leg a concurrent term-create must report; the open wire issue does not name this path at all.
Fix: the same serializer, on CreateGlossaryTerm's name-conflict path.
Traces: glue.concurrent-glossary-term-create-conflict-rejected.

Cause 5 of 10 — GetGlossaryTerm's not-found refusal drops the envelope.
AWS: Smithy: GetGlossaryTerm.Identifier @required (GlossaryTermId, @length 1..36 @pattern ^[a-z0-9]+$); errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, EntityNotFoundException, Error.Message = {"Message":"Business glossary term <Identifier> not found."} — fixed text `Business glossary term ` and ` not found.` inside the envelope, with the term id from the request.
Emulator: 400 and EntityNotFoundException are right; Error.Message is the bare sentence.
Why: the read that confirms a DeleteGlossaryTerm took effect cannot be decoded, so a term-lifecycle client cannot confirm deletion.
Fix: the same serializer, on the glossary-term read path.
Traces: glue.glossary-term-lifecycle-create-get-delete, glue.e2e-glossary-term-association-workflow.

Cause 6 of 10 — UpdateGlossaryTerm's not-found refusal drops the envelope.
AWS: Smithy: UpdateGlossaryTerm.Identifier @required (GlossaryTermId, @length 1..36 @pattern ^[a-z0-9]+$), ClientToken @idempotencyToken; errors include EntityNotFoundException (client, 400). Recorded behavior only: updating a term id that names nothing is refused HTTP 400, EntityNotFoundException, Error.Message = {"Message":"Business glossary term <Identifier> not found."} — the same fixed text as cause 5, enveloped, with the requested term id as the variable part.
Emulator: 400 and EntityNotFoundException are right; Error.Message is the bare sentence.
Why: a writer reconciling a failed update branches on the decoded body; the bare sentence breaks that branch. This operation is named by neither open issue.
Fix: the same serializer, on UpdateGlossaryTerm's term-lookup failure path.
Traces: glue.glossary-term-update-nonexistent-rejected.

Cause 7 of 10 — GetFormType's not-found refusal drops the envelope.
AWS: Smithy: GetFormType.Identifier @required (FormTypeId, @length 1..256 @pattern ^(?![\.:])([\w.]+(::))?[A-Z]\w*$); errors include EntityNotFoundException (client, 400). Recorded behavior only: HTTP 400, EntityNotFoundException, Error.Message = {"Message":"Metadata form type <Identifier> not found."} — fixed text `Metadata form type ` and ` not found.` inside the envelope, with the form-type identifier from the request.
Emulator: 400 and EntityNotFoundException are right; Error.Message is the bare sentence.
Why: the post-delete read of a form type cannot be decoded, so a form-type lifecycle client cannot confirm the delete.
Fix: the same serializer, on the form-type read path.
Traces: glue.form-type-lifecycle-put-get-delete, glue.form-type-lifecycle-put-get-delete-404.

Cause 8 of 10 — PutFormType's validation refusal drops the envelope.
AWS: Smithy: PutFormType.Name @required, target FormTypeName @length 1..128 @pattern ^[A-Z]\w*$; Schema @required; errors include InvalidInputException (client, 400). Recorded behavior only: a Name violating that pattern is refused HTTP 400, InvalidInputException, Error.Message = the document {"Message":"1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"}. Fixed text: the envelope plus AWS's standard constraint-violation sentence `<n> validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: `; the variable parts are the violation count, the member name (`name`) and the modelled pattern (^[A-Z]\w*$) — not the submitted value.
Emulator: 400 and InvalidInputException are right, and the sentence itself is right, but Error.Message is the bare sentence with no {"Message":...} envelope.
Why: a client that decodes the member as the document this surface returns cannot read even its own input-validation failures. This operation is named by neither open issue.
Fix: the same serializer, on PutFormType's input-validation refusal path.
Traces: glue.form-type-invalid-name-pattern-rejected.

Cause 9 of 10 — GetMapping's not-found refusal carries an emulator-authored sentence instead of AWS's Data Catalog wrapper.
AWS: Smithy: GetMapping.Source @required (CatalogEntry), Sinks (CatalogEntries), output Mapping @required; errors include EntityNotFoundException (client, httpError 400 defaulted). Recorded behavior only: a Source naming a table that does not exist (never created, or deleted while the sink stays) is refused HTTP 400, code EntityNotFoundException, with the Data Catalog's wrapped message `Entity Not Found (Service: AmazonDataCatalog; Status Code: 400; Error Code: EntityNotFoundException; Request ID: <request id>; Proxy: null)`. Fixed text: everything except the request id — `Entity Not Found (Service: AmazonDataCatalog; Status Code: 400; Error Code: EntityNotFoundException; Request ID: `, then `; Proxy: null)`; the single variable part is the request id of that call (the check masks it before comparing, so the per-run id is not the requirement). Notably AWS does NOT name the missing table here.
Emulator: status 400 and code EntityNotFoundException are right, but the message is its own sentence `Table <TableName> not found.` — different fixed text and it leaks the requested table name.
Why: a client matching AWS's Data Catalog refusal text (or parsing the wrapper for Service/Error Code) sees a message AWS never produces, so a GetMapping-driven ETL mapping step cannot classify the failure.
Fix: GetMapping's handler/refusal path in the Glue catalog service — its EntityNotFoundException must render the AmazonDataCatalog wrapper, not the per-table sentence.
Traces: glue.get-mapping-absent-source-table-rejected.

Cause 10 of 10 — an anomaly-detection profile's RowCount statistic never gets a trained model, so GetDataQualityModelResult refuses forever.
AWS: Smithy: GetDataQualityModelResult.StatisticId and .ProfileId @required (HashString, @length 1..255); output GetDataQualityModelResultResponse {CompletedOn: Timestamp, Model: StatisticModelResults}; errors include EntityNotFoundException (client, 400). Recorded behavior only: after several evaluation runs of a ruleset containing `DetectAnomalies "RowCount"` have SUCCEEDED and the profile's RowCount statistic exists (ListDataQualityStatistics returns it with a `st-` StatisticId), AWS trains a model for that statistic and GetDataQualityModelResult(StatisticId=<st-...>, ProfileId=<dqprofile-...>) answers 200 with a non-empty Model list whose points carry Date, ActualValue (the row counts the runs saw) and ordered LowerBound/UpperBound; GetDataQualityModel then reports Status SUCCEEDED with StartedOn <= CompletedOn and no FailureReason.
Emulator: the evaluation runs SUCCEED and the RowCount statistics are recorded (the check gets past ListDataQualityStatistics and the StatisticId shape assertions), but GetDataQualityModelResult for that very StatisticId/ProfileId pair raises EntityNotFoundException `Unable to find Model Result` on every poll until the budget expires — no model is ever trained and no prediction point ever appears.
Why: a client using Glue Data Quality anomaly detection can never read predictions or bounds; the absent-model refusal is indistinguishable from a bad id, so a poll-until-trained loop never terminates.
Fix: the data-quality anomaly-detection state behind GetDataQualityModel/GetDataQualityModelResult — a profile whose runs recorded a DetectAnomalies statistic must train a model for that statistic and serve its prediction points, with the refusal reserved for ids that name nothing.
Traces: glue.data-quality-model-trains-on-row-count-history.

## Evidence
Behavioral replay (suite simparity-behavioral-aws-v1) against the booted emulator: 914/1033 checks passed; the 21 glue checks below failed and were marked neither ALREADY FILED nor OWNED.

Causes 1-8 (envelope). The checks compare the decoded Error.Message literally; the status and code matched in every one of them:
- Cause 1, GetGlossary: glue.glossary-lifecycle-create-get-delete — expected message '{"Message":"Business glossary 25u89imgrhsjov not found."}', got 'Business glossary 25u89imgrhsjov not found.'. Same single difference in glue.glossary-lifecycle-create-get-delete-404, glue.glossary-delete-with-terms-attached-accepted, glue.delete-glossary-with-terms-conflict-accepted, glue.delete-glossary-with-terms-conflict-allowed and glue.concurrent-glossary-delete-conflict-detected (the last reports it as ('EntityNotFoundException', 'Business glossary nzg0lcks9d1yvw not found.') where ('EntityNotFoundException', '{"Message":"Business glossary nzg0lcks9d1yvw not found."}') was required).
- Cause 2, CreateGlossary: glue.glossary-create-duplicate-name-rejected — expected '{"Message":"A glossary with name \'sim2real-glossary-ff065db5ed5a\' already exists."}', got "A glossary with name 'sim2real-glossary-ff065db5ed5a' already exists.". glue.create-glossary-concurrent-create-race-rejected reports the identical pair; glue.concurrent-glossary-create-conflict-rejected fails its "exactly one AlreadyExistsException with that message" assertion because the one refusal it did get carries the bare sentence.
- Cause 3, CreateGlossaryTerm (absent parent): glue.glossary-term-create-against-missing-glossary-rejected — expected '{"Message":"Business glossary 7qqgg5pkwmup4i not found."}', got 'Business glossary 7qqgg5pkwmup4i not found.'; same in glue.glossary-term-create-missing-glossary-rejected and glue.glossary-term-missing-glossary-rejected.
- Cause 4, CreateGlossaryTerm (duplicate name): glue.concurrent-glossary-term-create-conflict-rejected — the racing pair answered one 200 plus ('AlreadyExistsException', "A glossary term with name 'sim2real-term-createrace-4da730d4b27f' already exists in glossary 'b6t1zyf2wnytwr'.") where the enveloped form was required.
- Cause 5, GetGlossaryTerm: glue.glossary-term-lifecycle-create-get-delete — expected '{"Message":"Business glossary term yq0ax3v18aawgd not found."}', got 'Business glossary term yq0ax3v18aawgd not found.'; same in glue.e2e-glossary-term-association-workflow.
- Cause 6, UpdateGlossaryTerm: glue.glossary-term-update-nonexistent-rejected — expected '{"Message":"Business glossary term gt-nonexistent350d5b86d not found."}', got 'Business glossary term gt-nonexistent350d5b86d not found.'.
- Cause 7, GetFormType: glue.form-type-lifecycle-put-get-delete — expected '{"Message":"Metadata form type SimBehavForm9ff430a95f not found."}', got 'Metadata form type SimBehavForm9ff430a95f not found.'; same in glue.form-type-lifecycle-put-get-delete-404.
- Cause 8, PutFormType: glue.form-type-invalid-name-pattern-rejected — expected '{"Message":"1 validation error detected: Value at \'name\' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]\\\\w*$"}', got "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]\\w*$".

Cause 9 — glue.get-mapping-absent-source-table-rejected: after GetMapping of a live table onto its twin succeeded, GetMapping with a Source table that was never created answered (400, 'EntityNotFoundException', 'Table sim2real_behav_mapsrc_none_6de1024321a6 not found.') where (400, 'EntityNotFoundException', 'Entity Not Found (Service: AmazonDataCatalog; Status Code: 400; Error Code: EntityNotFoundException; Request ID: {request_id}; Proxy: null)') was required (the check masks the request id before comparing).

Cause 10 — glue.data-quality-model-trains-on-row-count-history: errored with botocore.errorfactory.EntityNotFoundException: An error occurred (EntityNotFoundException) when calling the GetDataQualityModelResult operation: Unable to find Model Result. The check had already passed four SUCCEEDED evaluation runs of the `Rules = [ RowCount > 0, DetectAnomalies "RowCount" ]` ruleset, read each run's ProfileId (dqprofile-...) and found exactly one RowCount statistic with a `st-` StatisticId and DoubleValue equal to the last run's row count; the poll for prediction points then raised on the first read instead of returning a Model list.

(The glossary/term/form-type/profile ids, table and glossary names, statistic ids and row counts above are this run's generated values. The requirements are the HTTP status, the error code, the envelope and the fixed message text, with identifiers taken from the request or the emulator's own state.)

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite; the 21 glue checks named in trace_ids fail.
2. Causes 1-7: glue.create_glossary(Name='g'); glue.delete_glossary(Identifier=<id>); glue.get_glossary(Identifier=<id>) — the 400 body's Message member must be the document '{"Message":"Business glossary <id> not found."}', the emulator serves the bare sentence. Repeat with create_glossary(Name='g') twice (AlreadyExistsException), create_glossary_term(GlossaryIdentifier=<deleted id>, Name='T') and twice with the same Name under one glossary (AlreadyExistsException), get_glossary_term / update_glossary_term on a deleted term id, and get_form_type on a deleted form-type id.
3. Cause 8: glue.put_form_type(Name='lowercase', Schema='structure lowercase { note: String }') — compare the InvalidInputException's Message with the enveloped '1 validation error detected: ...' document.
4. Cause 9: create a database with two tables, confirm glue.get_mapping(Source=<live table>, Sinks=[<twin>]) succeeds, then call glue.get_mapping(Source={'DatabaseName': db, 'TableName': '<never created>'}, Sinks=[<twin>]) and compare the 400 Message with 'Entity Not Found (Service: AmazonDataCatalog; Status Code: 400; Error Code: EntityNotFoundException; Request ID: <id>; Proxy: null)'. Repeat after deleting the source table.
5. Cause 10: create a ruleset 'Rules = [ RowCount > 0, DetectAnomalies "RowCount" ]' over a table, run start_data_quality_ruleset_evaluation_run four times over 4/5/6/7 rows, take the last result's ProfileId, read the RowCount StatisticId from list_data_quality_statistics, then poll glue.get_data_quality_model_result(StatisticId=<st-...>, ProfileId=<dqprofile-...>) — it must eventually return a non-empty Model; the emulator raises EntityNotFoundException 'Unable to find Model Result' indefinitely.
6. Re-replay the checks listed in trace_ids to confirm all ten causes are closed.
