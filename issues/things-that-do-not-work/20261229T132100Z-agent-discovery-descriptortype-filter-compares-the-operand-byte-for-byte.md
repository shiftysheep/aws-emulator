Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: agent-discovery.each-filter-field-selects-records-carrying-its-value
Issue-Shape-Id: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Key: agent-discovery.each-filter-field-selects-records-carrying-its-value|run#18|AssertionError|assert got, f"{label} on a value a record carries returned no records"
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Trace-Services: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: c59fcf127803febb0ce18d076ffbe13bc2302fe7

# descriptorType filter compares the operand byte-for-byte against the raw descriptor slot key, so the documented descriptor-type spelling selects no records

> _Note: this issue was identified against the code base at commit `c59fcf127803febb0ce18d076ffbe13bc2302fe7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchPublicRecords

## Description
Cause 1 of 1: a `descriptorType` condition on SearchPublicRecords never matches a record that publishes that descriptor type, because the comparison is byte-for-byte against the `DescriptorMap` key as published instead of going through the spelling the filter field takes.

Failing check: agent-discovery.each-filter-field-selects-records-carrying-its-value

AWS: `SearchPublicRecordsRequest$filters` is documented (smithy_query doc, shape=SearchPublicRecordsRequest, member=filters) as "in the grammar of Agent Registry's SearchDiscoverableRegistryRecords `filters` ... Fields are `identifier`, `domain`, `recordType`, `descriptorType`, `provenance` and `recordVersion`". The model says nothing further about how a `descriptorType` operand is spelled, so for the spelling this is recorded behavior only: a `descriptorType` condition names a descriptor type in its upper snake-case form and selects every record whose `descriptors` map carries the corresponding slot — the slot `mcpServer` is named by `MCP_SERVER`, `a2aAgentCard` by `A2A_AGENT_CARD`, `agentSkillsDefinition` by `AGENT_SKILLS_DEFINITION`. The recording shows such a search answering HTTP 200 with the records that carry the slot, i.e. a non-empty `records` list whenever the unfiltered search returned a record carrying that descriptor, and never a record that does not carry it.

Emulator: the handler's `field_values` maps a record's descriptor slot keys to `Held::Exact(slot)`, and `Held::Exact::named_by` is plain `value == operand`. So the operand is compared character-for-character against the published camelCase map key. A `{"descriptorType": {"$eq": "MCP_SERVER"}}` search (or any other descriptor-type spelling) is accepted — the grammar validation passes, the field is one of the six — and answers HTTP 200 with `records: []` and no `nextToken`. Only an operand that reproduces the stored slot key exactly (`mcpServer`) selects anything. The same handler already does the right thing for the other field whose operand spelling differs from the stored value: `provenance` goes through `canonical_relation`, which accepts either documented spelling in any case via `Held::Relation`. `descriptorType` was given `Held::Exact` instead.

Why: a client narrowing the public directory by descriptor type — "every record that publishes an MCP server descriptor" — gets an empty result set rather than a refusal. There is no error to react to and no partial result to inspect: the search looks like a directory with nothing of that descriptor type in it, so the caller concludes no such agent exists and stops. `$ne` on the same field inverts the same mistake and returns the WHOLE index, so a client excluding a descriptor type gets the records it asked to exclude. The spelling that does work is an internal map key a caller has no documented reason to use.

Fix: the filter value-comparison layer of the SearchPublicRecords handler (services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs) — `descriptorType` needs a comparison that matches a descriptor slot key through the descriptor-type spelling a filter operand uses, the way `Held::Relation`/`canonical_relation` already handles `provenance`, rather than `Held::Exact`. It is one seam: `field_values`' `FIELD_DESCRIPTOR_TYPE` arm and the `Held` variant it produces; `$eq`, `$ne`, `$in` and the crate's filter tests all flow through it.

Traces: agent-discovery.each-filter-field-selects-records-carrying-its-value (the check asserts each documented filter field, given a value a record in the unfiltered read carries, returns at least that record; it fails on the descriptorType probe).

## Evidence
Expected (AWS, from the recording the check replays): a search with `filters` = {"descriptorType": {"$eq": "<SLOT IN UPPER SNAKE CASE>"}} and `maxResults` 100, where some record of the unfiltered search publishes that descriptor slot, answers HTTP 200 and `records` contains every record whose `descriptors` map carries that slot — at minimum the record the operand was derived from.

Actual (emulator): HTTP 200 with `records: []`, no `nextToken`. The check fails with:

  File "check_agent_discovery_each_filter_field_selects_records_carrying_its_value.py", line 98, in run
    assert got, f"{label} on a value a record carries returned no records"
  AssertionError: descriptorType $eq on a value a record carries returned no records

The check derives the operand with `_slot_type()`, documented in the check as "A descriptor slot name as the descriptorType filter spells it (mcpServer -> MCP_SERVER)", from a slot a record of the unfiltered read actually publishes, and its `holds` predicate for that probe is `slot in (r.get("descriptors") or {})` — so AWS is recorded as matching the upper-snake-case operand to the camelCase slot key.

Code, services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs (line numbers at commit cloned for this run; the code may have drifted):

~757-762, the values a `descriptorType` condition is compared against:
```
        FIELD_DESCRIPTOR_TYPE => record
            .descriptors
            .iter()
            .flatten()
            .map(|(slot, _)| Held::Exact(slot.clone()))
            .collect(),
```

~682-689, what `Held::Exact` means — byte-for-byte equality:
```
    fn named_by(&self, operand: &str) -> bool {
        match self {
            Held::Exact(value) => value == operand,
            Held::Domain(value) => value.eq_ignore_ascii_case(operand),
            Held::Relation(value) => canonical_relation(operand)
                .is_some_and(|relation| value.eq_ignore_ascii_case(relation)),
```
and ~656-660, which explicitly lumps the descriptor slot key in with the exactly-compared values: "Compared as the record carries it: a record type, a descriptor slot key, a version string, a provenance source and a URI identifier are all matched exactly".

The contrast with the field that IS mapped through its filter spelling, ~720-727:
```
fn canonical_relation(operand: &str) -> Option<&'static str> {
    PROVENANCE_RELATIONS
        .iter()
        .find(|(relation, alternative)| {
            operand.eq_ignore_ascii_case(relation) || operand.eq_ignore_ascii_case(alternative)
        })
        .map(|(relation, _)| *relation)
}
```

The slot keys the standing index publishes are camelCase — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/state/public_index.rs:225 `key: "a2aAgentCard"`, :241 `key: "mcpServer"`, :263 `key: "agentSkillsDefinition"` — so NO record in the index is selected by any descriptor-type-spelled operand.

Nothing in the crate pins the current behaviour as intended: services/service-com-amazonaws-agentdiscovery-belfryglobaldp/tests/all/filter_value_comparison.rs covers `provenance`, `domain`, `identifier` and `recordType` spellings and has no `descriptorType` case at all.

Not covered by any open issue: the three open agent-discovery issues concern the ValidationException `errorCode` member, domain-identifier case folding in `insert_record`, and `nextToken` operand digesting — none touches how a `descriptorType` operand is compared.

## Steps to Reproduce
1. Boot the emulator and point an `agent-discovery` client at it (region us-east-1).
2. POST /records/search with `{"maxResults": 100}` and pick any record whose `descriptors` map is non-empty — e.g. the record whose `descriptors` carries the slot `mcpServer`.
3. POST /records/search with `{"maxResults": 100, "filters": {"descriptorType": {"$eq": "MCP_SERVER"}}}` (the slot key in the upper snake-case spelling the descriptorType filter takes).
   Expected: HTTP 200 and `records` containing the record(s) from step 2 that publish the `mcpServer` slot.
   Actual: HTTP 200 with `records: []` and no `nextToken`.
4. Repeat with `{"descriptorType": {"$eq": "mcpServer"}}` — the raw map key: that returns the record, showing the comparison is byte-for-byte against the stored slot key.
5. Repeat with `{"descriptorType": {"$ne": "MCP_SERVER"}}`: the whole index is returned, including the records that do publish that descriptor type.
