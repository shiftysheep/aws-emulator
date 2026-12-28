Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 9d6066cdbc77ea01786c0d31c2c7ad5c4cc794fa

# DataIntegrationRecord's timestamp doc still calls UpdateDataIntegration "a scaffold stub", the operation that writes the field

_Filed: 2026-12-27T06:22:17Z_
_Operation: UpdateDataIntegration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9d6066cdbc77ea01786c0d31c2c7ad5c4cc794fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The doc comment that explains why `DataIntegrationRecord` persists `created_time`/`last_modified_time` grounds that decision in `UpdateDataIntegration` being an unwritten scaffold: it names the operation and parenthesises it as "(a scaffold stub)". That operation is implemented in this same crate — `src/ops/update_data_integration.rs` carries no `//! SCAFFOLDED, NOT IMPLEMENTED:` header, resolves the identifier, applies `Name`/`Description` and moves `record.last_modified_time` — and the crate's own clock test suite lists it among the implemented update paths it exercises. The comment is the only in-crate statement of WHY this field exists, so it is the statement a maintainer reads before touching it, and it currently asserts the opposite of what the sibling handler does. The record field and the handler are both correct; the crate's description of them contradicts itself.

## Evidence

services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:699-703 — "/// When this record was created, and when it was last changed. No `Create`/`Get`/ /// `List` output models a timestamp, so neither is reported today; they are /// persisted because `UpdateDataIntegration` (a scaffold stub) is what moves the /// second one".

The other side, in the same crate: services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/ops/update_data_integration.rs:209-213 — "// The resource's own clock moves only when the resource did: a request that // changes nothing is accepted and leaves the record, timestamp included, as it was." followed by `if changed { record.last_modified_time = ::std::time::SystemTime::now(); }`, inside a `handle` that resolves the integration (lines 152-160), refuses a rename onto a taken name (lines 172-181) and applies the members (lines 201-208). No scaffold marker and no 501 anywhere in the file.

And the crate's test census: services/service-com-amazonaws-appintegrations-amazonappintegrationservice/tests/all/update_clock.rs:9-13 — "No output of `UpdateDataIntegrationAssociation`, `UpdateDataIntegration` or `UpdateEventIntegration` models a timestamp, so the clock itself is read from the store the router serves from" — i.e. the suite drives the very operation state.rs calls a stub.

Test coverage: tests/all/update_clock.rs exercises UpdateDataIntegration's clock end to end; no test reads the state.rs comment, which is why it went stale.

## Steps to Reproduce

1. Open services/.../src/state.rs at line 699 and read the doc on `DataIntegrationRecord::created_time`/`last_modified_time`: it says the times are persisted because `UpdateDataIntegration` (a scaffold stub) moves the second one.
2. Open services/.../src/ops/update_data_integration.rs: there is no `//! SCAFFOLDED, NOT IMPLEMENTED:` header and no `Scaffolded::not_implemented(..)`; line 211-213 moves `record.last_modified_time`.
3. Open tests/all/update_clock.rs lines 9-13: the suite names `UpdateDataIntegration` among the update paths whose clock it reads from the store.
4. Conclude the parenthetical "(a scaffold stub)" is false and contradicts the handler it names.
