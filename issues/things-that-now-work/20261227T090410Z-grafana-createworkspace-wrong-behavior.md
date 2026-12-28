Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# The front-door table says one operation's handler is still scaffolded, while every operation it serves is implemented

_Filed: 2026-12-27T09:04:10Z_
_Operation: CreateWorkspace | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/body_door.rs::table` builds the table of every modelled operation served behind this service's front door, and its documentation explains why no operation has to be listed selectively — ending with the claim that "The one operation whose handler is still scaffolded is served here for the same reason".

No handler in this crate is scaffolded any more. The scaffold census is the header line `//! SCAFFOLDED, NOT IMPLEMENTED:` (the crate's own README states the marker and the command that counts it), and no file under `src/ops/` carries it: all 25 handlers the same function registers compute their answers from `crate::state`. A reader of this module is told the door still covers an unwritten handler, which is a claim about the crate that the crate contradicts.

## Evidence

The claim — `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/service/body_door.rs:184-189`:
```
/// An operation that binds nothing to its body — a read or a delete whose only members are
/// path labels — simply never has a body violation to find, which the door reads off that
/// operation's input schema, so it is served here too and nothing has to decide which
/// operations to list. The one operation whose handler is still scaffolded is served here
/// for the same reason: a request it refuses before reaching a handler is refused by the
/// same rule as every other.
```
The census that claim is about — `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/README.md:48` and `:52`:
```
delete the `SCAFFOLDED, NOT IMPLEMENTED` marker line at the top of the file. That
...
grep -rl '^//! SCAFFOLDED, NOT IMPLEMENTED:' */src/ops/
```
Running that search over this crate's `src/ops/` returns no file: the only occurrences of the phrase in the whole crate are the README's own instructions and this very comment (`grep "SCAFFOLDED"` over the crate). Every operation the same function registers has a written handler — e.g. the create this issue is filed against, registered at `src/service/body_door.rs:196-199`, whose handler persists a workspace and computes its response from it (`src/ops/create_workspace.rs:386-457`), and `src/ops/update_workspace_configuration.rs:151-261`.

Test coverage: the door's own rule is pinned by `tests/all/request_body_refusals.rs` and `tests/all/service_wide_refusal_code.rs`, neither of which asserts anything about a scaffolded operation.

## Steps to Reproduce

1. Read `src/service/body_door.rs:184-189` and note "The one operation whose handler is still scaffolded is served here".
2. Run `grep -rl '^//! SCAFFOLDED, NOT IMPLEMENTED:' services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/` — the command the crate's README gives for the census — and see no file.
3. Open any handler the table registers (for example `src/ops/create_workspace.rs:386`) and see a handler that reads and writes `crate::state` rather than returning `Scaffolded::not_implemented`.
