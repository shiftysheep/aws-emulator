Issue-Source: trace-sweep-divergence
Issue-Trace: lex-models-v2-slot-and-slot-type-listing
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lex-models-v2-slot-and-slot-type-listing lex-models-v2-test-set-import-update-and-listing lexv2-models-catalog-list-built-in-slot-types
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|ListSlots|2xx->2xx|$.slotSummaries[*].lastUpdatedDateTime
Issue-Key: lexv2-models|ListTestSetRecords|2xx->2xx|$.testSetRecords[*]
Issue-Key: lexv2-models|ListBuiltInSlotTypes|2xx->2xx|$.builtInSlotTypeSummaries[*]
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 988996b4e096ca14206bf29d022bea43df5cf06e

# lexv2-models list projections diverge from AWS: 3 net-new causes in slot, test-set-record and built-in-slot-type summaries

> _Note: this issue was identified against the code base at commit `988996b4e096ca14206bf29d022bea43df5cf06e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBuiltInSlotTypes

## Description
Three net-new causes, all on lexv2-models read/list projections. Every one answers HTTP 200 with a body whose member set differs from the body AWS serves for the same call, so the status is right and the payload is not. All three must be closed before this issue is submitted.

Cause 1 of 3 — ListSlots stamps lastUpdatedDateTime onto a slot summary AWS leaves unset.
AWS: Smithy: ListSlots output slotSummaries -> SlotSummaryList -> SlotSummary, whose member lastUpdatedDateTime (target Timestamp) is OPTIONAL and documented as "The timestamp of the last date and time that the slot was updated." Recorded behavior only: in the recorded ListSlots response for a slot that has only ever been created (never updated) in the DRAFT bot locale, the summary carries no lastUpdatedDateTime member at all. Hypothesis: AWS only populates lastUpdatedDateTime once the slot has actually been updated after creation.
Emulator: serves the member on every slot summary, filled from the emulator's own wall clock at response time (replay reported $.slotSummaries[0].lastUpdatedDateTime: type_mismatch, expected None, got a float epoch timestamp). The defect is the PRESENCE of the member on a never-updated slot, not the particular clock value, which legitimately differs per run.
Why: a client that uses lastUpdatedDateTime to decide whether a slot has been modified since creation (change detection, cache invalidation, "never updated" display) sees every freshly created slot as already updated, and sees an update time that moves on every list call rather than tracking a real mutation.
Fix: the ListSlots handler's slot-summary projection — populate lastUpdatedDateTime from the stored slot's last-update field and omit the member when the slot has no recorded update, rather than defaulting it to now().
Traces: lex-models-v2-slot-and-slot-type-listing#task#13.

Cause 2 of 3 — ListTestSetRecords drops the userTurn input's sessionState object from every test-set record.
AWS: Smithy: ListTestSetRecords output testSetRecords -> TestSetTurnRecord { recordNumber (required), conversationId, turnNumber, turnSpecification (required) }; turnSpecification.userTurn -> UserTurnSpecification { input (required), expected (required) }; input -> UserTurnInputSpecification { utteranceInput (required), requestAttributes, sessionState -> InputSessionStateSpecification }. Recorded behavior only: for a test set imported from a CSV that supplies no session attributes, AWS still serves the sessionState member on each record's userTurn input as a present object (its own members — sessionAttributes, activeContexts, runtimeHints — unset).
Emulator: omits sessionState entirely from userTurn.input for every returned record, so the records compare as structurally different (replay reported $.testSetRecords[0], [1] and [2] as missing, the only member present in expected and absent in actual being turnSpecification.userTurn.input.sessionState).
Why: a client walking the test-set records to read or rewrite session state (for example to re-upload the set with session attributes, or to diff a local test set against the service copy) finds no sessionState container to read and must special-case its absence; a round-trip of the records back into UpdateTestSet/StartTestExecution loses the member AWS returns.
Fix: the ListTestSetRecords handler's record serializer / the test-set record read model — emit the userTurn input's sessionState container for each record, with its own members omitted when the imported turn carries none.
Traces: lex-models-v2-test-set-import-update-and-listing#task#9.

Cause 3 of 3 — ListBuiltInSlotTypes serves a built-in catalog with no descriptions and with different membership and ordering than AWS's.
AWS: Smithy: ListBuiltInSlotTypes output builtInSlotTypeSummaries -> BuiltInSlotTypeSummary { slotTypeSignature, description (Description, length 0..2000, "The description of the built-in slot type.") }; maxResults is pinned to range 20..20, so the catalog is served in fixed 20-entry pages. The recorded response carries BOTH members on every entry — e.g. slotTypeSignature AMAZON.AlphaNumeric with description "Recognizes words made up of letters and numbers.", AMAZON.City with "Recognizes words that represent a city.", AMAZON.Country with "Recognizes words that represent a country.", AMAZON.Currency with "Recognizes words that represent a currency and converts them to a standard format.", AMAZON.FreeFormInput with "Captures user inputs that are open ended and do not follow any specific pattern.", AMAZON.Confirmation with "Recognizes words for Yes/No/Maybe/Don't know" — and lists them in AWS's own catalog order, which is NOT plain signature-alphabetical (AMAZON.Confirmation follows AMAZON.FreeFormInput in the recorded page).
Emulator: every summary carries slotTypeSignature only, with description omitted throughout; and the page's membership and order differ from AWS's — the emulator emits its entries in strict alphabetical signature order and includes signatures absent from AWS's recorded page (AMAZON.FirstName lands at position 7 where AWS has AMAZON.FreeFormInput), shifting every subsequent entry (positions 0..16 all diverge).
Why: a console or client that renders the built-in slot-type picker has no description text to show, and a client that pages the catalog by position or asserts on the signatures of a given page gets a different set and a different order than AWS, so any index- or page-based selection of a built-in slot type picks the wrong signature.
Fix: the ListBuiltInSlotTypes handler's static built-in catalog table — carry the per-signature description text alongside each signature, and store/serve the catalog in AWS's catalog order and membership for the requested locale rather than deriving the page by sorting the emulator's own signature set.
Traces: lexv2-models-catalog-list-built-in-slot-types#task#1 (same cluster: #task#2, #task#3).

None of these three is covered by an open issue. The existing open issue 20261217T023320Z-lexv2-models-bot-analyzer-plane-refusal-messages-are.md owns the bot-analyzer refusal-message divergences replayed in the same sweep (StopBotAnalyzer, DeleteBotAnalyzerRecommendation, ListBotAnalyzerHistory, StartBotAnalyzer) and is unrelated to these list projections; 20261216T213422Z-lexv2-models-10-net-new-causes-refusals-aws.md covers refusal classes on other surfaces.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 607 steps, 568 passed, score 93.6%). Three net-new divergence clusters, all service=lexv2-models, all expected 200 / actual 200 with diverging bodies:

1. ListSlots, fixture lex-models-v2-slot-and-slot-type-listing step task#13 —
   detail: "$.slotSummaries[0].lastUpdatedDateTime: type_mismatch (expected None, got 1797871894.148)".
   Expected: no lastUpdatedDateTime member on the summary. Actual: member present, valued from the emulator's clock.

2. ListTestSetRecords, fixture lex-models-v2-test-set-import-update-and-listing step task#9 —
   detail: "$.testSetRecords[0]: missing (expected {... 'turnSpecification': {'userTurn': {'input': {'requestAttributes': None, 'sessionState': {'activeContexts': None, 'runtimeHints': None, 'sessionAttributes': None}, 'utteranceInput': {'textInput': 'reserve a court for saturday morning'}}}}}, got {'recordNumber': 1, 'turnSpecification': {'userTurn': {'input': {'utteranceInput': {'textInput': 'reserve a court for saturday morning'}}, 'expected': {'intent': {'name': 'ReserveCourt', 'slots': {}}}}}})"; same for $.testSetRecords[1] and [2].
   Expected: userTurn.input.sessionState present (its members unset). Actual: sessionState absent.

3. ListBuiltInSlotTypes, fixture lexv2-models-catalog-list-built-in-slot-types steps task#1, task#2, task#3 —
   detail: "$.builtInSlotTypeSummaries[0]: missing (expected {'description': 'Recognizes words made up of letters and numbers.', 'slotTypeSignature': 'AMAZON.AlphaNumeric'}, got {'slotTypeSignature': 'AMAZON.AlphaNumeric'}) ... [2]: expected AMAZON.Country, got AMAZON.Confirmation ... [3]: expected AMAZON.Currency, got AMAZON.Country ... [7]: expected AMAZON.FreeFormInput, got AMAZON.FirstName ..."; positions 0 through 16 all diverge.
   Expected: every summary carries description, in AWS's catalog order/membership. Actual: description omitted everywhere, alphabetical order, extra signatures.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture lex-models-v2-slot-and-slot-type-listing to step task#13 (ListSlots over the intent's slots in the DRAFT locale) and inspect slotSummaries[0] — the emulator returns a lastUpdatedDateTime for a slot that was only created, never updated; the recorded AWS response has no such member.
3. Cause 2: replay fixture lex-models-v2-test-set-import-update-and-listing to step task#9 (ListTestSetRecords for the imported CSV test set) and inspect testSetRecords[*].turnSpecification.userTurn.input — the sessionState container AWS returns is absent.
4. Cause 3: replay fixture lexv2-models-catalog-list-built-in-slot-types steps task#1..task#3 (ListBuiltInSlotTypes for the locale) and compare builtInSlotTypeSummaries element by element — no entry carries description, and the signature at each position differs from the recorded page from position 2 onward.
