Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: agent-registry.list-discoverable-filters-by-record-and-descriptor-type
Issue-Shape-Id: com.amazonaws.agentregistry#AgentRegistry
Issue-Key: agent-registry.list-discoverable-filters-by-record-and-descriptor-type|_error#12|AssertionError|raise AssertionError(f"expected the call to be rejected, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Trace-Services: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 87f7f0026556b192785a4abb0e989ece9f2e43d7

# ListDiscoverableRegistryRecords accepts a multi-value filter and ORs the values instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `87f7f0026556b192785a4abb0e989ece9f2e43d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDiscoverableRegistryRecords

## Description
Cause 1 of 1: a `filters` entry carrying more than one element in `values` is served instead of refused.

Failing check ids: agent-registry.list-discoverable-filters-by-record-and-descriptor-type

AWS: `ListDiscoverableRegistryRecords` takes `filters` (`RegistryRecordFilterList`, `@length max 10`) whose member `RegistryRecordFilter` has required `name` (`RegistryRecordFilterName`, values `recordType` | `descriptorType`) and required `values` (`DiscoverableFilterValues`, `@length min 1 max 10`). The model's length bound on `values` is the wire bound only; the recorded service additionally refuses a filter that narrows one dimension to more than ONE value, answering the operation's modelled `ValidationException` (HTTP 400, `ValidationException`) with the message `Filter recordType must specify exactly one value.` — fixed text `Filter ` + the `name` the filter carried (a value from the request) + ` must specify exactly one value.`, no values of the request's `values` list in it. Recorded behavior only for the count rule itself (the model states no `@length max 1`); the status, code and message above are what the recording shows. The sibling unknown-value rule in the same recording is `ValidationException` with `Invalid value for filter recordType: NOTATYPE` — fixed text `Invalid value for filter ` + the filter's `name` + `: ` + the offending value, both taken from the request — which this emulator already produces, so only the count rule diverges.

Emulator: the call is accepted with HTTP 200. `filters=[{name: "recordType", values: ["AGENT", "CUSTOM"]}]` returned `registryRecords` containing BOTH the AGENT record and the CUSTOM record: the handler reads a filter's `values` as a set of alternatives and matches a record whose value in the named dimension is ANY of them. The replay fails at `_error(...)`: `AssertionError: expected the call to be rejected, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'registryRecords': [{... 'recordType': 'CUSTOM' ...}, {... 'recordType': 'AGENT' ...}]}`. Nothing in the request walk bounds the element count of `values`; only each element's membership in the dimension's admissible set is checked, per value.

Why: a client that sends two values gets a page AWS would never have served. Against AWS it must handle a 400 `ValidationException` and issue one request per value (or union the pages itself); against the emulator the same code silently takes the OR'd page, so the emulator validates a request class AWS rejects and the client's error path for it is never exercised — and any client that depends on the refusal (a UI that surfaces the message, a retry that splits the filter) behaves differently in the two environments. The same gap applies to `descriptorType`, which goes through the identical loop.

Fix: the input validation inside the `ListDiscoverableRegistryRecords` handler — the per-filter loop that resolves each entry into its `FilterDimension` and checks each value's admissibility must additionally refuse a filter whose `values` holds more than one element, before authorization, registry resolution and any record read, in the same `ValidationException` channel the adjacent value check uses. The matching half (`matches_filters`, which ORs a filter's values) then has no multi-value input to read. The sibling `SearchDiscoverableRegistryRecords` read shares the filter vocabulary and should be checked for the same gap. Unrelated open issues touching this operation (`20261223T015159Z-...-pagination--r2.md`, `20261224T032258Z-...-wrong-behavior--r3.md`, `20261220T110940Z-...-maintainability--r4.md`) do not cover this cause.

Traces: agent-registry.list-discoverable-filters-by-record-and-descriptor-type. Note the check's second expectation in the same loop (the unknown-value message) was never reached because the first iteration already failed, so re-replay the whole check after the fix. Code citations: services/service-com-amazonaws-agentregistry-agentregistry/src/ops/list_discoverable_registry_records.rs:174-202 (the per-filter loop, which checks only value membership) and :495-511 (`matches_filters`, documented as treating `values` as "a set of alternatives").

## Evidence
Expected (AWS, recorded): ListDiscoverableRegistryRecords with filters=[{"name": "recordType", "values": ["AGENT", "CUSTOM"]}] is refused HTTP 400, Error.Code="ValidationException", Error.Message="Filter recordType must specify exactly one value." (fixed text "Filter " + the request's filter name + " must specify exactly one value.").

Actual (emulator): HTTP 200 with a page of records matching EITHER value:
{'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', ...}}, 'registryRecords': [{'recordId': '...', 'name': 'sim2real-behav-ar-rec-...', 'recordType': 'CUSTOM', 'status': 'APPROVED', 'descriptorTypes': ['custom']}, {'recordId': '...', 'name': 'sim2real-behav-ar-rec-...', 'recordType': 'AGENT', 'status': 'APPROVED', 'descriptorTypes': ['a2aAgentCard']}]}
(record ids, names and timestamps are per-run values and are not part of the requirement; the HTTP 200 and the two-record OR'd page are.)

Harness failure: check_agent_registry_list_discoverable_filters_by_record_and_descriptor_type.py line 174 -> line 37: AssertionError: expected the call to be rejected, but it succeeded.

## Steps to Reproduce
1. Control plane: CreateRegistry with approvalConfiguration={"autoApprovalRules": ["APPROVE_ALL"]}; wait for status READY.
2. In that registry create three records and submit each for approval so all three reach APPROVED: recordType=AGENT with descriptors={"a2aAgentCard": {...}}, recordType=MCP with descriptors={"mcpServer": {...}}, recordType=CUSTOM with descriptors={"custom": {"data": "{}"}}.
3. Data plane: POST /registries/<registryId>/discoverable-records-list with body {"filters": [{"name": "recordType", "values": ["AGENT", "CUSTOM"]}]}.
4. Observe HTTP 200 and a registryRecords page holding both the AGENT and the CUSTOM record. AWS answers HTTP 400 ValidationException "Filter recordType must specify exactly one value."
5. Repeat with {"filters": [{"name": "descriptorType", "values": ["a2aAgentCard", "custom"]}]} for the same gap on the other filter dimension.
6. Single-value filters (recordType=["MCP"], descriptorType=["a2aAgentCard"]) and the unknown-value refusal (recordType=["NOTATYPE"] -> ValidationException "Invalid value for filter recordType: NOTATYPE") are correct and should stay correct after the fix.
