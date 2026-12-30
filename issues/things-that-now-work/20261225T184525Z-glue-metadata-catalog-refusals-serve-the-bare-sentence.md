Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.concurrent-glossary-delete-conflict-detected glue.delete-glossary-with-terms-conflict-accepted glue.delete-glossary-with-terms-conflict-allowed glue.glossary-delete-with-terms-attached-accepted glue.glossary-lifecycle-create-get-delete glue.glossary-lifecycle-create-get-delete-404 glue.e2e-glossary-term-association-workflow glue.glossary-term-lifecycle-create-get-delete glue.form-type-lifecycle-put-get-delete glue.form-type-lifecycle-put-get-delete-404 glue.glossary-create-duplicate-name-rejected glue.concurrent-glossary-create-conflict-rejected glue.create-glossary-concurrent-create-race-rejected glue.concurrent-glossary-term-create-conflict-rejected glue.glossary-term-create-against-missing-glossary-rejected glue.glossary-term-create-missing-glossary-rejected glue.glossary-term-missing-glossary-rejected glue.glossary-term-update-nonexistent-rejected glue.form-type-invalid-name-pattern-rejected glue.delete-attachment-removes-only-named-form-from-asset
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.concurrent-glossary-delete-conflict-detected|run#16|AssertionError|assert get_error == not_found, f"expected {not_found}, got {get_error}"
Issue-Key: glue.delete-glossary-with-terms-conflict-accepted|run#12|AssertionError|assert gone_message == expected, f"expected {expected!r}, got {gone_message!r}"
Issue-Key: glue.delete-glossary-with-terms-conflict-allowed|run#9|AssertionError|assert glossary_gone == ("EntityNotFoundException", f'{{"Message":"Business glossary {glossary_id} not found."}}'), glossary_gone
Issue-Key: glue.glossary-delete-with-terms-attached-accepted|run#12|AssertionError|assert gone_message == expected, f"expected message {expected!r}, got {gone_message!r}"
Issue-Key: glue.glossary-lifecycle-create-get-delete|run#15|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-lifecycle-create-get-delete-404|run#15|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.e2e-glossary-term-association-workflow|run#28|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-lifecycle-create-get-delete|run#21|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.form-type-lifecycle-put-get-delete|run#17|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.form-type-lifecycle-put-get-delete-404|run#17|AssertionError|assert get_message == expected, f"expected message {expected!r}, got {get_message!r}"
Issue-Key: glue.glossary-create-duplicate-name-rejected|run#9|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.concurrent-glossary-create-conflict-rejected|run#12|AssertionError|assert failures == [already_exists], (
Issue-Key: glue.create-glossary-concurrent-create-race-rejected|run#10|AssertionError|assert failures[0][1] == expected, f"expected {expected!r}, got {failures[0][1]!r}"
Issue-Key: glue.concurrent-glossary-term-create-conflict-rejected|run#9|AssertionError|assert failures == [already_exists], (
Issue-Key: glue.glossary-term-create-against-missing-glossary-rejected|run#9|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-create-missing-glossary-rejected|run#7|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-missing-glossary-rejected|run#6|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-update-nonexistent-rejected|run#6|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.form-type-invalid-name-pattern-rejected|run#8|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.delete-attachment-removes-only-named-form-from-asset|run#21|AssertionError|assert got == ("EntityNotFoundException", "{}"), (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 57deee8ce87fadc6c02351306d58b04613584288

# Glue metadata-catalog refusals serve the bare sentence instead of the JSON Message envelope (7 causes)

> _Note: this issue was identified against the code base at commit `57deee8ce87fadc6c02351306d58b04613584288`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlossary

## Description
SEVEN net-new root causes in the Glue metadata-catalog surface (business glossaries, glossary terms, metadata form types, attachments). In every one the HTTP status (400) and the error CODE are right, and only the error MESSAGE diverges: AWS puts a JSON document in the exception's `Message` member — the member value is the literal string `{"Message":"<text>"}` — while the emulator serves the inner `<text>` only.

Related, but NOT covering these: open issue 20261225T063257Z-glue-glossary-asset-and-form-type-refusals-drop.md files the same serializer fault from the WIRE corpus for GetAsset, PutAttachment, DeleteAttachment, GetGlossaryTerm, GetGlossary, CreateGlossaryTerm, CreateGlossary, GetAssetType and GetFormType; the behavioral replay marked none of the checks below as owned, and causes 5, 6 and 7 name operations/error classes that issue does not name at all, so they stay broken when it is closed. Also note that open issue 20261216T225108Z-glue-metadata-catalog-refusals-use-an-unmodeled-validationexception.md asserts the OPPOSITE direction for its Cause 3 (it claims the emulator wraps and AWS does not); the recordings replayed here show AWS wrapping and the emulator not, so whichever fix lands must settle on the wrapped form.

Cause 1 of 7 — not-found reads of glossaries, glossary terms and form types (GetGlossary, GetGlossaryTerm, GetFormType).
AWS: Smithy (com.amazonaws.glue#AWSGlue) declares EntityNotFoundException on GetGlossary/GetGlossaryTerm/GetFormType with errorKind client, httpError 400, and a `Message` member targeting a plain string. The JSON-document envelope around the sentence is recorded behavior only. The message is the envelope `{"Message":"..."}` wrapping a fixed template: `Business glossary <id> not found.` for a glossary, `Business glossary term <id> not found.` for a term, `Metadata form type <identifier> not found.` for a form type. Fixed text: `Business glossary `/`Business glossary term `/`Metadata form type ` and the trailing ` not found.`; variable part: the identifier copied verbatim from the request's `Identifier` member.
Emulator: HTTP 400, code EntityNotFoundException, message = the inner sentence with no envelope, e.g. `Business glossary qt6v6y0vplfj5f not found.`
Why: every SDK surfaces `Error.Message` verbatim. A client that decodes the modelled Message member as a JSON document (as these metadata-catalog APIs require) gets a parse failure instead of a not-found, so its delete/recreate and 404-branching logic never runs.
Fix: the shared error serializer behind the Glue glossary/term/form-type handlers — it must emit the `{"Message":...}` document as the exception's Message.
Traces: glue.concurrent-glossary-delete-conflict-detected, glue.delete-glossary-with-terms-conflict-accepted, glue.delete-glossary-with-terms-conflict-allowed, glue.glossary-delete-with-terms-attached-accepted, glue.glossary-lifecycle-create-get-delete, glue.glossary-lifecycle-create-get-delete-404, glue.e2e-glossary-term-association-workflow, glue.glossary-term-lifecycle-create-get-delete, glue.form-type-lifecycle-put-get-delete, glue.form-type-lifecycle-put-get-delete-404.

Cause 2 of 7 — CreateGlossary onto a name already taken (including the loser of a concurrent name race).
AWS: Smithy binds AlreadyExistsException to CreateGlossary (client, httpError 400). Recorded behavior: HTTP 400, code AlreadyExistsException, message = `{"Message":"A glossary with name '<name>' already exists."}`. Fixed text: `A glossary with name '` ... `' already exists.` inside the envelope; variable part: the `Name` from the request. When two CreateGlossary calls race on one new Name, exactly one succeeds and the loser gets this identical refusal (not ConcurrentModificationException).
Emulator: correct status and code, and it does pick exactly one winner, but the message is the bare `A glossary with name '<name>' already exists.`
Why: a client branching on the decoded conflict payload cannot tell a name conflict from a malformed error body; the idempotent-create path breaks.
Fix: CreateGlossary's conflict path through the same error serializer.
Traces: glue.glossary-create-duplicate-name-rejected, glue.concurrent-glossary-create-conflict-rejected, glue.create-glossary-concurrent-create-race-rejected.

Cause 3 of 7 — CreateGlossaryTerm onto a term name already taken in the glossary.
AWS: Smithy binds AlreadyExistsException to CreateGlossaryTerm (client, httpError 400). Recorded behavior: HTTP 400, message = `{"Message":"A glossary term with name '<termName>' already exists in glossary '<glossaryId>'."}`. Fixed text: `A glossary term with name '` ... `' already exists in glossary '` ... `'.` inside the envelope; variable parts: the request's `Name` and `GlossaryIdentifier`.
Emulator: bare sentence, no envelope.
Why: as cause 2.
Fix: CreateGlossaryTerm's duplicate-name path through the same error serializer.
Traces: glue.concurrent-glossary-term-create-conflict-rejected.

Cause 4 of 7 — CreateGlossaryTerm whose GlossaryIdentifier names no glossary.
AWS: Smithy binds EntityNotFoundException to CreateGlossaryTerm (client, httpError 400). Recorded behavior: HTTP 400, message = `{"Message":"Business glossary <glossaryIdentifier> not found."}`, the identifier copied verbatim from the request's GlossaryIdentifier.
Emulator: bare `Business glossary <glossaryIdentifier> not found.`
Why: as cause 1 — the parent-glossary validation failure is unreadable to a client decoding the payload.
Fix: CreateGlossaryTerm's parent-glossary lookup, same serializer.
Traces: glue.glossary-term-create-against-missing-glossary-rejected, glue.glossary-term-create-missing-glossary-rejected, glue.glossary-term-missing-glossary-rejected.

Cause 5 of 7 — UpdateGlossaryTerm on an Identifier that matches no term (operation NOT named by 20261225T063257Z).
AWS: Smithy: UpdateGlossaryTerm.Identifier @required @length 1..36 @pattern ^[a-z0-9]+$; errors include EntityNotFoundException (client, httpError 400). Recorded behavior: HTTP 400, message = `{"Message":"Business glossary term <identifier> not found."}`, identifier taken from the request.
Emulator: bare `Business glossary term <identifier> not found.`
Why: as cause 1, on the update path.
Fix: UpdateGlossaryTerm's lookup path, same serializer.
Traces: glue.glossary-term-update-nonexistent-rejected.

Cause 6 of 7 — PutFormType with a Name off its pattern: the VALIDATION message also loses the envelope (operation/error class NOT named by 20261225T063257Z).
AWS: Smithy: PutFormType.Name @required @length 1..128 @pattern ^[A-Z]\w*$; PutFormType binds InvalidInputException (client, httpError 400) and does NOT bind ValidationException. Recorded behavior: HTTP 400, code InvalidInputException, message = `{"Message":"1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]\\w*$"}`. Fixed text: the `<n> validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>` template inside the envelope, with the rejected value NOT echoed; variable parts: the member name and the modelled pattern. No form type is created.
Emulator: the correct code and the correct inner template, but served as a bare string with no `{"Message":...}` envelope.
Why: validation refusals are the ones clients machine-read most; a decode of Message fails and the caller cannot see which member was rejected.
Fix: the PutFormType input-validation refusal path must go through the same enveloping error serializer as the not-found paths.
Traces: glue.form-type-invalid-name-pattern-rejected.

Cause 7 of 7 — DeleteAttachment repeated for an attachment name already deleted serves an EMPTY message instead of an empty JSON document.
AWS: Smithy: DeleteAttachment.AssetIdentifier and .AttachmentName are @required httpLabels; errors include EntityNotFoundException (client, httpError 400). Recorded behavior: the second DeleteAttachment of the same AttachmentName answers HTTP 400, code EntityNotFoundException, and the message is the literal two characters `{}` — the envelope document with no `Message` key at all, i.e. there is no sentence, but the document itself is still the message. The first delete succeeds and echoes AssetId/AttachmentName, and the asset keeps its other attachments.
Emulator: HTTP 400 and EntityNotFoundException, but the message is the empty string.
Why: a client decoding the message gets a JSON parse error on `''` rather than an empty object, so a tolerant "already gone" teardown misreads a benign repeat-delete as a transport fault.
Fix: DeleteAttachment's not-found path in the same serializer — emit the empty envelope rather than nothing.
Traces: glue.delete-attachment-removes-only-named-form-from-asset.

## Evidence
All twenty checks replayed with verdict=mismatch; status 400 and error code matched in every case, only Error.Message diverged.

Cause 1: glue.concurrent-glossary-delete-conflict-detected — expected ('EntityNotFoundException', '{"Message":"Business glossary qt6v6y0vplfj5f not found."}'), got ('EntityNotFoundException', 'Business glossary qt6v6y0vplfj5f not found.'). glue.glossary-term-lifecycle-create-get-delete — expected '{"Message":"Business glossary term v7odzsxxz8nnt2 not found."}', got 'Business glossary term v7odzsxxz8nnt2 not found.'. glue.form-type-lifecycle-put-get-delete-404 — expected '{"Message":"Metadata form type Simsim2realformtype1d279f11b865 not found."}', got the bare sentence.

Cause 2: glue.glossary-create-duplicate-name-rejected — expected '{"Message":"A glossary with name \'sim2real-glossary-2d637ac55fec\' already exists."}', got "A glossary with name 'sim2real-glossary-2d637ac55fec' already exists.". glue.concurrent-glossary-create-conflict-rejected — the race produced exactly one success and one AlreadyExistsException, but the loser's message was the bare sentence.

Cause 3: glue.concurrent-glossary-term-create-conflict-rejected — loser got ('AlreadyExistsException', "A glossary term with name 'sim2real-term-createrace-3f57a8463fe2' already exists in glossary '7yrstp9eb29akq'.") where the envelope form was expected.

Cause 4: glue.glossary-term-create-missing-glossary-rejected — expected '{"Message":"Business glossary sim2real-missing-glossary-51d6ed812afd not found."}', got the bare sentence.

Cause 5: glue.glossary-term-update-nonexistent-rejected — expected '{"Message":"Business glossary term gt-nonexistent5a7107724 not found."}', got 'Business glossary term gt-nonexistent5a7107724 not found.'.

Cause 6: glue.form-type-invalid-name-pattern-rejected — expected message '{"Message":"1 validation error detected: Value at \'name\' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]\\\\w*$"}', got "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]\\w*$".

Cause 7: glue.delete-attachment-removes-only-named-form-from-asset — a second delete of attachment 'dropMe' answered ('EntityNotFoundException', '') where ('EntityNotFoundException', '{}') was recorded.

(The glossary ids, term ids, form-type names and attachment names above are this run's generated values; the requirement is the envelope plus the fixed text around whatever identifier the request carried.)

## Steps to Reproduce
1. Boot the emulator and replay the behavioral checks listed in trace_ids.
2. Minimal repro for cause 1: glue.create_glossary(Name='g'), note Id, glue.delete_glossary(Identifier=Id), then glue.get_glossary(Identifier=Id) and read Error.Message — AWS returns the JSON document '{"Message":"Business glossary <Id> not found."}', the emulator returns the bare sentence.
3. Cause 2: call glue.create_glossary(Name='g') twice (or twice concurrently) and read Error.Message of the refusal.
4. Cause 3/4: glue.create_glossary_term(GlossaryIdentifier=<absent id>, Name='T') for the not-found form, and twice with the same Name under one glossary for the already-exists form.
5. Cause 5: glue.update_glossary_term(Identifier='gt-nonexistent', Name='X').
6. Cause 6: glue.put_form_type(Name='lowercase', Schema='structure lowercase {\n    note: String\n}') — code is InvalidInputException in both, only the envelope is missing.
7. Cause 7: put an attachment, delete it, then delete it again and compare Error.Message against the recorded '{}'.
