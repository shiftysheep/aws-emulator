Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Commit: a74c505fafff94081c81e6321dc364648947eb45

# Fold the duplicated "which violation set a refusal is worded over" branch in invalid_request into one helper

_Filed: 2026-12-31T21:27:06Z_
_Operation: ListRealtimeContactAnalysisSegments | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a74c505fafff94081c81e6321dc364648947eb45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/invalid_request.rs` implements the SAME rule twice in this crate's own code: "a refusal is worded over the applied violations, and when nothing this service applies was found, over the whole set restated against the service's own ceiling". One copy sits in `judged` (the front-door body stage), the other in `refused_for` (the `Service::override_refusal` seam). The second copy even annotates itself `// As [`judged`]: ...`, which is the admission that it restates the first.

Because the rule lives in two places, the two refusal paths can drift: changing the branch in one (for example, deciding that a set at the collecting bound is also restated, or that the restating applies only to a particular clause class) silently leaves the other path stating a different requirement for the same request — which is exactly the property the doc comment on `refused_for` claims the code guarantees ("so the two paths cannot state different requirements for one request"). The guarantee is asserted by the comment rather than enforced by a single implementation.

The fix is a pure extraction inside this module — one private helper (e.g. `fn stated_requirements(violations: &[Violation]) -> Vec<Violation>`) holding the `applied_requirements` call and the `is_empty()` branch, called from both sites. `judged` still needs `applied.is_empty()` for its `PastTheWalk` decision, so the helper is called beside that check rather than instead of it. Every response byte and every existing test stays unchanged.

## Evidence

Copy 1 — `services/service-com-amazonaws-connectcontactlens-amazonconnectcontactlens/src/service/invalid_request.rs:121,130-138`:
```
121    let applied = applied_requirements(&violations);
...
130    let stated = if applied.is_empty() {
131        // Nothing this service applies was found, so what refused the request is its OWN
...
135        super::unapplied_condition_list_cap::stated_over_the_ceiling(&violations)
136    } else {
137        applied
138    };
```

Copy 2 — same file, `src/service/invalid_request.rs:178-185`:
```
178    let applied = applied_requirements(violations);
179    let stated = if applied.is_empty() {
180        // As [`judged`]: what refused such a request is this service's own ceiling, so the
181        // clause states that bound rather than the modelled maximum.
182        super::unapplied_condition_list_cap::stated_over_the_ceiling(violations)
183    } else {
184        applied
185    };
```

The invariant the duplication threatens is stated at `src/service/invalid_request.rs:174-176`: "The findings are the APPLIED violations' ([`applied_requirements`]), as every refusal of this service is worded, so the two paths cannot state different requirements for one request."

Test coverage that must stay green and unchanged (both copies are exercised):
- `src/service/invalid_request.rs` unit tests over `refused_for` (copy 2): `every_clause_class_is_stated_as_a_finding` (line 391), `several_findings_are_listed_in_member_order` (line 469), `the_statement_for_an_unviolated_member_is_stated_last` (line 504), `an_unworded_clause_class_is_still_the_modelled_refusal` (line 605), `no_violation_is_no_refusal` (line 628).
- `src/service/unapplied_condition_list_cap.rs::a_clause_about_the_unapplied_maximum_states_the_ceiling_instead` (line 288) and `only_a_condition_lists_own_maximum_goes_unapplied` (line 203), which pin what `stated_over_the_ceiling`/`is_unapplied` answer.
- `tests/all/refusal_stages.rs::a_condition_list_over_its_modelled_maximum_reaches_the_lookup` (line 1234), which drives the `judged` path (copy 1) end-to-end through the router.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-connectcontactlens-amazonconnectcontactlens/src/service/invalid_request.rs` and read `judged` at lines 121-138.
2. Read `refused_for` at lines 177-191 in the same file: the `applied_requirements(..)` call plus the `if applied.is_empty() { stated_over_the_ceiling(..) } else { applied }` branch is the same rule a second time, flagged by its own `// As [`judged`]:` comment.
3. Note that nothing but those comments keeps the two copies in step, while the doc at lines 174-176 asserts "the two paths cannot state different requirements for one request".
4. Extract the shared branch into one private helper in this module and call it from both sites; re-run `cargo test -p service-com-amazonaws-connectcontactlens-amazonconnectcontactlens` and confirm the tests named in the evidence still pass unchanged.
