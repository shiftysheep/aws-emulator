Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: fcec240ec4f592e51daa07e61d2539d4f2075c64

# A `filters` entry carrying more than one value is refused with 400, although the model admits 1..10 values per filter

_Filed: 2026-12-15T11:04:01Z_
_Operation: ListDiscoverableRegistryRecords | Class: validation_

> _Note: this issue was identified against the code base at commit `fcec240ec4f592e51daa07e61d2539d4f2075c64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListDiscoverableRegistryRecords` refuses every `filters` entry whose `values` list carries anything other than exactly one element, with a 400 `ValidationException` ("Filter <name> must specify exactly one value."). The model declares `RegistryRecordFilter$values` as `DiscoverableFilterValues`, a list with `@length{min:1,max:10}`, and documents it as "The values to match for the attribute" — plural — while the element shape `FilterValue` is documented as "A single filter value", i.e. the LIST is the set of values and each element is one of them. So a request such as `filters: [{"name": "recordType", "values": ["MCP", "AGENT"]}]` satisfies every modelled constraint and passes the framework's constraint walk, and the handler then turns it into a client error instead of a page.

The refusal also masks the fact that multi-value matching is not expressible at all in the evaluation path: each admitted value is pushed as its own `(dimension, value)` pair into `narrowed`, and `matches_filters` requires EVERY pair to hold (`narrowed.iter().all(...)`). Two values for one dimension are therefore combined as a conjunction, which no record can satisfy (a record's `recordType` cannot be both `MCP` and `AGENT`), rather than as the disjunction "the values to match for the attribute" describes.

Note the contrast with the rest of this crate: every other deliberate departure from the model here cites a recording (e.g. `src/state/authorization.rs:111-115`, "RECORDED AWS behaviour for this read…"). The one-value rule cites nothing — its justification is a restatement of itself.

## Evidence

Model (`smithy_query(query="shape", shape="RegistryRecordFilter")`):
  "values": {"target": "DiscoverableFilterValues", "required": true, "length": {"min": 1, "max": 10}, "type": "list", "doc": "<p> The values to match for the attribute.</p>"}
and `smithy_query(query="shape", shape="FilterValue")`:
  "doc": "<p>A single filter value. Constrained by length only; the accepted set of values is filter-specific and validated server-side so enum-style values such as READY or AWS_IAM are accepted.</p>"

Handler, services/service-com-amazonaws-agentregistry-agentregistry/src/ops/list_discoverable_registry_records.rs:190-195:
```
            if filter.values.len() != VALUES_PER_FILTER {
                return Err(validation(&format!(
                    "Filter {} must specify exactly one value.",
                    filter.name
                )));
            }
```
with `VALUES_PER_FILTER` at list_discoverable_registry_records.rs:321-326, whose own doc concedes the model admits more:
```
/// How many values ONE filter narrows its dimension to.
///
/// `DiscoverableFilterValues` is modelled `@length{min:1,max:10}`, so the shape alone
/// admits a list; the service narrows a dimension to a single value per filter and
/// refuses a list of any other length.
const VALUES_PER_FILTER: usize = 1;
```

The evaluation path can express only a conjunction, list_discoverable_registry_records.rs:196-204 and :449-453:
```
                narrowed.push((dimension, value.as_str()));
```
```
fn matches_filters(record: &RegistryRecord, narrowed: &[(&FilterDimension, &str)]) -> bool {
    narrowed
        .iter()
        .all(|(dimension, value)| (dimension.matches)(record, value))
}
```

Test coverage that pins the refusal (and states the rule as a bare assertion, acknowledging the model admits the lengths it refuses): tests/all/registry_read_refusals.rs:733-758, `a_filter_carrying_any_number_of_values_but_one_is_refused` — "A filter narrows its dimension to ONE value, so a `values` list of any other length the modelled list admits is refused"; and tests/all/owner_store_is_the_discovery_surface.rs:1010-1046. No test in the crate exercises a two-value filter being APPLIED.

## Steps to Reproduce

1. Seed a registry holding one discoverable (`APPROVED`) record of `recordType` `MCP` and one of `recordType` `AGENT` (as `tests/all/discovery_read_path.rs` does for `REGISTRY = "abc123def456"`).
2. POST /registries/abc123def456/discoverable-records-list with body {"filters": [{"name": "recordType", "values": ["MCP", "AGENT"]}]}.
3. Expected per the model (`values` is a list of 1..10 "values to match for the attribute", each element "A single filter value"): HTTP 200 with both records.
4. Actual: HTTP 400 ValidationException, message "Filter recordType must specify exactly one value." (list_discoverable_registry_records.rs:190-195).
5. Remove the length check and re-run: the request now returns an EMPTY page, because `matches_filters` (list_discoverable_registry_records.rs:449-453) ANDs the two values — showing that matching more than one value per dimension is not implemented, only refused.
