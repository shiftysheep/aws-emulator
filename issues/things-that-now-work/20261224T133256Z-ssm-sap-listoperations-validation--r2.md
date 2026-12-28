Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 8834c10385009babfdf135f888b9d6460a8b6c5d

# The shared filter-validation census in state.rs names three of the four name catalogues this crate's listings pass, omitting ListOperations' own

_Filed: 2026-12-24T13:32:56Z_
_Operation: ListOperations | Class: validation_

> _Note: this issue was identified against the code base at commit `8834c10385009babfdf135f888b9d6460a8b6c5d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`validate_filters` is the one place this crate decides whether a `Filter` is usable, and its doc states, as a closed census, which per-listing `Filter$Name` catalogue a listing hands it: "A listing passes its own name catalogue ([`FILTER_NAMES`], [`CONFIGURATION_CHECK_FILTER_NAMES`], [`OPERATION_EVENT_FILTER_NAMES`])". Three catalogues are named; the crate has FOUR, and `ListOperations` passes the fourth (`OPERATION_FILTER_NAMES`) into that very function. The crate's own sibling census, in `tests/all/filter_validation.rs`, contradicts the doc: its module header says the rows span "all four filtered listings (`ListApplications`, `ListConfigurationCheckOperations`, `ListOperationEvents`, `ListOperations`)" and `FilteredListing::refused_names` iterates all four catalogues, `OPERATION_FILTER_NAMES` included.

The same omission is repeated one function below: `filter_matches_attribute`'s doc — "This is the comparison every filtered listing of this service shares — see [`filter_matches`] for `ListApplications` and [`StoredConfigurationCheckOperation::filter_attribute`] for the configuration check listing" — names two of the four `filter_attribute` implementations the shared comparison is driven by, leaving out `StoredOperation::filter_attribute` (ListOperations) and `OperationEventRecord::filter_attribute` (ListOperationEvents).

And the three bound constants the shared `filters_within_bounds` enforces for all four listings are each still documented as belonging to one of them only: "The longest `Filter$Value` a `ListApplications` request may carry", "The longest `Filter$Name` a `ListApplications` request may carry", "How many filters one `ListApplications` request may carry".

This is the census-staleness class this crate has repeatedly treated as a defect (the `registered_application` census, the `@pattern` census in service.rs, the MAX_ELEMENT_DEPTH list census). It matters here because the census is the only statement of which listings the shared rule governs: a reader extending `validate_filters` — adding a name-catalogue check, a per-listing operator wording, or a new bound — is told there are three callers to keep in step when there are four, so a change made against the stated census silently leaves `ListOperations` out.

This is a DIFFERENT gap from the already-fixed "ListOperations refuses a `StatusMessage` filter name its sibling listing admits" (20261212T223306Z): that one was about the CONTENT of `OPERATION_FILTER_NAMES` (which now correctly holds all seven string members of `Operation`); this one is about the shared helper's doc census not knowing that catalogue exists at all.

## Evidence

The incomplete census, in the one place the shared rule lives — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4699-4711:

```
/// Refuse a `Filters` member this listing cannot apply, whatever is being listed.
///
/// This is the validation every filtered listing of this service shares, so one rule
/// decides what makes a `Filter` usable: the bounds the model declares
/// ([`filters_within_bounds`]) first, then, for each filter in the order the request
/// carries them, an operator the listing offers (`operators`) and a `Name` in
/// `allowed_names` — the attributes that listing reports, which are what
/// [`filter_matches_attribute`] can then compare. A listing passes its own name
/// catalogue ([`FILTER_NAMES`], [`CONFIGURATION_CHECK_FILTER_NAMES`],
/// [`OPERATION_EVENT_FILTER_NAMES`]) and lifts the refusal into its own modelled
/// `ValidationException`. ...
pub fn validate_filters(
```

The fourth catalogue the census omits, declared in the same file — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4557-4574:

```
/// The `Name` values a `ListOperations` filter may carry: the string-valued members the
/// model gives `Operation`, which is the shape that listing returns ...
pub const OPERATION_FILTER_NAMES: &[&str] = &[
    "Id",
    "Type",
    "Status",
    "StatusMessage",
    "ResourceType",
    "ResourceId",
    "ResourceArn",
];
```

The handler that hands it to `validate_filters` — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_operations.rs:171-176:

```
        crate::state::validate_filters(
            &filters,
            crate::state::FilterOperators::Modelled,
            crate::state::OPERATION_FILTER_NAMES,
        )
        .map_err(ListOperationsErrorModeled::ValidationException)?;
```

The crate's own sibling census, which says FOUR — services/service-com-amazonaws-ssmsap-ssmsap/tests/all/filter_validation.rs:18-21:

```
//! The rows span what the rule generalises over: all four filtered listings
//! (`ListApplications`, `ListConfigurationCheckOperations`, `ListOperationEvents`,
//! `ListOperations`), every
//! filter name each one filters by crossed with every operator it offers, ...
```

and services/service-com-amazonaws-ssmsap-ssmsap/tests/all/filter_validation.rs:124-129:

```
        for catalogue in [
            FILTER_NAMES,
            CONFIGURATION_CHECK_FILTER_NAMES,
            OPERATION_EVENT_FILTER_NAMES,
            OPERATION_FILTER_NAMES,
        ] {
```

The same omission repeated on the shared comparison — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4745-4753:

```
/// This is the comparison every filtered listing of this service shares — see
/// [`filter_matches`] for `ListApplications` and
/// [`StoredConfigurationCheckOperation::filter_attribute`] for the configuration check
/// listing — so one rule decides what a `FilterOperator` means whatever is being listed.
pub fn filter_matches_attribute(actual: Option<&str>, filter: &Filter) -> bool {
```

while the two implementations it leaves out exist in the same crate: services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:1941 (`impl StoredOperation ... pub fn filter_attribute`) and services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2042 (`impl OperationEventRecord ... pub fn filter_attribute`), both reached only through `filter_matches_attribute` from `ops/list_operations.rs:220` and `ops/list_operation_events.rs:212`.

The shared bounds still attributed to one listing — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4598-4613:

```
/// The longest `Filter$Value` a `ListApplications` request may carry.
...
pub const FILTER_VALUE_MAX_LENGTH: usize = 64;

/// The longest `Filter$Name` a `ListApplications` request may carry: the model gives
/// `FilterName` `@length(min: 1, max: 32)`.
pub const FILTER_NAME_MAX_LENGTH: usize = 32;

/// How many filters one `ListApplications` request may carry: the model gives
/// `FilterList` `@length(min: 1, max: 10)`.
pub const MAX_FILTERS: usize = 10;
```

although `filters_within_bounds` (state.rs:4638) is the first step of `validate_filters` and therefore runs for all four listings, including `ListOperations` (ops/list_operations.rs:171) and `ListOperationEvents` (ops/list_operation_events.rs:186).

Test coverage: `tests/all/filter_validation.rs` and `tests/all/filter_length_bounds.rs` drive the shared rule over all four listings off these constants; `tests/all/list_operations_filter_members.rs` and `tests/all/configuration_check_filter_members.rs` pin the per-listing name sets. None of them asserts anything about the doc census, so nothing pins the stale wording.

## Steps to Reproduce

1. Open services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs and read the doc comment on `validate_filters` (lines 4699-4711): it enumerates the per-listing name catalogues as `FILTER_NAMES`, `CONFIGURATION_CHECK_FILTER_NAMES` and `OPERATION_EVENT_FILTER_NAMES`.
2. Grep the crate for callers of `validate_filters`: `ops/list_applications.rs:161`, `ops/list_configuration_check_operations.rs:194`, `ops/list_operation_events.rs:186` and `ops/list_operations.rs:171` — four callers, the last passing `OPERATION_FILTER_NAMES`, which the census does not name.
3. Read tests/all/filter_validation.rs:18-21 and :124-129: the crate's own test census says "all four filtered listings" and iterates all four catalogues including `OPERATION_FILTER_NAMES`, contradicting the doc census in state.rs.
4. Read the doc on `filter_matches_attribute` (state.rs:4745-4752): it names two of the four `filter_attribute` implementations it is driven by, omitting `StoredOperation::filter_attribute` (state.rs:1941) and `OperationEventRecord::filter_attribute` (state.rs:2042).
5. Read the docs on `FILTER_VALUE_MAX_LENGTH`, `FILTER_NAME_MAX_LENGTH` and `MAX_FILTERS` (state.rs:4598-4613): each describes the bound as one on "a `ListApplications` request", though `filters_within_bounds` enforces all three for every filtered listing of this service.
