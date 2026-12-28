Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 7fa70f9f354e2c0398f67faf2e9a75ae85cd7ed7

# Expected.N conditions are the one indexed group this crate reads with neither the text bound nor the group-count guard its three sibling readers apply

_Filed: 2026-12-15T01:32:45Z_
_Operation: ListExports | Class: validation_

> _Note: this issue was identified against the code base at commit `7fa70f9f354e2c0398f67faf2e9a75ae85cd7ed7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Filed under `ListExports` because the defect is in this service crate's SECOND surface — the Amazon SimpleDB 2009-04-15 query API the same `sdb` service serves beside the modelled `/v2/*` operations (`src/service.rs:172-177` routes it through `override_operation`), whose actions are not modelled operations, so there is no operation of this service that names it exactly; the (GetExport, validation) and (StartDomainExport, validation) pairs are already occupied by open issues on other paths of this same crate. The fix is confined to `src/service/sdb_query_api/items.rs::submitted_conditions`, the conditional-write reader of that surface, which writes the very items `StartDomainExport` serializes and whose records `ListExports` enumerates.

That surface has exactly four readers of an INDEXED parameter group, and three of them apply both of the crate's own guards:

* `submitted_writes` (PutAttributes) — refuses more than `MAX_SUBMITTED_ATTRIBUTES` groups, and reads each `Attribute.N.Name`/`Attribute.N.Value` through `items::member`, which runs `within_text_bound`;
* `submitted_targets` (DeleteAttributes) — same count guard, same `within_text_bound` on the name (via `member`) and explicitly on `Attribute.N.Value`;
* `get_attributes` — refuses more than `MAX_SUBMITTED_ATTRIBUTES` requested `AttributeName.N`.

`submitted_conditions` — reached from BOTH `put_attributes` and `delete_attributes` in the same file — applies NEITHER. It pulls `Expected.N.Name` and `Expected.N.Value` straight out of the form and never passes either through `within_text_bound`, although that helper's own doc says it refuses a value "longer than the bytes this API admits for an item name, an attribute name or an attribute value" — and `Expected.N.Name` IS an attribute name and `Expected.N.Value` IS an attribute value. It also never bounds how many `Expected.N` groups a call may carry, where all three siblings bound their group.

The consequence is two different rules for one request: `PutAttributes` with `Attribute.0.Name` of 1025 bytes is refused 400 `InvalidParameterValue`, while the same 1025-byte text in the same call's `Expected.0.Name` is accepted and answered 404 `AttributeDoesNotExist` (an attribute of that length can never be stored, so the condition can only fail), and a 1025-byte `Expected.0.Value` is answered 409 `ConditionalCheckFailed` instead of the 400 the bound states. No comment, test or doc in the crate states a reason for excluding the `Expected` group from the bound the helper's own doc says covers an attribute name and an attribute value.

This is a check the crate already has and this one path does not call — not new behaviour: the fix is to pass each condition's name and value through the existing `within_text_bound` with the parameter name the request sent (`Expected.<N>.Name` / `Expected.<N>.Value`), exactly as `items::member` does for `Attribute.<N>.Name`, and to refuse a call carrying more than `MAX_SUBMITTED_ATTRIBUTES` conditions with the refusal its siblings already use.

## Evidence

The unguarded reader — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/items.rs:256-281 (no `within_text_bound`, no count guard):
```
fn submitted_conditions(parameters: &QueryParameters) -> Result<Vec<Condition>, QueryApiError> {
    let groups = parameters.indexed_members(EXPECTED_GROUP);
    let mut conditions = Vec::with_capacity(groups.len());
    for (index, group) in groups {
        let name = group
            .get(NAME_MEMBER)
            .copied()
            .ok_or_else(|| envelope::missing_parameter(&format!(
                "{EXPECTED_GROUP}.{index}.{NAME_MEMBER}"
            )))?;
        let value = group.get(VALUE_MEMBER).copied();
```

The sibling reader in the SAME file that bounds the text — items.rs:226-238:
```
fn member<'g>(
    group: &::std::collections::BTreeMap<&str, &'g str>,
    index: u32,
    member: &str,
) -> Result<&'g str, QueryApiError> {
    let parameter = format!("{ATTRIBUTE_GROUP}.{index}.{member}");
    let value = group
        .get(member)
        .copied()
        .ok_or_else(|| envelope::missing_parameter(&parameter))?;
    within_text_bound(&parameter, value)?;
```

The helper's own statement of what it covers — src/service/sdb_query_api.rs:330-336:
```
/// Refuse `value` for `parameter` when it is longer than the bytes this API admits for an
/// item name, an attribute name or an attribute value.
///
/// Amazon SimpleDB documents 1024 bytes for each of the three, and states the refusal
/// against the maximum the value exceeded.
pub fn within_text_bound(parameter: &str, value: &str) -> Result<(), QueryApiError> {
```

The three sibling group-count guards the `Expected` group has no counterpart of — items.rs:176-178, items.rs:199-201, items.rs:104-106:
```
    if groups.len() > MAX_SUBMITTED_ATTRIBUTES {
        return Err(envelope::number_submitted_attributes_exceeded());
    }
```
```
    let groups = parameters.indexed_members(ATTRIBUTE_GROUP);
    if groups.len() > MAX_SUBMITTED_ATTRIBUTES {
        return Err(envelope::number_submitted_attributes_exceeded());
```
```
        let requested: Vec<&str> = parameters.indexed_values(ATTRIBUTE_NAME_GROUP);
        if requested.len() > MAX_SUBMITTED_ATTRIBUTES {
            return Err(envelope::too_many_requested_attributes());
```

Test coverage: tests/all/simpledb_query_api.rs exercises the `Expected` group only for its SHAPE rules (lines 845-918: `Expected.0.Name`/`Value`, `ExistsAndExpectedValue`, `IncompleteExpectedExpression`) and pins the 1024-byte bound only for `ItemName` (lines 1135-1141) and `DomainName` (lines 1026-1031) — `MAX_TEXT_BYTES + 1` is never sent as `Expected.N.Name` or `Expected.N.Value`, and no test or comment states a reason for leaving that group unbounded.

## Steps to Reproduce

1. Boot the emulator and create a domain on the 2009-04-15 wire this service also serves: POST "/" with Action=CreateDomain&DomainName=held&Version=2009-04-15.
2. Store a value: POST "/" with Action=PutAttributes&DomainName=held&ItemName=item-1&Attribute.0.Name=colour&Attribute.0.Value=blue.
3. Send a conditional write whose condition name is 1025 bytes: POST "/" with Action=PutAttributes&DomainName=held&ItemName=item-1&Attribute.0.Name=colour&Attribute.0.Value=red&Expected.0.Name=<1025 'a' characters>&Expected.0.Value=blue. Observe 404 AttributeDoesNotExist instead of the 400 InvalidParameterValue "Value (...) for parameter Expected.0.Name is invalid. Value exceeds maximum length of 1024." that src/service/sdb_query_api.rs:330-347 states for an attribute name past the bound.
4. Send the same call with a 1025-byte Expected.0.Value instead: observe 409 ConditionalCheckFailed rather than the 400 InvalidParameterValue the same helper states for an attribute value past the bound.
5. Compare the identical text in the sibling parameter of the same call: POST "/" with Action=PutAttributes&DomainName=held&ItemName=item-1&Attribute.0.Name=<1025 'a' characters>&Attribute.0.Value=v — refused 400 InvalidParameterValue by items.rs:236.
6. Send 300 conditions (Expected.0..Expected.299, each with Name and Value) on one PutAttributes: observe the call evaluated, where the same call carrying 300 Attribute.N groups is refused 409 NumberSubmittedAttributesExceeded by items.rs:176-178.
