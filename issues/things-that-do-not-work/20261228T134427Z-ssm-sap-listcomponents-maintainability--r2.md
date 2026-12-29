Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 51bcf46914d2b95d8d96317e1efb34513230b5ca

# ListComponents' candidate-count justification cites `MAX_APPLICATIONS`, a constant this crate does not define

_Filed: 2026-12-28T13:44:27Z_
_Operation: ListComponents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `51bcf46914d2b95d8d96317e1efb34513230b5ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `ListComponents` handler bounds the work one request does over the store with a `debug_assert!` against `crate::state::MAX_COMPONENTS_PER_REGION`, and the comment above it justifies that ceiling by naming the two bounds it is derived from. It names the per-Region application bound `MAX_APPLICATIONS`. This crate defines no `MAX_APPLICATIONS`: the per-Region application ceiling is `APPLICATIONS_QUOTA`, and `MAX_COMPONENTS_PER_REGION` is literally defined as `APPLICATIONS_QUOTA * MAX_COMPONENTS_PER_APPLICATION`, with its own doc naming `APPLICATIONS_QUOTA`. `MAX_APPLICATIONS` appears exactly once in the whole crate — in this comment — so the only stated justification for the assert in this handler points at a symbol a reader cannot follow, while every other place in the crate (the constant's own doc, `RegisterApplication`'s quota refusal, `RegionState::settle`'s cost argument, and the tests) names `APPLICATIONS_QUOTA`. The fix is to name the constant the crate actually has; no response and no existing test changes.

## Evidence

services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_components.rs:188-204 — "// How many candidates there are is counted BEFORE any are built, so the work one\n// request does over the store is bounded rather than growing with how many\n// requests came before it: a Region holds at most `MAX_APPLICATIONS`\n// applications of at most `MAX_COMPONENTS_PER_APPLICATION` components each, both\n// refused at registration, so the count cannot exceed the ceiling those two\n// bounds imply (`MAX_COMPONENTS_PER_REGION`)." followed by `debug_assert!(candidate_count <= crate::state::MAX_COMPONENTS_PER_REGION, ...)`.

The other side, services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:496-504 — "/// it: at most [`APPLICATIONS_QUOTA`] applications, each with at most\n/// [`MAX_COMPONENTS_PER_APPLICATION`] components. So the set a component listing walks\n...\npub const MAX_COMPONENTS_PER_REGION: usize = APPLICATIONS_QUOTA * MAX_COMPONENTS_PER_APPLICATION;" and services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:441-452 — "/// How many applications ONE account may have registered in ONE Region: the account's\n/// Applications quota for AWS Systems Manager for SAP.\n...\npub const APPLICATIONS_QUOTA: usize = 10;".

That `MAX_APPLICATIONS` names nothing: `grep -rn 'MAX_APPLICATIONS' services/service-com-amazonaws-ssmsap-ssmsap` returns the single hit at src/ops/list_components.rs:190 and no definition.

Test coverage that must stay unchanged: tests/all/component_listing.rs:30 imports `MAX_COMPONENTS_PER_APPLICATION, MAX_COMPONENTS_PER_REGION, MAX_DECLARED_COMPONENTS` and asserts at line 930 `pages <= MAX_COMPONENTS_PER_REGION`; tests/all/registration_outcome.rs:50 imports `APPLICATIONS_QUOTA` and pins the quota refusal at lines 117 and 791-823.

## Steps to Reproduce

1. Open services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_components.rs and read lines 188-204: the comment justifies the debug_assert by naming `MAX_APPLICATIONS` and `MAX_COMPONENTS_PER_APPLICATION` as the two bounds `MAX_COMPONENTS_PER_REGION` is implied by.
2. Run `grep -rn 'MAX_APPLICATIONS' services/service-com-amazonaws-ssmsap-ssmsap` — the only hit is that comment; the crate defines no such constant.
3. Open services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:504 and see `MAX_COMPONENTS_PER_REGION` defined as `APPLICATIONS_QUOTA * MAX_COMPONENTS_PER_APPLICATION`, with its own doc at lines 496-499 naming `APPLICATIONS_QUOTA`.
4. Observe that every other reference to the per-Region application ceiling in the crate (state.rs:452, 459, 2184, 4599, 4609, 4725; register_application.rs:13 and 302; tests/all/registration_outcome.rs:50) names `APPLICATIONS_QUOTA`, so the handler's comment is the one copy that names a symbol that does not exist.
