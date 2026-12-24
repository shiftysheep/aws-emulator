Issue-Source: trace-sweep-divergence
Issue-Trace: lexv2-models-catalog-list-built-in-slot-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lexv2-models-catalog-list-built-in-slot-types
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|ListBuiltInSlotTypes|2xx->2xx|$.builtInSlotTypeSummaries[*]
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 8337eca6af8a50042d40570b3efbc019dd48602c

# lexv2-models ListBuiltInSlotTypes serves a built-in slot-type catalog whose descriptions and membership diverge from AWS, shifting every page position

> _Note: this issue was identified against the code base at commit `8337eca6af8a50042d40570b3efbc019dd48602c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBuiltInSlotTypes

## Description
Two net-new causes, both in the static built-in slot-type catalog that backs ListBuiltInSlotTypes. They share one root: the catalog table the emulator ships is not AWS's catalog — the description strings are re-worded and the set of `slotTypeSignature` entries differs — so entries land at the wrong ordinal positions and, because `maxResults` is pinned to 20, at the wrong page boundaries.

AWS: Smithy models ListBuiltInSlotTypes as POST /builtins/locales/{localeId}/slottypes returning 200 with `builtInSlotTypeSummaries` (a list of BuiltInSlotTypeSummary {slotTypeSignature, description}), `nextToken` and `localeId`; it is paginated with inputToken/outputToken `nextToken` and pageSize `maxResults`, and `BuiltInsMaxResults` has range min 20 / max 20, so a page is exactly 20 entries. The model does NOT enumerate the signatures or their descriptions, so for the catalog's contents this is recorded behavior only: the recordings show AWS's descriptions verbatim, e.g. AMAZON.Duration -> "Recognizes words that represent duration and converts them to a standard format.", AMAZON.EmailAddress -> "Recognizes words that represent an email address and converts them into a standard email address.", AMAZON.Number -> "Recognizes numeric words and converts them into digits.", AMAZON.Percentage -> "Recognizes words that represent a percentage and converts them to a number and a percent sign (%).", AMAZON.PhoneNumber -> "Recognizes words that represent a phone number and converts them into a numeric string.", AMAZON.Time -> "Recognizes words that indicate times and converts them into a time format.". The ordering the recordings show for a given locale and sort is the catalog's order.

Cause 1 of 2 — fixture lexv2-models-catalog-list-built-in-slot-types, step task#1 (the unsorted/first page). Emulator: answers 200 but the summaries diverge from position 5 onward. Each shared signature carries a paraphrase instead of AWS's text — AMAZON.Duration is served as "Recognizes words that represent a duration and converts them to a standard format." (extra article "a"), AMAZON.EmailAddress as "...converts them to a standard format." instead of "...converts them into a standard email address.", AMAZON.Number as "Recognizes words that represent a number and converts them to a standard format." instead of "Recognizes numeric words and converts them into digits.". Worse, the emulator's catalog carries signatures the recorded catalog does not hold at those positions (AMAZON.FirstName, AMAZON.LastName, AMAZON.State appear where AMAZON.Number, AMAZON.Percentage, AMAZON.PhoneNumber and AMAZON.Time are expected), so every later entry is displaced and the positions AWS fills with Number/Percentage/PhoneNumber/Time are occupied by other types. Replay reports mismatches at `$.builtInSlotTypeSummaries[5]`, `[6]`, `[9]`, `[10]`, `[11]`, `[14]` plus extra/missing entries at `[12]`, `[13]`, `[16]`.

Cause 2 of 2 — fixture lexv2-models-catalog-list-built-in-slot-types, steps task#2 and task#3 (the same catalog requested with a sort/locale variant). Emulator: same catalog defect reproduces with the displacement shifted by one position — the expected AMAZON.Duration entry is at index 6 and the emulator serves AMAZON.EmailAddress there, AMAZON.FreeFormInput appears at index 7 where AMAZON.EmailAddress is expected, and the paraphrased descriptions recur at `[11]` (Number), `[12]` (Percentage), `[13]` (PhoneNumber) and `[16]` (Time). That the offset differs between the two request shapes shows the fault is the catalog contents, not a single hard-coded page.

Why: ListBuiltInSlotTypes is the discovery call a client makes to learn which parent slot types it may reference, and its output is what a console or generator shows the user. A client relying on AWS's behavior gets descriptions that do not match AWS's documentation strings (so golden-file and snapshot assertions fail), and — because membership differs — it can be offered a signature AWS's catalog does not list at all, or fail to find one it needs. Pagination makes it worse: with `maxResults` fixed at 20, a membership error moves entries across the 20-item page edge, so a client that pages with `nextToken` sees a type on a different page than AWS serves it on, and a client that stops after page one never sees types AWS put there.

Fix: belongs in the lexv2-models service's static built-in slot-type catalog — the table/state the ListBuiltInSlotTypes handler reads. Each entry's `description` must be AWS's exact string for that signature and the set and order of `slotTypeSignature` values must match AWS's catalog for the requested `localeId`, after which the handler's existing sort and 20-per-page slicing produce the right pages. No per-request value is involved: the catalog is fixed data, so nothing here is environment-dependent.

Traces: lexv2-models-catalog-list-built-in-slot-types#task#1 (cause 1), lexv2-models-catalog-list-built-in-slot-types#task#2 and #task#3 (cause 2).

## Evidence
Cause 1 — fixture lexv2-models-catalog-list-built-in-slot-types, step task#1, ListBuiltInSlotTypes, expected 200 / actual 200, body mismatch:
  `$.builtInSlotTypeSummaries[5]` expected {slotTypeSignature: AMAZON.Duration, description: "Recognizes words that represent duration and converts them to a standard format."}; got {slotTypeSignature: AMAZON.Duration, description: "Recognizes words that represent a duration and converts them to a standard format."}
  `$.builtInSlotTypeSummaries[6]` expected {AMAZON.EmailAddress, "Recognizes words that represent an email address and converts them into a standard email address."}; got {AMAZON.EmailAddress, "Recognizes words that represent an email address and converts them to a standard format."}
  `$.builtInSlotTypeSummaries[9]` expected {AMAZON.Number, "Recognizes numeric words and converts them into digits."}; got {AMAZON.FirstName, "Recognizes words that represent a first name."}
  `$.builtInSlotTypeSummaries[10]` expected {AMAZON.Percentage, "Recognizes words that represent a percentage and converts them to a number and a percent sign (%)."}; got {AMAZON.LastName, "Recognizes words that represent a last name."}
  `$.builtInSlotTypeSummaries[11]` expected {AMAZON.PhoneNumber, "Recognizes words that represent a phone number and converts them into a numeric string."}; got {AMAZON.Number, "Recognizes words that represent a number and converts them to a standard format."}
  `$.builtInSlotTypeSummaries[14]` expected {AMAZON.Time, "Recognizes words that indicate times and converts them into a time format."}; got {AMAZON.State, "Recognizes words that represent a state."}
  additional extra/missing entries at `[12]`, `[13]`, `[16]`.
  Cluster key: `service=lexv2-models|ListBuiltInSlotTypes|status=200->200|keys=$.builtInSlotTypeSummaries[10],[11],[12],[13],[14],[16],[5],[6],[9]`.

Cause 2 — same fixture, steps task#2 and task#3 (affected_count 2), expected 200 / actual 200:
  `$.builtInSlotTypeSummaries[6]` expected {AMAZON.Duration, "...represent duration and converts them to a standard format."}; got {AMAZON.EmailAddress, "...converts them to a standard format."}
  `$.builtInSlotTypeSummaries[7]` expected {AMAZON.EmailAddress, "...into a standard email address."}; got {AMAZON.FreeFormInput, "Captures user inputs that are open ended and do not follow any specific pattern."}
  `$.builtInSlotTypeSummaries[11]` expected {AMAZON.Number, "Recognizes numeric words and converts them into digits."}; got {AMAZON.Number, "Recognizes words that represent a number and converts them to a standard format."}
  `$.builtInSlotTypeSummaries[12]` expected {AMAZON.Percentage, "...to a number and a percent sign (%)."}; got {AMAZON.Percentage, "...to a standard format."}
  `$.builtInSlotTypeSummaries[13]` expected {AMAZON.PhoneNumber, "...into a numeric string."}; got {AMAZON.PhoneNumber, "...to a standard format."}
  `$.builtInSlotTypeSummaries[16]` expected {AMAZON.Time, "...into a time format."}; got {AMAZON.Time, paraphrase}.
  Cluster key: `service=lexv2-models|ListBuiltInSlotTypes|status=200->200|keys=$.builtInSlotTypeSummaries[11],[12],[13],[16],[5],[6],[7]`.

Model citation: Smithy ListBuiltInSlotTypes, http {POST, /builtins/locales/{localeId}/slottypes, 200}; output builtInSlotTypeSummaries: BuiltInSlotTypeSummaryList; paginated {inputToken: nextToken, outputToken: nextToken, pageSize: maxResults}; BuiltInsMaxResults range min 20 max 20; BuiltInSlotTypeSummary members slotTypeSignature + description (Description, length 0..2000). The model does not enumerate catalog contents — those are recorded behavior only.

## Steps to Reproduce
1. POST /builtins/locales/en_US/slottypes (ListBuiltInSlotTypes) against the emulator's lexv2-models endpoint with no sortBy.
2. Compare `builtInSlotTypeSummaries` element by element with AWS's response: from index 5 onward the `description` strings are paraphrased (e.g. AMAZON.Duration gains the article "a"; AMAZON.EmailAddress/Number/Percentage/PhoneNumber all collapse to "...converts them to a standard format.") and signatures occupy the wrong indices (AMAZON.FirstName/LastName/State where AMAZON.Number/Percentage/PhoneNumber/Time belong).
3. Repeat with a sortBy {attribute, order} variant: the same catalog defect reproduces with the displacement offset by one index, confirming the catalog data rather than one hard-coded page is wrong.
4. Because maxResults is pinned to 20, page with `nextToken` and observe that entries cross the page boundary differently than on AWS.
5. Replay fixture lexv2-models-catalog-list-built-in-slot-types steps task#1, task#2 and task#3 to confirm.
