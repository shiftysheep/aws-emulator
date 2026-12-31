Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.concurrent-glossary-create-conflict-rejected glue.concurrent-glossary-term-create-conflict-rejected glue.create-glossary-concurrent-create-race-rejected glue.delete-glossary-with-terms-conflict-accepted glue.delete-glossary-with-terms-conflict-allowed glue.e2e-glossary-term-association-workflow glue.form-type-invalid-name-pattern-rejected glue.form-type-lifecycle-put-get-delete glue.form-type-lifecycle-put-get-delete-404 glue.glossary-create-duplicate-name-rejected glue.glossary-delete-with-terms-attached-accepted glue.glossary-lifecycle-create-get-delete glue.glossary-lifecycle-create-get-delete-404 glue.glossary-term-create-against-missing-glossary-rejected glue.glossary-term-create-missing-glossary-rejected glue.glossary-term-lifecycle-create-get-delete glue.glossary-term-missing-glossary-rejected glue.glossary-term-update-nonexistent-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.concurrent-glossary-create-conflict-rejected|run#12|AssertionError|assert failures == [already_exists], (
Issue-Key: glue.concurrent-glossary-term-create-conflict-rejected|run#9|AssertionError|assert failures == [already_exists], (
Issue-Key: glue.create-glossary-concurrent-create-race-rejected|run#10|AssertionError|assert failures[0][1] == expected, f"expected {expected!r}, got {failures[0][1]!r}"
Issue-Key: glue.delete-glossary-with-terms-conflict-accepted|run#12|AssertionError|assert gone_message == expected, f"expected {expected!r}, got {gone_message!r}"
Issue-Key: glue.delete-glossary-with-terms-conflict-allowed|run#9|AssertionError|assert glossary_gone == ("EntityNotFoundException", f'{{"Message":"Business glossary {glossary_id} not found."}}'), glossary_gone
Issue-Key: glue.e2e-glossary-term-association-workflow|run#28|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.form-type-invalid-name-pattern-rejected|run#8|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.form-type-lifecycle-put-get-delete|run#17|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.form-type-lifecycle-put-get-delete-404|run#17|AssertionError|assert get_message == expected, f"expected message {expected!r}, got {get_message!r}"
Issue-Key: glue.glossary-create-duplicate-name-rejected|run#9|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-delete-with-terms-attached-accepted|run#12|AssertionError|assert gone_message == expected, f"expected message {expected!r}, got {gone_message!r}"
Issue-Key: glue.glossary-lifecycle-create-get-delete|run#15|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-lifecycle-create-get-delete-404|run#15|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-create-against-missing-glossary-rejected|run#9|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-create-missing-glossary-rejected|run#7|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-lifecycle-create-get-delete|run#21|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-missing-glossary-rejected|run#6|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: glue.glossary-term-update-nonexistent-rejected|run#6|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: ba540ab25a770bce8c57ae51b205c003e3ba3abe

# Glue business-metadata refusals still drop the JSON Message envelope (glossaries, glossary terms, form types) — REOPENS the fixed behavioral issue

> _Note: this issue was identified against the code base at commit `ba540ab25a770bce8c57ae51b205c003e3ba3abe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlossary

## Description
REOPENS 20261224T212911Z-glue-business-metadata-refusals-glossaries-glossary-terms-form.md: its fix left the call refused.

That issue is marked fixed, and so is the wire issue 20261225T063257Z-glue-glossary-asset-and-form-type-refusals-drop.md, which pinned the same envelope on GetGlossary / GetGlossaryTerm / CreateGlossary / CreateGlossaryTerm / GetFormType. Eighteen behavioral checks still fail on exactly that refusal, on the same operations, with the same divergence. No open issue owns any of them (the replay reports them unowned; the one glossary check that IS owned, glue.concurrent-glossary-delete-conflict-detected, is excluded here).

Cause 1 of 1: every refusal raised by the Glue business-metadata surface (business glossaries, glossary terms, metadata form types) carries the bare sentence as the SDK-visible error message, where AWS carries the whole JSON document '{"Message":"<sentence>"}'.

AWS: recorded behavior only for the encoding. Smithy (com.amazonaws.glue#AWSGlue) binds these operations to EntityNotFoundException, AlreadyExistsException and InvalidInputException (all errorKind client, httpError 400) and says nothing about how the message is encoded; the recordings pin the value botocore exposes as Error.Message to the JSON document above. HTTP status 400 and the error code are already correct in every one of these checks — only the message encoding diverges. The sentence inside the document is AWS's own wording, fixed text plus values taken from the request and the emulator's state, per class:
  * EntityNotFoundException on an absent glossary id — fixed text 'Business glossary ' + <the glossary identifier from the request> + ' not found.'
  * EntityNotFoundException on an absent glossary term id — 'Business glossary term ' + <the term identifier from the request> + ' not found.'
  * EntityNotFoundException on an absent metadata form type — 'Metadata form type ' + <the form type identifier from the request> + ' not found.'
  * AlreadyExistsException on a duplicate glossary name — "A glossary with name '" + <Name from the request> + "' already exists."
  * AlreadyExistsException on a duplicate glossary term name — "A glossary term with name '" + <Name> + "' already exists in glossary '" + <the glossary id> + "'."
  * InvalidInputException on PutFormType.Name off its modeled pattern — "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]\\w*$" (note: this class does NOT echo the rejected value).
In every case that whole sentence is then the content of the '{"Message":"..."}' document that the SDK surfaces, not a bare string.

Emulator: Error.Message is the inner sentence only. The sentences themselves are right; the envelope is missing. The two concurrency checks in this cluster reach the right outcome as well (exactly one success and one AlreadyExistsException for two simultaneous CreateGlossary / CreateGlossaryTerm calls on one new Name, never ConcurrentModificationException) and fail ONLY on this encoding.

Why: all of these business-metadata not-found paths share one error code, so clients distinguish them by the message payload. A client that decodes Error.Message as a JSON document — as the recordings show AWS sends — gets a decode failure instead of a not-found, and its not-found / already-exists branch (poll-until-gone, idempotent create, cleanup-on-404) never runs.

Fix: the Glue error serializer shared by the business-metadata handlers (glossary, glossary term, form type refusal paths) — it must wrap the detail sentence in the '{"Message":...}' document before setting the exception's message member. NOTE for the fixer: the previous fix attempt is recorded in 20261224T212911Z's own text, which warns that the suite looked internally inconsistent (glue.get-glossary-never-created-id-rejected asserts the bare sentence for GetGlossary not-found). Reconcile both sets against the recordings and re-replay both before submitting; closing this by re-asserting the bare sentence is what left these eighteen checks failing.

Traces: the eighteen failing check ids in trace_ids.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), verdict=mismatch on all 18, error code and HTTP status correct in every case, only Error.Message diverges. Representative lines, with this run's generated identifiers — the requirement is the envelope plus the fixed text around whatever identifier the request carried:

- glue.glossary-lifecycle-create-get-delete: expected '{"Message":"Business glossary jdc42e26zlgr7c not found."}', got 'Business glossary jdc42e26zlgr7c not found.'
- glue.glossary-lifecycle-create-get-delete-404: expected '{"Message":"Business glossary 5b4qpyz99af7ml not found."}', got the bare sentence.
- glue.glossary-term-lifecycle-create-get-delete: expected '{"Message":"Business glossary term 8usa4m6glmyqr3 not found."}', got the bare sentence.
- glue.glossary-term-update-nonexistent-rejected: expected '{"Message":"Business glossary term gt-nonexistenta856051c2 not found."}', got the bare sentence.
- glue.glossary-term-missing-glossary-rejected / glue.glossary-term-create-missing-glossary-rejected / glue.glossary-term-create-against-missing-glossary-rejected: expected '{"Message":"Business glossary <identifier> not found."}', got the bare sentence.
- glue.delete-glossary-with-terms-conflict-accepted: expected '{"Message":"Business glossary xa3iesse1xpnm0 not found."}', got 'Business glossary xa3iesse1xpnm0 not found.'
- glue.delete-glossary-with-terms-conflict-allowed: expected ('EntityNotFoundException', '{"Message":"Business glossary my2kokk99h997q not found."}'), got ('EntityNotFoundException', 'Business glossary my2kokk99h997q not found.').
- glue.glossary-delete-with-terms-attached-accepted: expected '{"Message":"Business glossary tr5m6oadji3i1t not found."}', got the bare sentence.
- glue.e2e-glossary-term-association-workflow: expected '{"Message":"Business glossary term 65bg72p4oau8mw not found."}', got the bare sentence.
- glue.glossary-create-duplicate-name-rejected: expected '{"Message":"A glossary with name \'sim2real-glossary-6cdcdd7c53e3\' already exists."}', got "A glossary with name 'sim2real-glossary-6cdcdd7c53e3' already exists."
- glue.create-glossary-concurrent-create-race-rejected: the race resolved correctly (one 200, one AlreadyExistsException); the loser's message was the bare sentence where '{"Message":"A glossary with name \'<name>\' already exists."}' is recorded.
- glue.concurrent-glossary-create-conflict-rejected: one success (200, with an Id) and one AlreadyExistsException whose message read "A glossary with name 'sim2real-glossary-createrace-0c6cdc0af8ae' already exists." instead of the document form.
- glue.concurrent-glossary-term-create-conflict-rejected: loser's message read "A glossary term with name 'sim2real-term-createrace-7f23536f1e7c' already exists in glossary 'p633nzjdcao08p'." instead of the document form.
- glue.form-type-lifecycle-put-get-delete: expected '{"Message":"Metadata form type SimBehavForm4c6060b8f9 not found."}', got the bare sentence.
- glue.form-type-lifecycle-put-get-delete-404: expected '{"Message":"Metadata form type Simsim2realformtype29c41bc2e101 not found."}', got the bare sentence.
- glue.form-type-invalid-name-pattern-rejected: expected '{"Message":"1 validation error detected: Value at \'name\' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]\\\\w*$"}', got the bare sentence.

## Steps to Reproduce
1. Boot the emulator and replay the 18 behavioral checks listed in trace_ids.
2. Minimal repro (not-found): id = glue.create_glossary(Name='g1')['Id']; glue.delete_glossary(Identifier=id); glue.get_glossary(Identifier=id) and read response['Error']['Message'] — the recording pins the JSON document '{"Message":"Business glossary <id> not found."}', the emulator returns the inner sentence. Repeat with GetGlossaryTerm / UpdateGlossaryTerm on an absent term id and GetFormType on an absent form type.
3. Minimal repro (already-exists): call CreateGlossary twice with the same Name (sequentially, or as the loser of a two-thread race) and read Error.Message on the AlreadyExistsException; same for CreateGlossaryTerm under one glossary.
4. Minimal repro (validation): glue.put_form_type(Name='lowercase', ...) and read Error.Message — expected the document form of "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]\\w*$".
