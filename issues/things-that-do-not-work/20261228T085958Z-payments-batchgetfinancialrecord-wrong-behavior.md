Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: 6f588b60210395ad461083d9e976f5c1b700c4c5

# A constraint broken inside a batch key is reported under the walk's synthetic `keys.<n>.member.<arm>` path, and one key per entry can push `fieldList` past its modelled maximum

_Filed: 2026-12-28T08:59:57Z_
_Operation: BatchGetFinancialRecord | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6f588b60210395ad461083d9e976f5c1b700c4c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate words its own `ValidationException` in front of every operation (`src/service/validation.rs`), and it states the rule it is wording: a `fieldList` entry's `name` must be "a path from the request root" that "a client can map back onto the request it sent", and the validating walk's own element spelling (`<member>.<1-based position>.member`) "names a member of the list SHAPE and no member of the request", which is exactly why a constraint an element broke is re-stated at the collection member. That collapse is implemented by `collected_element`, which recognises an element path through `service_common::validation::list_of_element` — and that helper only matches a path that ENDS in `.member`, i.e. a SCALAR element.

`BatchGetFinancialRecord`'s only input member, `keys`, is a list whose element is the `FinancialRecordKey` UNION, so the framework walks into the union and appends the arm's name after the element segment: a violation on a key's `identifier` is reported at `keys.1.member.identifier`. That path does not end in `.member`, `list_of_element` answers `None`, `collected_element` answers `None`, and `stated_field` falls through to `(violation.path.clone(), ...)` — so the refusal hands the caller a `ValidationExceptionField$name` of `keys.1.member.identifier`, a path containing a 1-based position and the synthetic segment `member`, neither of which is a member of the request body `{"keys":[{"identifier":...}]}`. That is precisely the outcome the module's own paragraph says the collapse exists to prevent, and it contradicts the modelled meaning of that member.

Second symptom of the same non-collapse: because every element keeps its own path, nothing merges the entries. `once_each` only drops entries that are IDENTICAL in both name and requirement, so a batch of 100 keys (the modelled maximum for `keys`) each carrying one identifier that breaks both its `@pattern` and its `@length` floor — e.g. `"AB-1"` — produces 200 distinct `fieldList` entries. `ValidationException$fieldList` is modelled `@length(min: 1, max: 100)`, so the service answers with a `ValidationException` that its own model declares impossible, and a message counting 200 members.

This is NOT the already-open BatchGetFinancialRecord issue (20261226T013937Z), which is about a WRONG-TYPED value inside `keys` escaping `unreadable_values::sentence` and being rendered by the framework's codec path with no `reason`. Here the value IS read, the gate's validation layer DOES answer, and the code (`ValidationException`), status (400) and `reason` (`FIELD_VALIDATION_FAILED`) are all correct — only the computed `fieldList` content is wrong. Fixing one leaves the other.

## Evidence

The rule this crate states for the member it is filling — services/service-com-amazonaws-payments-awspayments/src/service/validation.rs:25-33:
```
//! `ValidationExceptionField$name` is "the name of the request member that failed validation.
//! For a member nested inside another member, the name is a path from the request root, with the
//! segments separated by periods" — a path a client can map back onto the request it sent.
//! The validating walk steps into a COLLECTION's element by position
//! (`<member>.<1-based position>.member`), which names a member of the list SHAPE and no
//! member of the request, so a constraint an element broke is stated at the collection member
//! that holds it, with the element shape's whole declared requirement set nested in the one
//! sentence the tree writes for that
//! ([`::service_common::validation_message::element_set_requirement`]).
```

The code under it, which only collapses an element path it RECOGNISES — validation.rs:170-200:
```
fn stated_field(violation: &Violation, input: &'static Schema) -> (String, String) {
    match collected_element(&violation.path, input) {
        Some((collection, declared)) => { ... }
        None => (
            violation.path.clone(),
            stated_requirement(violation.kind.clone()),
        ),
    }
}
...
fn collected_element<'p>(
    path: &'p str,
    input: &'static Schema,
) -> Option<(&'p str, Vec<ViolationKind>)> {
    let collection = list_of_element(path)?;
```

What `list_of_element` recognises — services/common/src/validation.rs:3605-3621:
```
/// The list path a leaf is a SCALAR ELEMENT of, if it is one.
...
pub fn list_of_element(leaf_path: &str) -> Option<&str> {
    let head = leaf_path.strip_suffix(".member")?;
```
(`keys.1.member.identifier` does not end in `.member`, so this is `None`.)

What the walk actually spells for a structure/union element of a list — vendor/smithy-schema-server/src/constraints.rs:33-35:
```
//! The walk maintains a path stack producing the dotted path style AWS uses in
//! `ValidationException` messages. Member names are lowerCamel; list elements
//! contribute a `<1-based-index>.member` segment (`keySchema.1.member.keyType`);
```
and constraints.rs:1016-1019, which routes a union/struct element through `write_struct`: "a list element (struct's own SCHEMA, no member name → element frame supplies `<n>.member`)"; its own tests pin the spelling — constraints.rs:1967 `assert_eq!(violations[0].path, "keySchema.2.member.keyType");` and constraints.rs:2579 `assert_eq!(violations[0].path, "items.1.member.tags");`.

The model this contradicts — `smithy_query(query="shape", shape="ValidationExceptionField")`, member `name`: "The name of the request member that failed validation. For a member nested inside another member, the name is a path from the request root, with the segments separated by periods."

The bound the second symptom breaks — `smithy_query(query="shape", shape="ValidationException")`: `"fieldList": {"target": "ValidationExceptionFieldList", "length": {"min": 1, "max": 100}, "type": "list"}`, against `smithy_query(query="operation", operation="BatchGetFinancialRecord")`: `"keys": {"target": "FinancialRecordKeyList", "required": true, "length": {"min": 1, "max": 100}}`, whose element is the `FinancialRecordKey` union with `identifier` (`@length 17..23`, `@pattern ^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$`).

Why the collapse works for this service's OTHER lists but not for `keys`: `types` / `settlementStatuses` hold ENUM scalars, so their violation paths end in `.member` and are collapsed — pinned by tests/all/validation_field_list.rs:275-312 (`("types", RECORD_TYPE_SET)`). No list of structures is covered.

Test coverage: nothing pins a constraint broken INSIDE a key. tests/all/validation_field_list.rs:462-464 builds only valid keys —
```
fn a_key(position: usize) -> Value {
    json!({ "identifier": format!("US-2026-0000-{position:04}") })
}
```
— and validation_field_list.rs:381-384 notes of the union-arity rows "Every value here is within its own member's modelled constraints, so the arity is the only thing left to refuse." tests/all/financial_records.rs:580-688 sends only pattern-valid identifiers to the batch.

## Steps to Reproduce

1. POST an awsJson1_0 request with `X-Amz-Target: AWSPayments.BatchGetFinancialRecord` and body `{"keys":[{"identifier":"AB-1"}]}` (one key whose identifier breaks both the `@pattern` and the `@length` floor of `FinancialRecordIdentifier`).
2. Observe the 400 `ValidationException`: `reason` is `FIELD_VALIDATION_FAILED` and `fieldList` entries are named `keys.1.member.identifier` — a name containing a 1-based position and the segment `member`, neither of which appears in the body sent, although `smithy_query(query="shape", shape="ValidationExceptionField")` says `name` is "a path from the request root".
3. Compare with the equivalent SCALAR-element case the crate does collapse: `ListFinancialRecords` with `{"types":["RECEIPT"]}` is refused with `fieldList` naming `types` (tests/all/validation_field_list.rs:275-312), because `keys.1.member` would end in `.member` while `keys.1.member.identifier` does not (services/common/src/validation.rs:3616-3621).
4. Read src/service/validation.rs:170-200: with `collected_element` answering `None`, `stated_field` keeps `violation.path` verbatim as the entry's name.
5. Now POST 100 keys, each `{"identifier":"AB-1"}` (the modelled maximum for `keys`). Each key yields two violations at a distinct path, `once_each` (validation.rs:147-155) drops only entries identical in BOTH name and requirement, so the answer carries 200 `fieldList` entries and the message `200 validation error(s) detected` — although `ValidationException$fieldList` is modelled `@length(min: 1, max: 100)`.
