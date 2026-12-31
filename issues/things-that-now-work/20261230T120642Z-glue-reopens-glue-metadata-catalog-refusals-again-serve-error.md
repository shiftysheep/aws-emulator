Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.asset-glossary-terms-eleventh-association-rejected glue.asset-identifier-punctuation-round-trips-verbatim glue.batch-get-iterable-forms-duplicate-item-identifiers-rejected glue.batch-get-iterable-forms-malformed-asset-identifier-not-found glue.batch-get-iterable-forms-name-over-256-chars-rejected glue.create-glossary-client-token-replay-rejected-already-exists glue.create-glossary-term-repeated-client-token-refused-as-duplicate-name glue.create-glossary-with-name-taken-by-rename-rejected glue.delete-attachment-asset-identifier-past-1087-not-found-rejected glue.delete-attachment-iterable-form-name-over-256-chars-rejected glue.delete-attachment-iterable-form-without-item-rejected glue.delete-form-type-identifier-over-256-characters-rejected glue.delete-glossary-without-identifier-rejected glue.get-asset-returns-a-1087-character-identifier-whole glue.get-asset-type-identifier-over-256-characters-rejected glue.get-asset-type-never-created-id-rejected glue.get-form-type-case-variant-identifier-not-found glue.get-form-type-identifier-over-256-characters-rejected glue.get-glossary-never-created-id-rejected glue.list-asset-types-malformed-next-token-rejected glue.list-iterable-forms-overlong-identifier-not-found-empty-rejected glue.put-asset-without-forms-rejected glue.put-asset-without-name-rejected-and-utf8-name-kept glue.put-attachment-asset-identifier-outside-pattern-rejected-as-not-found glue.put-attachment-asset-identifier-past-1087-chars-rejected-as-not-found glue.put-attachment-iterable-form-without-item-identifier-rejected glue.put-attachment-unknown-form-type-rejected glue.put-attachment-without-form-type-rejected glue.put-form-type-client-token-replay-returns-original-without-reapplying glue.put-form-type-name-over-128-chars-rejected glue.put-form-type-reused-client-token-with-changed-schema-rejected glue.put-form-type-schema-over-100000-chars-rejected glue.update-glossary-never-issued-identifier-not-found glue.update-glossary-rename-onto-a-taken-name-rejected glue.update-glossary-rename-to-taken-name-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.asset-glossary-terms-eleventh-association-rejected|run#21|AssertionError|assert got == (
Issue-Key: glue.asset-identifier-punctuation-round-trips-verbatim|_assert_asset_not_found#10|AssertionError|assert message == _NESTED_NOT_FOUND.format(base=base), (
Issue-Key: glue.batch-get-iterable-forms-duplicate-item-identifiers-rejected|run#12|AssertionError|assert got == ("InvalidInputException", "Duplicate identifiers are not allowed"), (
Issue-Key: glue.batch-get-iterable-forms-malformed-asset-identifier-not-found|run#12|AssertionError|assert code == "EntityNotFoundException" and message.startswith("Asset not found"), (
Issue-Key: glue.batch-get-iterable-forms-name-over-256-chars-rejected|run#15|AssertionError|assert message == expected, f"the 256-char name was refused with {message!r}, expected {expected!r}"
Issue-Key: glue.create-glossary-client-token-replay-rejected-already-exists|run#12|AssertionError|assert message.startswith("A glossary with name '") and message.endswith("' already exists."), (
Issue-Key: glue.create-glossary-term-repeated-client-token-refused-as-duplicate-name|run#11|AssertionError|assert shaped == (
Issue-Key: glue.create-glossary-with-name-taken-by-rename-rejected|run#12|AssertionError|assert message.startswith("A glossary with name '") and message.endswith("' already exists."), (
Issue-Key: glue.delete-attachment-asset-identifier-past-1087-not-found-rejected|run#19|AssertionError|assert message.startswith("Asset not found: ") and message.endswith("zzzzzzzzzzzzzzzz"), (
Issue-Key: glue.delete-attachment-iterable-form-name-over-256-chars-rejected|run#17|AssertionError|assert (code, message) == ("InvalidInputException", unknown), (
Issue-Key: glue.delete-attachment-iterable-form-without-item-rejected|run#13|AssertionError|assert form_only == ("InvalidInputException", _PAIRING_RULE), (
Issue-Key: glue.delete-form-type-identifier-over-256-characters-rejected|run#16|AssertionError|assert message.startswith("Metadata form type ") and message.endswith(" not found."), (
Issue-Key: glue.delete-glossary-without-identifier-rejected|run#15|AssertionError|assert got == want, f"GetGlossary after the named delete answered {got!r}, expected {want!r}"
Issue-Key: glue.get-asset-returns-a-1087-character-identifier-whole|run#17|AssertionError|assert message.replace(over, "<identifier>") == "Asset not found: <identifier>", (
Issue-Key: glue.get-asset-type-identifier-over-256-characters-rejected|run#11|AssertionError|assert message.startswith("Asset type ") and message.endswith(" not found."), (
Issue-Key: glue.get-asset-type-never-created-id-rejected|run#13|AssertionError|assert message.startswith("Asset type ") and message.endswith(" not found."), (
Issue-Key: glue.get-form-type-case-variant-identifier-not-found|run#12|AssertionError|assert message.startswith("Metadata form type ") and message.endswith(" not found."), (
Issue-Key: glue.get-form-type-identifier-over-256-characters-rejected|run#12|AssertionError|assert message.startswith("Metadata form type ") and message.endswith(" not found."), (
Issue-Key: glue.get-glossary-never-created-id-rejected|run#14|AssertionError|assert message.startswith("Business glossary ") and message.endswith(" not found."), (
Issue-Key: glue.list-asset-types-malformed-next-token-rejected|run#10|AssertionError|assert got == ("InvalidInputException", "The token is malformed"), (
Issue-Key: glue.list-iterable-forms-overlong-identifier-not-found-empty-rejected|run#16|AssertionError|assert (code, message[: len(lead)]) == ("EntityNotFoundException", lead), (
Issue-Key: glue.put-asset-without-forms-rejected|run#10|AssertionError|assert message.startswith("Asset not found"), f"GetAsset not-found message was {message!r}"
Issue-Key: glue.put-asset-without-name-rejected-and-utf8-name-kept|run#10|AssertionError|assert absent_message.replace(asset_id, "<identifier>") == "Asset not found: <identifier>", (
Issue-Key: glue.put-attachment-asset-identifier-outside-pattern-rejected-as-not-found|run#18|AssertionError|assert (code, shown) == ("EntityNotFoundException", "Asset not found: <id>"), (
Issue-Key: glue.put-attachment-asset-identifier-past-1087-chars-rejected-as-not-found|run#20|AssertionError|assert (code, shown) == ("EntityNotFoundException", "Asset not found: <id>"), (
Issue-Key: glue.put-attachment-iterable-form-without-item-identifier-rejected|run#16|AssertionError|assert got == expected, f"PutAttachment with no ItemIdentifier answered {got!r}, expected {expected!r}"
Issue-Key: glue.put-attachment-unknown-form-type-rejected|run#14|AssertionError|assert (code, message) == (
Issue-Key: glue.put-attachment-without-form-type-rejected|run#14|AssertionError|assert got == _MISSING, f"PutAttachment with no form type under a new name gave {got!r}, expected {_MISSING!r}"
Issue-Key: glue.put-form-type-client-token-replay-returns-original-without-reapplying|run#13|AssertionError|assert (code, message) == ("ConcurrentModificationException", "Not fully identical request"), (
Issue-Key: glue.put-form-type-name-over-128-chars-rejected|run#15|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Key: glue.put-form-type-reused-client-token-with-changed-schema-rejected|run#12|AssertionError|assert got == ("ConcurrentModificationException", "Not fully identical request"), (
Issue-Key: glue.put-form-type-schema-over-100000-chars-rejected|run#21|AssertionError|assert message == expected, f"not-found message was {message!r}, expected {expected!r}"
Issue-Key: glue.update-glossary-never-issued-identifier-not-found|run#9|AssertionError|assert message.startswith("Business glossary ") and message.endswith(" not found."), (
Issue-Key: glue.update-glossary-rename-onto-a-taken-name-rejected|run#10|AssertionError|assert message.startswith("A glossary with name '") and message.endswith("' already exists."), (
Issue-Key: glue.update-glossary-rename-to-taken-name-rejected|run#11|AssertionError|assert message.startswith("A glossary with name '") and message.endswith("' already exists."), (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: f289a80ed5f039d9999a7586e109ce51ffa08f95

# REOPENS: Glue metadata-catalog refusals again serve Error.Message as a JSON document ('{"Message":"..."}') instead of the plain sentence (35 checks)

> _Note: this issue was identified against the code base at commit `f289a80ed5f039d9999a7586e109ce51ffa08f95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlossary

## Description
REOPENS 20261216T225108Z-glue-metadata-catalog-refusals-use-an-unmodeled-validationexception.md: its fix left the call refused. This is not a new defect — it is the same serializer fault that issue's Cause 3 closed, reintroduced. The later fixed issue 20261225T184525Z-glue-metadata-catalog-refusals-serve-the-bare-sentence.md asserted the opposite (that AWS wraps these messages in a JSON Message envelope) and its fix put the envelope back, so every refusal on the Glue metadata-catalog surface is once again double-encoded.

ONE root cause, grounded in 35 failing checks (all of the surviving, non-OWNED glue failures on the asset / glossary / glossary-term / form-type / attachment / iterable-form surface).

AWS: Smithy (com.amazonaws.glue#AWSGlue) models every error these operations raise — EntityNotFoundException, InvalidInputException, AlreadyExistsException, ConcurrentModificationException, AccessDeniedException, ThrottlingException, InternalServiceException — with a single member `Message` targeting `com.amazonaws.glue#MessageString`, i.e. a plain string ("A message describing the problem."). Nothing in the model, and nothing in these recordings, declares a nested JSON document there. The recorded refusals carry the sentence itself in `Message`, at HTTP 400 with the code unchanged, for example:
  - GetGlossary / UpdateGlossary of an unissued id: EntityNotFoundException, `Business glossary <Identifier> not found.` — fixed text `Business glossary ` + ` not found.`, variable part the glossary id copied verbatim from the request.
  - GetFormType / DeleteFormType / PutFormType of an unknown id: EntityNotFoundException, `Metadata form type <Identifier> not found.` — same split.
  - GetAssetType of an unknown id: EntityNotFoundException, `Asset type <Identifier> not found.`
  - GetAsset / PutAttachment / DeleteAttachment / BatchGetIterableForms / ListIterableForms with an identifier that is off PutAsset.Identifier's @pattern ^[a-zA-Z0-9\-\:\/\.\_\*]+$ or past its @length 1..1087, or simply absent: EntityNotFoundException, `Asset not found: <AssetIdentifier>` — fixed text `Asset not found: `, variable part the identifier as requested (so an over-long identifier yields an over-long message; the length of the message is the identifier's length plus the 17-character prefix, nothing more).
  - CreateGlossary / UpdateGlossary onto a taken name: AlreadyExistsException, `A glossary with name '<Name>' already exists.`; CreateGlossaryTerm likewise `A glossary term with name '<Name>' already exists in glossary '<GlossaryIdentifier>'.`
  - Constraint misses: InvalidInputException, `1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have length less than or equal to <n>` (PutFormType.Name @length 1..128, .Schema @length 1..100000).
  - AssociateGlossaryTerms past the 10-term cap: InvalidInputException, `Cannot exceed 10 associated glossary terms per asset` (wholly fixed text).
  - BatchGetIterableForms with a repeated ItemIdentifier: InvalidInputException, `Duplicate identifiers are not allowed` (fixed text); with an IterableFormName at the 256-character @length bound that resolves to nothing: InvalidInputException, `Unknown iterable form: <IterableFormName>. Supported: columns, fields, tags` (fixed text around the requested name).
  - PutAttachment/DeleteAttachment naming IterableFormName without ItemIdentifier: InvalidInputException, `Both iterableFormName and itemIdentifier must be present to target an item within an iterable form, or both be absent to target the asset.` (fixed text); PutAttachment with no FormTypeIdentifier: `formTypeIdentifier is required`; with an unregistered one: `Unknown form type: Type Form#glue_<accountId>#<FormTypeIdentifier> is not registered`.
  - ListAssetTypes with a NextToken it never issued: InvalidInputException, `The token is malformed` (fixed text).
  - PutFormType replaying a ClientToken against a changed request: ConcurrentModificationException, `Not fully identical request` (fixed text).

Emulator: the HTTP status (400) and the error code are right in every one of these, and the sentence the emulator composes is byte-for-byte the recorded one — but it is handed to the client re-serialized inside a one-member JSON document, so `Error.Message` reads literally `{"Message":"Business glossary <id> not found."}`, `{"Message":"Asset not found: <id>"}`, `{"Message":"The token is malformed"}`, `{"Message":"Not fully identical request"}`, and so on. The envelope adds exactly the 14 characters `{"Message":"` … `"}` and JSON-escapes the quotes inside (`A glossary with name \'x\' already exists.`), which is why the 1088-character asset-identifier messages replay at 1119 characters.

Why: every SDK surfaces `Error.Message` verbatim. A client that matches, logs or renders this message gets a JSON blob where AWS gives a sentence: message-text branching (telling an unknown form type from a missing one, an unknown iterable form from a malformed token) never matches, log scrapers and user-facing error surfaces show raw JSON, and anything that in turn json-decodes the member — which AWS never requires — mis-handles the one-member document.

Fix: the shared Glue error serializer behind the metadata-catalog handlers (assets, business glossaries, glossary terms, metadata form types, attachments, iterable forms) — the layer that fills the exception's `Message` member. It must put the sentence in `Message` directly, as it did before 20261225T184525Z's fix re-wrapped it; no handler's message text needs to change.

Traces: the 35 failing checks in trace_ids — e.g. glue.get-glossary-never-created-id-rejected ('{"Message":"Business glossary hotxhu1wtpceze not found."}'), glue.put-attachment-without-form-type-rejected ('{"Message":"formTypeIdentifier is required"}'), glue.list-asset-types-malformed-next-token-rejected ('{"Message":"The token is malformed"}'). (Glossary ids, asset ids, form-type names and account ids quoted anywhere above are this run's generated values; the requirement is the fixed text plus whatever identifier the request or state supplied.)

## Evidence
All 35 checks replayed with verdict=mismatch against the booted emulator; in every one the HTTP status 400 and the error code matched and only Error.Message diverged, by the JSON envelope alone.

- glue.get-glossary-never-created-id-rejected: got ('EntityNotFoundException', '{"Message":"Business glossary hotxhu1wtpceze not found."}'); expected ('EntityNotFoundException', 'Business glossary hotxhu1wtpceze not found.').
- glue.delete-glossary-without-identifier-rejected: got ('EntityNotFoundException', '{"Message":"Business glossary cd3oq0lk1x11fs not found."}'), expected ('EntityNotFoundException', 'Business glossary cd3oq0lk1x11fs not found.').
- glue.get-form-type-case-variant-identifier-not-found: '{"Message":"Metadata form type SIM2REALCASE8929BAA6B76E not found."}'.
- glue.get-asset-type-never-created-id-rejected: ('EntityNotFoundException', '{"Message":"Asset type amazon.glue::Absent3f62d5f22e904051baaecb504caa1860 not found."}').
- glue.asset-identifier-punctuation-round-trips-verbatim: GetAsset of the deleted asset gave '{"Message":"Asset not found: <base>:docs/guide.v2_final"}', expected 'Asset not found: <base>:docs/guide.v2_final'.
- glue.put-attachment-asset-identifier-outside-pattern-rejected-as-not-found / glue.put-attachment-asset-identifier-past-1087-chars-rejected-as-not-found: 'EntityNotFoundException' '{"Message":"Asset not found: <id>"}', expected 'EntityNotFoundException' 'Asset not found: <id>'.
- glue.get-asset-returns-a-1087-character-identifier-whole and glue.delete-attachment-asset-identifier-past-1087-not-found-rejected: the not-found message replays at 1119 characters (1088-character identifier + 'Asset not found: ' + the 14-character envelope) and so is not recognised as an asset-not-found message at all.
- glue.batch-get-iterable-forms-duplicate-item-identifiers-rejected: ('InvalidInputException', '{"Message":"Duplicate identifiers are not allowed"}').
- glue.batch-get-iterable-forms-name-over-256-chars-rejected / glue.delete-attachment-iterable-form-name-over-256-chars-rejected: ('InvalidInputException', '{"Message":"Unknown iterable form: <256-char name>. Supported: columns, fields, tags"}').
- glue.asset-glossary-terms-eleventh-association-rejected: ('InvalidInputException', '{"Message":"Cannot exceed 10 associated glossary terms per asset"}').
- glue.put-attachment-iterable-form-without-item-identifier-rejected / glue.delete-attachment-iterable-form-without-item-rejected: ('InvalidInputException', '{"Message":"Both iterableFormName and itemIdentifier must be present to target an item within an iterable form, or both be absent to target the asset."}').
- glue.put-attachment-unknown-form-type-rejected: ('InvalidInputException', '{"Message":"Unknown form type: Type Form#glue_<account>#Sim2realAbsenta774f629fe is not registered"}'); the inner sentence is exactly the expected one.
- glue.put-form-type-name-over-128-chars-rejected: '{"Message":"1 validation error detected: Value at \'name\' failed to satisfy constraint: Member must have length less than or equal to 128"}'.
- glue.put-form-type-client-token-replay-returns-original-without-reapplying and glue.put-form-type-reused-client-token-with-changed-schema-rejected: ('ConcurrentModificationException', '{"Message":"Not fully identical request"}') — code correct, envelope wrong.
- glue.create-glossary-with-name-taken-by-rename-rejected, glue.update-glossary-rename-to-taken-name-rejected, glue.update-glossary-rename-onto-a-taken-name-rejected, glue.create-glossary-client-token-replay-rejected-already-exists: '{"Message":"A glossary with name \'<name>\' already exists."}'.
- glue.create-glossary-term-repeated-client-token-refused-as-duplicate-name: ('AlreadyExistsException', '{"Message":"A glossary term with name \'ShipmentWeight\' already exists in glossary \'<glossary id>\'."}').

History: 20261216T225108Z-glue-metadata-catalog-refusals-use-an-unmodeled-validationexception.md (status fixed) names this exact fault as its Cause 3 and lists nine of these same checks; 20261225T184525Z-glue-metadata-catalog-refusals-serve-the-bare-sentence.md (status fixed) then claimed the envelope was required and re-added it. The current recordings agree with the former: Error.Message is the sentence.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral checks listed in trace_ids.
2. Minimal repro: glue.get_glossary(Identifier='<a 1-36 lowercase-alphanumeric id no CreateGlossary ever issued>') and read response['Error']['Message'] — it is the document '{"Message":"Business glossary <id> not found."}' where AWS returns the bare sentence 'Business glossary <id> not found.'.
3. glue.put_asset(AssetTypeIdentifier='amazon::ReferenceLink', Identifier='a', Name='a', Forms={...}); glue.delete_asset(Identifier='a'); glue.get_asset(Identifier='a') — Error.Message is '{"Message":"Asset not found: a"}' instead of 'Asset not found: a'.
4. glue.list_asset_types(NextToken='<24 random chars>') — Error.Message is '{"Message":"The token is malformed"}' instead of 'The token is malformed'.
5. glue.batch_get_iterable_forms(AssetIdentifier='a', IterableFormName='columns', ItemIdentifiers=['x','y','x']) — Error.Message is '{"Message":"Duplicate identifiers are not allowed"}' instead of 'Duplicate identifiers are not allowed'.
6. In each case the HTTP status is 400 and the error code is the recorded one; only Message is wrapped.
