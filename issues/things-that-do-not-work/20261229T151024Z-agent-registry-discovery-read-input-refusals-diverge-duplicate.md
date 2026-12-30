Issue-Source: trace-sweep-divergence
Issue-Trace: agent-registry-discoverable-filter-list-count-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: agent-registry-discoverable-filter-list-count-bounds agent-registry-list-discoverable-filter-value-and-next-token-length-bounds agent-registry-search-type-accepted-values-and-refusals
Issue-Shape-Id: com.amazonaws.agentregistry#AgentRegistry
Issue-Key: agent-registry|ListDiscoverableRegistryRecords|4xx->2xx|$.message
Issue-Key: agent-registry|ListDiscoverableRegistryRecords|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: agent-registry|ListDiscoverableRegistryRecords|4xx->2xx|status
Issue-Key: agent-registry|ListDiscoverableRegistryRecords|4xx->4xx|$.fieldList
Issue-Key: agent-registry|ListDiscoverableRegistryRecords|4xx->4xx|$.message
Issue-Key: agent-registry|ListDiscoverableRegistryRecords|4xx->4xx|$.reason
Issue-Key: agent-registry|SearchDiscoverableRegistryRecords|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Trace-Services: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 5aa5ea49edfc9e48d094ce8b1508d4cea5f51325

# agent-registry discovery-read input refusals diverge: duplicate filter accepted, and two ValidationException bodies mis-worded

> _Note: this issue was identified against the code base at commit `5aa5ea49edfc9e48d094ce8b1508d4cea5f51325`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDiscoverableRegistryRecords

## Description
Three net-new causes on the agent-registry discovery reads (ListDiscoverableRegistryRecords, SearchDiscoverableRegistryRecords). All three are input-refusal defects: one request AWS refuses is served 200, and two refusals that are correctly raised carry a body AWS does not word that way. A fixer must close all THREE before submitting.

Cause 1 of 3 — ListDiscoverableRegistryRecords accepts two `filters` entries naming the same filter name (fixture agent-registry-discoverable-filter-list-count-bounds, step task#4; cluster also covers task#5).
AWS: `ListDiscoverableRegistryRecordsRequest$filters` is a RegistryRecordFilterList (@length max 10) of RegistryRecordFilter{name: RegistryRecordFilterName (enum recordType|descriptorType, required), values (required, @length 1..10)}. The model does not state a uniqueness rule for `name` (filters doc is only "The filters to apply to the discoverable registry record list."), so this is recorded behavior only: the recording shows AWS refusing a request that repeats a filter name with HTTP 400, header `x-amzn-errortype` naming the modeled error, and `message` = "Filter name descriptorType specified more than once." — fixed text "Filter name " + <the repeated filter name from the request> + " specified more than once."; the only variable part is the filter-name value taken from the request (here descriptorType), so the same request repeating recordType must name recordType.
Emulator: answers HTTP 200 with a result page. No `message`, no `x-amzn-errortype` header (replay: "status: expected 400, got 200; $.message: missing; $headers.x-amzn-errortype: missing").
Why: a client that repeats a filter name by mistake (a loop that appends rather than replaces a dimension) is told the query succeeded and reads the returned page as the filtered result, when AWS would have rejected the request outright. The client never learns its filter set is ill-formed, and the page it consumes has no defined relationship to the filters it asked for.
Fix: ListDiscoverableRegistryRecords' input validation — a duplicate-filter-name check that must run before the listing is served, and that emits the modeled 400 with the errortype header. NOTE: open issue 20261228T031020Z-agent-registry-listdiscoverableregistryrecords-validation--r3.md describes the same duplicate-filter path from the static surface, but it does not carry this replay key, so this cause is filed here and gated on the fixture step above.

Cause 2 of 3 — the invalid/expired pagination-token refusal uses the emulator's own wording, the wrong reason, and omits fieldList (fixture agent-registry-list-discoverable-filter-value-and-next-token-length-bounds, step task#7).
AWS: ValidationException (httpError 400) has required `message`, required `reason` (ValidationExceptionReason, default FieldValidationFailed, values CannotParse|FieldValidationFailed|IdempotentParameterMismatchException|EventInOtherSession|ResourceConflict|UnsupportedInRegion) and `fieldList` of ValidationExceptionField{name, message} — "The list of input fields that failed validation." `nextToken` is the pagination token (@length 1..4096). The recording shows AWS refusing an unrecognised token with reason "FieldValidationFailed", message "The pagination token is invalid or expired.", and fieldList = [{name: "nextToken", message: "The pagination token is invalid or expired."}]. The message is entirely fixed text; the only variable part is the field `name`, which is the member the bad token was bound to ("nextToken").
Emulator: status 400 is right, but the body is reason "CannotParse", message "nextToken is not a pagination token this service issued.", and no `fieldList` at all.
Why: a client that branches on `reason` sees CannotParse (a malformed-payload class) where AWS reports a per-field validation failure, so retry/refresh logic keyed on FieldValidationFailed never fires; a client that reads `fieldList` to point the user at the offending member gets nothing, even though the member is modeled as required content of that error; and the message is not AWS's text, so message-matching clients and logs diverge.
Fix: ListDiscoverableRegistryRecords' pagination-token validation and the ValidationException serializer — the refusal must be built as a field-validation failure (reason FieldValidationFailed) with the nextToken entry in fieldList and AWS's fixed message, not an ad-hoc parse error.

Cause 3 of 3 — the enum-constraint message for `searchType` renders the accepted value set in the wrong order (fixture agent-registry-search-type-accepted-values-and-refusals, step task#7).
AWS: `SearchDiscoverableRegistryRecordsRequest$searchType` targets SearchType, an enum whose values are HYBRID, SEMANTIC, KEYWORD; an out-of-set value is refused with the framework constraint message "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]". The recording shows the value set emitted as "[SEMANTIC, KEYWORD, HYBRID]". Fixed text: "1 validation error detected: Value at '" ... "' failed to satisfy constraint: Member must satisfy enum value set: [...]"; variable parts: the member name from the request path (searchType) and the enum's value set. The set's rendering is a constant of the API, not a per-run value — it does not vary between runs, accounts or regions.
Emulator: status 400 and the surrounding text match, but the set is rendered alphabetically: "Member must satisfy enum value set: [HYBRID, KEYWORD, SEMANTIC]".
Why: the refusal message is the only place a caller is told which values are legal; a client (or test, or docs scrape) that compares the message against AWS's sees a mismatch, and anything that parses the list positionally reads a different ordering than AWS publishes. Hypothesis: the serializer sorts enum members before formatting instead of emitting them in the order the service does.
Fix: the shared constraint-message formatter used by SearchDiscoverableRegistryRecords' input validation — emit the enum value set in the service's order rather than sorting it.

Traces: agent-registry-discoverable-filter-list-count-bounds#task#4 (and #task#5); agent-registry-list-discoverable-filter-value-and-next-token-length-bounds#task#7; agent-registry-search-type-accepted-values-and-refusals#task#7.

## Evidence
Replay of simparity-wire-aws-v1 (emulator up, 98 steps, 94 passed, 4 mismatched, score 95.9%):

1) agent-registry-discoverable-filter-list-count-bounds#task#4 — ListDiscoverableRegistryRecords, verdict mismatch, affected_count 2 (task#4, task#5):
   status: expected 400, got 200
   $.message: missing (expected 'Filter name descriptorType specified more than once.', got None)
   $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

2) agent-registry-list-discoverable-filter-value-and-next-token-length-bounds#task#7 — ListDiscoverableRegistryRecords, verdict mismatch, status 400 expected and 400 returned:
   $.reason: value_mismatch (expected 'FieldValidationFailed', got 'CannotParse')
   $.message: value_mismatch (expected 'The pagination token is invalid or expired.', got 'nextToken is not a pagination token this service issued.')
   $.fieldList: missing (expected [{'message': 'The pagination token is invalid or expired.', 'name': 'nextToken'}], got None)

3) agent-registry-search-type-accepted-values-and-refusals#task#7 — SearchDiscoverableRegistryRecords, verdict mismatch, status 400 expected and 400 returned:
   $.message: value_mismatch (expected "1 validation error detected: Value at 'searchType' failed to satisfy constraint: Member must satisfy enum value set: [SEMANTIC, KEYWORD, HYBRID]", got "1 validation error detected: Value at 'searchType' failed to satisfy constraint: Member must satisfy enum value set: [HYBRID, KEYWORD, SEMANTIC]")

Model evidence (services/service-com-amazonaws-agentregistry-agentregistry/smithy-model/com-amazonaws-agentregistry-agentregistry.json):
- ListDiscoverableRegistryRecords POST /registries/{registryId}/discoverable-records-list, errors include ValidationException (400); input filters: RegistryRecordFilterList @length max 10; nextToken @length 1..4096.
- RegistryRecordFilter{name: RegistryRecordFilterName (enum recordType|descriptorType) required, values @length 1..10 required}.
- ValidationException{message required, reason required (default FieldValidationFailed), fieldList: list of ValidationExceptionField{name required, message required}}; ValidationExceptionReason values CannotParse|FieldValidationFailed|IdempotentParameterMismatchException|EventInOtherSession|ResourceConflict|UnsupportedInRegion.
- SearchDiscoverableRegistryRecords POST /discoverable-records-search; searchType targets SearchType enum (HYBRID, SEMANTIC, KEYWORD).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture agent-registry-discoverable-filter-list-count-bounds, step task#4 (and task#5) — POST /registries/{registryId}/discoverable-records-list with two `filters` entries that both set name=descriptorType. Expect HTTP 400 with x-amzn-errortype set and message 'Filter name descriptorType specified more than once.'; the emulator answers 200 with a record page.
4. Cause 2: replay fixture agent-registry-list-discoverable-filter-value-and-next-token-length-bounds, step task#7 — the same operation with a `nextToken` the service did not issue. Expect 400 ValidationException with reason FieldValidationFailed, message 'The pagination token is invalid or expired.' and fieldList [{name: nextToken, message: 'The pagination token is invalid or expired.'}]; the emulator returns reason CannotParse, its own message, and no fieldList.
5. Cause 3: replay fixture agent-registry-search-type-accepted-values-and-refusals, step task#7 — POST /discoverable-records-search with a searchType outside the SearchType enum. Expect the constraint message to render the set as [SEMANTIC, KEYWORD, HYBRID]; the emulator renders it alphabetically as [HYBRID, KEYWORD, SEMANTIC].
6. After the fix, re-replay all three fixtures/steps listed above.
