Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 638e48a3cd209138fdbb64c3d06c23e6412d3351

# Two `filters` entries naming the same single-valued dimension are accepted and answer an unconditionally empty page, the request the handler says it refuses

_Filed: 2026-12-28T03:10:20Z_
_Operation: ListDiscoverableRegistryRecords | Class: validation_

> _Note: this issue was identified against the code base at commit `638e48a3cd209138fdbb64c3d06c23e6412d3351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The list read declares `recordType` a single-valued dimension and refuses ONE filter that narrows it to more than one value — the handler's own comment says such a request asks for "records of several kinds at once, which this read refuses instead of answering". But the filter walk never checks that two separate `filters` entries name DIFFERENT dimensions, while `matches_filters` combines every entry conjunctively. So the very same request, spelled as two entries instead of one, is ACCEPTED: `filters:[{"name":"recordType","values":["MCP"]},{"name":"recordType","values":["AGENT"]}]` requires one record to satisfy `record_type == "MCP" && record_type == "AGENT"`, so the read answers 200 with an empty `registryRecords` and no `nextToken` whatever the registry holds — exactly the "empty page whatever the store holds" outcome the same module says is not expressible — while the equivalent single entry `{"name":"recordType","values":["MCP","AGENT"]}` is refused 400 `ValidationException` ("Filter recordType must specify exactly one value."). One of the two answers is wrong: the cardinality rule the crate states is enforced for one spelling of the request and silently bypassed for the other. (Duplicate `descriptorType` entries are not affected: that dimension is `AnySet` and a record carries a set, so intersecting two of them is meaningful.) The model permits the duplicate list — `RegistryRecordFilterList` carries only `@length(max:10)` and no `uniqueItems` — so this input reaches the handler.

## Evidence

The stated rule, in the handler that breaks it:

- `src/ops/list_discoverable_registry_records.rs:549-552` — "/// One value, because a record has exactly ONE value in this dimension: narrowing it to / a set of alternatives would ask for records of several kinds at once, which this read / refuses instead of answering." above `ExactlyOne,`
- `src/ops/list_discoverable_registry_records.rs:205-212` — the only place that rule is applied, and it looks at ONE entry at a time:
```
            if dimension.values_per_filter == FilterCardinality::ExactlyOne
                && filter.values.len() != 1
            {
                return Err(validation(&format!(
                    "Filter {} must specify exactly one value.",
                    filter.name
                )));
            }
```
  The surrounding `for filter in &filters` loop (lines 176-217) pushes each entry into `narrowed` without ever comparing one entry's dimension against another's.

The side that assumes the rule holds:

- `src/ops/list_discoverable_registry_records.rs:642-643` — "/// runs. Separate filters narrow separate dimensions and are conjunctive: a record is on the / page when every filter holds for it." — the premise "separate filters narrow separate dimensions" is nowhere enforced.
- `src/ops/list_discoverable_registry_records.rs:648-652` — `narrowed.iter().all(|(dimension, values)| values.iter().any(|value| (dimension.matches)(record, value)))`, so two `recordType` entries are AND-ed and `matches` (line 612: `record.record_type == value`) can hold for at most one of them.
- `src/ops/list_discoverable_registry_records.rs:578-581` — "/// dimension is filterable exactly because this table says both which values narrow it and / how to read a record in it, so a dimension admitted with no record reader — a filter / value accepted and then matching no record at all, an empty page whatever the store / holds — is not expressible." It is expressible, by this path.

Model side (the duplicate list is admissible input): `smithy_query(query="shape", shape="RegistryRecordFilterList")` → `{"type": "list", "length": {"max": 10}, "member": "RegistryRecordFilter"}` — no `uniqueItems`.

Test coverage: the conjunctive-filters table deliberately skips same-dimension pairs, so nothing pins this case — `tests/all/registry_read_refusals.rs:913-917`:
```
    for first in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        for second in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
            if first == second {
                continue;
            }
```
and `a_filter_of_a_single_valued_dimension_must_carry_exactly_one_value` (`tests/all/registry_read_refusals.rs:961`) varies only the value count INSIDE one entry (line 984: `json!({ "filters": [filter(filter_name, &entry)] })`).

## Steps to Reproduce

1. Seed the control plane with registry `abc123def456` holding APPROVED records of more than one `recordType` (as `tests/all/discovery_read_path.rs::seeded_router` does).
2. POST `/registries/abc123def456/discoverable-records-list` with body `{"filters":[{"name":"recordType","values":["MCP","AGENT"]}]}` — observe 400 `ValidationException` with `Filter recordType must specify exactly one value.` (the rule at src/ops/list_discoverable_registry_records.rs:205-212).
3. POST the same path with body `{"filters":[{"name":"recordType","values":["MCP"]},{"name":"recordType","values":["AGENT"]}]}` — the identical narrowing, spelled as two entries.
4. Observe 200 with `registryRecords: []` and no `nextToken`: the cardinality refusal is bypassed and the read answers an empty page whatever the registry holds, instead of either refusing the request or treating the two entries as the alternatives `matches_filters` documents.
