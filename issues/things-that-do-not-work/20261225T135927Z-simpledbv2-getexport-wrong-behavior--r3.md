Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 0bd89b1d2b1750b10bcd4bc271b2e302ea16e86d

# GetExport answers a hardcoded itemsCount of 100 for every completed export instead of the export's own item total

_Filed: 2026-12-25T13:59:27Z_
_Operation: GetExport | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0bd89b1d2b1750b10bcd4bc271b2e302ea16e86d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents `GetExportResponse$itemsCount` as "Total number of exported items." For a SUCCEEDED export, `GetExport` does not compute that total from the persisted state at all: it answers the compile-time constant `REPORTED_ITEMS_COUNT = 100`, the same value for an export of a domain holding no items, one item or seven. The number is a canned response member, not a value derived from the record or the domain that was exported — a GetExport of an export of an empty domain reports `itemsCount: 100` for an export whose own data object carries an empty array.

The crate already computes the correct value in two places of its own: the export run writes the real tally into the manifest summary (`"itemsCount": item_count`, counted from the very same `Domain` the start serialized under the store lock), and `Domain::item_count()` is documented in this crate as "the count of items an export of this domain covers". So one path of this crate computes the export's item total from state while the response member that the model says carries that total is answered from a constant.

The handler's own doc-comment admits the member is the one value not taken from the record ("The one member whose value is not a stored one"). The justification offered beside the constant — that "the number this service publishes on the wire is the SAME for an export of a domain of any size" — is contradicted by the model sentence quoted above, and no model text in this service states a fixed number for the member.

## Evidence

Model contract (smithy_query query="shape" shape="GetExportResponse"):
```
"itemsCount": {"target": "ItemsCount", "range": {"min": 0}, "type": "long", "doc": "Total number of exported items."}
```

What the handler answers — services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/get_export.rs:224-229:
```
            // The one member whose value is not a stored one: the service publishes the
            // same `itemsCount` for a completed export whatever the exported domain held,
            ...
            items_count: export.reported_items_count(),
```
The canned value — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:189 and :298-299:
```
pub const REPORTED_ITEMS_COUNT: i64 = 100;
...
    pub fn reported_items_count(&self) -> Option<i64> {
        (self.export_status == STATUS_SUCCEEDED).then_some(REPORTED_ITEMS_COUNT)
    }
```
The same crate DOES compute the real total, from the same state, for the manifest summary — src/state/domain_export_run.rs:265 and :292-300:
```
    let item_count = items.len();
...
    let summary = ::serde_json::json!({
        ...
        "itemsCount": item_count,
    });
```
and the helper that computes it is documented as exactly this number — src/state/simpledb_domains.rs:138-142:
```
    /// How many items this domain holds — the `ItemCount` of its metadata, and the count
    /// of items an export of this domain covers.
    pub fn item_count(&self) -> usize {
```
Test coverage: tests/all/export_items_count.rs:92-171 asserts the constant across six domain sizes (`assert_eq!(actual, Some(PUBLISHED_ITEMS_COUNT) ...)`), and tests/all/domain_export_lifecycle.rs:42 hardcodes `PUBLISHED_ITEMS_COUNT: i64 = 100`; the stated reason there ("the same for an export of a domain of any size") is the claim the modelled sentence "Total number of exported items" contradicts, and the correct per-export total is already available from `Domain::item_count()` / the manifest computation above.

## Steps to Reproduce

1. Start an emulator with a declared SimpleDB domain (SIMPLEDB_EXISTING_DOMAINS) and write exactly two items into it over the 2009-04-15 PutAttributes wire this endpoint serves.
2. Call StartDomainExport with that domainName and a valid s3Bucket; note the returned exportArn.
3. Poll GetExport until exportStatus is SUCCEEDED.
4. Observe `itemsCount: 100` in the response, although the export covered two items; the manifest-summary object the same export wrote carries "itemsCount": 2.
5. Repeat with a domain holding no items at all: GetExport again answers `itemsCount: 100` for an export whose data object is an empty array.
