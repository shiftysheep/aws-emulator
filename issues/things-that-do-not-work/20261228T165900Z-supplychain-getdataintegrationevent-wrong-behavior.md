Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: c105c69f3fbdc07bc1812fc1d3f58bca6b78adaf

# The four hand-written wire modules disagree about who their siblings are: three of the four name only two of their three peers

_Filed: 2026-12-28T16:59:00Z_
_Operation: GetDataIntegrationEvent | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c105c69f3fbdc07bc1812fc1d3f58bca6b78adaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/types` holds FOUR modules that hand-write a shape's schema and codec because that shape's wire form and the on-disk model's member list differ — `flow_wire.rs`, `instance_wire.rs`, `flow_execution_wire.rs` and `event_load_wire.rs`. The crate's own census suite enumerates exactly those four and states that rule. Each of the four headers closes its "WHY THIS MODULE EXISTS" paragraph by naming the sibling modules that are the same kind of module, and the four lists do not agree:

- `flow_execution_wire.rs` names all three of its siblings, `event_load_wire.rs` included;
- `event_load_wire.rs` names only `instance_wire.rs` and `flow_wire.rs`, omitting `flow_execution_wire.rs` — the very module that names IT;
- `flow_wire.rs` and `instance_wire.rs` each name only the other two extra-member modules, omitting `event_load_wire.rs`.

So one header claims a three-member family and the other three claim two-member families, over the same set the crate's test enumerates as four. The header of such a module is the census a later reader — or a model refresh that moves those members into place — works from (the census suite says exactly that), and nothing in the build fails when a sibling list drifts: `recorded_member_census.rs` measures the COUNT each census states and the "one structure of this service whose WIRE form …" uniqueness claim, not the sibling lists. A reader starting from `event_load_wire.rs` is told this crate hand-writes three such modules and is pointed at two of them, so `flow_execution_wire.rs` — which has the same reason to exist and the same model-refresh follow-up — is invisible from there, while the reverse pointer exists.

## Evidence

The four sibling censuses, each quoted with file:line:

`src/ops/types/flow_execution_wire.rs:13` — "The same module as `types/flow_wire.rs`,\n//! `types/instance_wire.rs` and `types/event_load_wire.rs` are for their shapes." (all three siblings)

`src/ops/types/event_load_wire.rs:14` — "The same module as\n//! `types/instance_wire.rs` and `types/flow_wire.rs` are for their shapes." (two of three — `flow_execution_wire.rs` omitted, although that module names this one)

`src/ops/types/flow_wire.rs:14` — "The same module as `types/instance_wire.rs` and\n//! `types/flow_execution_wire.rs` are for their shapes." (two of three — `event_load_wire.rs` omitted)

`src/ops/types/instance_wire.rs:17` — "The same module as `types/flow_wire.rs` and\n//! `types/flow_execution_wire.rs` are for their shapes." (two of three — `event_load_wire.rs` omitted)

The crate's own enumeration of the family, `tests/all/recorded_member_census.rs:116`:

    /// Every module in `src/ops/types` that hand-writes a shape's schema and codec because that
    /// shape's wire form and the model's member list differ: the census modules, plus the one whose
    /// difference is a member the model declares `@required` and the wire leaves out.
    fn wire_modules() -> Vec<Case> {
        let mut modules = cases();
        modules.push(Case {
            file: "event_load_wire.rs",
            ...

with `cases()` at `tests/all/recorded_member_census.rs:89` naming `flow_wire.rs`, `instance_wire.rs` and `flow_execution_wire.rs` — four modules in all.

Why nothing fails today: `tests/all/recorded_member_census.rs:6` pins only "a wire module's header states how many members this service reports that the on-disk model does not declare", and `tests/all/recorded_member_census.rs:68` pins only the `UNIQUENESS_CLAIM` phrase "the one structure of this service whose WIRE form" against the single property "carries members the on-disk model does not declare" (`properties()`, `tests/all/recorded_member_census.rs:139`). Neither reads the sibling lists, which is why the three incomplete ones travel.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-supplychain-galaxypublicapigateway/tests/all/recorded_member_census.rs` and read `cases()` (line 89) and `wire_modules()` (line 119): the family of hand-written wire modules in `src/ops/types` is four — `flow_wire.rs`, `instance_wire.rs`, `flow_execution_wire.rs`, `event_load_wire.rs`.
2. Read the last sentence of the "WHY THIS MODULE EXISTS" paragraph in `src/ops/types/flow_execution_wire.rs` (lines 13-14): it names all three siblings, `event_load_wire.rs` included.
3. Read the same sentence in `src/ops/types/event_load_wire.rs` (lines 14-15): it names `instance_wire.rs` and `flow_wire.rs` only, omitting the `flow_execution_wire.rs` that just named it.
4. Read the same sentence in `src/ops/types/flow_wire.rs` (lines 14-15) and `src/ops/types/instance_wire.rs` (lines 17-18): each names two of its three siblings, omitting `event_load_wire.rs`.
5. Run the census suite: it passes, because it checks the stated member COUNT and the uniqueness clause, never the sibling lists — so the disagreement is invisible to the build.
