Issue-Source: trace-sweep-divergence
Issue-Trace: agent-registry-discoverable-record-filter-validation
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: agent-registry-discoverable-record-filter-validation
Issue-Shape-Id: com.amazonaws.agentregistry#AgentRegistry
Issue-Key: agent-registry|ListDiscoverableRegistryRecords|4xx->2xx|$.message
Issue-Key: agent-registry|ListDiscoverableRegistryRecords|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: agent-registry|ListDiscoverableRegistryRecords|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Trace-Services: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 53694bb7ddcd4fb01e651922f5b121241ab6f3d4

# ListDiscoverableRegistryRecords serves a multi-value filter with HTTP 200 instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `53694bb7ddcd4fb01e651922f5b121241ab6f3d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDiscoverableRegistryRecords

## Description
Cause 1 of 1 (fixture agent-registry-discoverable-record-filter-validation, step task#4): a `filters` entry whose `values` list holds more than one element is accepted and served instead of being refused.

AWS: `ListDiscoverableRegistryRecords` (POST /registries/{registryId}/discoverable-records-list, success code 200) takes `filters` (`RegistryRecordFilterList`, @length max 10); each `RegistryRecordFilter` has required `name` (`RegistryRecordFilterName`, enum values `recordType` | `descriptorType`) and required `values` (`DiscoverableFilterValues`, @length min 1 max 10, member `FilterValue` @length 1..255). The operation models `ValidationException` (errorKind client, httpError 400; required `message`, required `reason` defaulting to `FieldValidationFailed`). The model's @length max 10 on `values` is the wire bound only; the recorded service additionally refuses any filter that narrows its dimension to more than ONE value, answering 400 `ValidationException` with message `Filter recordType must specify exactly one value.` The message template is fixed text `Filter ` + the filter's `name` as sent in the request + ` must specify exactly one value.`; none of the request's `values` appear in it. Recorded behavior only for the count rule itself (the model states no @length max 1 on `values`); the 400 status, the `ValidationException` code and that message are what the recorded response shows.

Emulator: the step is answered HTTP 200 with a normal records page. Replay detail: `status: expected 400, got 200`; `$.message: missing (expected 'Filter recordType must specify exactly one value.', got None)`; `$headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)` — i.e. no error body and no error-type header at all. The handler's per-filter walk checks only each value's membership in the named dimension's admissible set and then treats the list as a set of alternatives, OR-ing the matches, so a two-element `values` yields a page spanning both values rather than a refusal.

Why: a client that sends a multi-value filter gets a page AWS would never serve. Against AWS such code must handle a 400 `ValidationException` and issue one request per value (or union the pages itself); against the emulator it silently receives the OR'd page, so the client's error path is never exercised and any behavior keyed on the refusal (a UI that surfaces the message, a retry that splits the filter) differs between the two environments. The same gap applies to the `descriptorType` dimension, which goes through the identical loop.

Fix: the input validation inside the `ListDiscoverableRegistryRecords` handler — the per-filter loop that resolves each entry's dimension and validates each value must additionally refuse a filter whose `values` holds more than one element, raising the operation's `ValidationException` (400, message as templated above) before authorization, registry resolution and any record read, through the same error channel the adjacent unknown-value check already uses. The matching half that ORs a filter's values then never sees multi-value input. The sibling `SearchDiscoverableRegistryRecords` read shares the filter vocabulary and should be checked for the same gap.

Related open issues: `20261225T000857Z-agent-registry-listdiscoverableregistryrecords-accepts-a-multi-value-filter-and-ors.md` describes the same fault from the BEHAVIORAL corpus but carries no wire replay key for this fixture step, so it does not gate this replay; `20261223T015159Z-...-pagination--r2.md` and `20261224T032258Z-...-wrong-behavior--r3.md` touch this operation but cover unrelated causes.

Traces: agent-registry-discoverable-record-filter-validation#task#4.

## Evidence
Fixture agent-registry-discoverable-record-filter-validation, step task#4, operation ListDiscoverableRegistryRecords (verdict: mismatch).

Expected (recorded AWS): HTTP 400, error type `ValidationException` on the `x-amzn-errortype` header, body `message` = "Filter recordType must specify exactly one value." — fixed text "Filter " + the filter `name` taken from the request + " must specify exactly one value."; no request `values` are interpolated.

Actual (emulator): HTTP 200. Replay detail verbatim:
  status: expected 400, got 200
  $.message: missing (expected 'Filter recordType must specify exactly one value.', got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

No error body member and no error-type header are emitted; a success page is returned instead. Affected cluster members (1): agent-registry-discoverable-record-filter-validation#task#4.

Smithy: ListDiscoverableRegistryRecords errors include ValidationException (client, httpError 400); RegistryRecordFilter.values -> DiscoverableFilterValues @length min 1 max 10 (wire bound only); RegistryRecordFilterName values recordType|descriptorType.

## Steps to Reproduce
1. Replay fixture `agent-registry-discoverable-record-filter-validation` against the emulator and stop at step `task#4`.
2. Equivalently, by hand: create a registry (control plane) with auto-approval and create/approve records of more than one recordType in it.
3. POST /registries/<registryId>/discoverable-records-list with body {"filters": [{"name": "recordType", "values": ["AGENT", "CUSTOM"]}]}.
4. Observe HTTP 200 and a registryRecords page spanning both values. AWS answers HTTP 400 with x-amzn-errortype: ValidationException and message "Filter recordType must specify exactly one value."
5. Repeat with {"filters": [{"name": "descriptorType", "values": [<two descriptor types>]}]} for the same gap on the other dimension.
6. Single-value filters and the unknown-value refusal ("Invalid value for filter recordType: NOTATYPE") already pass in this fixture and must stay passing after the fix.
