Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: ed8acdd1c3853610caf09ec9ae9e17f98f01866b

# A PutAttributes that stores nothing new still advances the domain's changed_at, while the sibling deleter in the same module stamps only on a real change

_Filed: 2026-12-31T08:54:21Z_
_Operation: ListExports | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ed8acdd1c3853610caf09ec9ae9e17f98f01866b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Domain.changed_at` is the one timestamp this crate's domain registry carries, and its own accessor doc defines it as "The instant this domain's contents last changed" — the figure `DomainMetadata` publishes as `Timestamp`, described there as "the moment the metadata it answers with was true".

The two writers of that field in `src/state/simpledb_domains.rs` disagree about when it moves:

* `delete_item_attributes` snapshots the item (`let before = item.clone();`), computes `let changed = *item != before;` and stamps only `if changed`; the whole-item branch likewise stamps only when `domain.items.remove(item_name).is_some()`. So a `DeleteAttributes` that removes a value the item never held leaves `changed_at` exactly where it was.
* `put_item_attributes` applies the writes to a copy and then stamps unconditionally: `domain.items.insert(item_name.to_string(), item); domain.changed_at = now;`. The value side of an attribute is a `BTreeSet`, so re-submitting a pair the item already holds inserts nothing — the stored item is byte-identical to what was there — yet the stamp moves.

Consequence on the wire: a second, identical `PutAttributes` changes no figure `DomainMetadata` computes (`ItemCount`, `ItemNamesSizeBytes`, `AttributeNameCount`, `AttributeNamesSizeBytes`, `AttributeValueCount`, `AttributeValuesSizeBytes` are all derived from the items and all stay the same), but the `Timestamp` beside them jumps to the instant of that no-op call — so the metadata document says its contents last changed at an instant at which they demonstrably did not change, and the accessor's closing promise ("a domain nothing has written to since reports the same instant on every read") is honoured on the delete path and broken on the put path.

The fix is the guard the sibling already has: compare the composed item with what was stored (the function already fetches it at `:357` for the byte accounting) and stamp only when the stored item actually differs — the same `*item != before` test `delete_item_attributes` applies.

`ListExports` is named as the operation because the defect is in `src/state/simpledb_domains.rs`, the shared domain registry all three modelled handlers resolve a `domainName` against (`ListExports` reaches it through `knows_domain`/`has_domain`, `src/ops/list_exports.rs:202-214`); the other two operations already carry an open issue of this class.

## Evidence

The rule the field is defined by — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/simpledb_domains.rs:130-136:

    /// The instant this domain's contents last changed: when it was created, or when the
    /// last write landed. It is what `DomainMetadata` reports as the moment the metadata
    /// it answers with was true, so a domain nothing has written to since reports the
    /// same instant on every read.
    pub fn changed_at(&self) -> SystemTime {

and what the reader publishes it as — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/domains.rs:141-145:

    /// `Timestamp` is "the data and time when metadata was calculated, in Epoch (UNIX)
    /// seconds": the metadata reported here was true from the instant the domain last
    /// changed, which is the instant the record carries, so a domain nothing has written
    /// to reports the same timestamp on every read.

Side 1 — the sibling writer GUARDS on an actual change, simpledb_domains.rs:385-389 and :396-418:

        if targets.is_empty() {
            if domain.items.remove(item_name).is_some() {
                domain.changed_at = now;
            }
            return Ok(());
        }
    ...
        let before = item.clone();
    ...
        let changed = *item != before;
        if item.is_empty() {
            domain.items.remove(item_name);
        }
        if changed {
            domain.changed_at = now;
        }

Side 2 — the put path stamps whatever happened, simpledb_domains.rs:341-350 and :364-366:

        let mut item = domain.items.get(item_name).cloned().unwrap_or_default();
    ...
            item.entry(write.name.clone())
                .or_default()
                .insert(write.value.clone());
    ...
        domain.items.insert(item_name.to_string(), item);
        domain.changed_at = now;

That the value side is a SET — so a repeated pair stores nothing new — is this module's own type, simpledb_domains.rs:109-111:

    /// The attributes of one item: each attribute name and the SET of values stored under
    /// it.
    pub type ItemAttributes = BTreeMap<String, BTreeSet<String>>;

Test coverage: nothing in the crate pins when the stamp moves. `rg 'Timestamp|changed_at' services/service-com-amazonaws-simpledbv2-simpledbv2/tests` returns only tests/all/simpledb_query_api.rs:723, which asserts the FORM of the figure —

    text_of(&filled, "Timestamp").is_some_and(|stamp| stamp.parse::<u64>().is_ok()),

— and tests/all/simpledb_query_api.rs:679-726 (`domain_metadata_counts_what_the_domain_holds`) asserts the six counts, every one of which a repeated put leaves unchanged. So adding the sibling's guard moves no assertion in the suite.

## Steps to Reproduce

1. Start the emulator with this service mounted and create a domain on the 2009-04-15 wire: POST / with `Action=CreateDomain&Version=2009-04-15&DomainName=metadata`.
2. Write one pair: POST / with `Action=PutAttributes&Version=2009-04-15&DomainName=metadata&ItemName=i1&Attribute.0.Name=colour&Attribute.0.Value=red`.
3. Read the metadata: POST / with `Action=DomainMetadata&Version=2009-04-15&DomainName=metadata` and note `<Timestamp>` and the six counts.
4. Wait a couple of seconds, then repeat the EXACT same `PutAttributes` from step 2. Because `ItemAttributes` maps a name to a `BTreeSet<String>` (src/state/simpledb_domains.rs:111), the insert at :347-349 adds nothing and the stored item is identical.
5. Read `DomainMetadata` again: every count is unchanged, but `<Timestamp>` has advanced to the instant of the no-op call — although src/state/simpledb_domains.rs:130-131 defines that field as "The instant this domain's contents last changed".
6. Contrast the sibling: POST / with `Action=DeleteAttributes&...&ItemName=i1&Attribute.0.Name=colour&Attribute.0.Value=blue` (a value the item never held), then read `DomainMetadata` again — the stamp does NOT move, because delete_item_attributes guards it with `let changed = *item != before;` (simpledb_domains.rs:412-418).
