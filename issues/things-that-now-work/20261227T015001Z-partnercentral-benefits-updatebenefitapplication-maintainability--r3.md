Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 637bf52c90356b6ba8589902458bff40bd47bed2

# The update renders the modelled Revision itself, twice, instead of the one accessor every sibling report and the revision gate render it through

_Filed: 2026-12-27T01:50:01Z_
_Operation: UpdateBenefitApplication | Class: maintainability_

> _Note: this issue was identified against the code base at commit `637bf52c90356b6ba8589902458bff40bd47bed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BenefitApplication::revision_text` is this crate's single rendering of the modelled `Revision` wire value (u64 -> text). Every other place that puts a revision on the wire or compares one goes through it — `GetBenefitApplication`, `AssociateBenefitApplicationResource`, `DisassociateBenefitApplicationResource` report `application.revision_text()`, `CreateBenefitApplication` reports `created_revision_text()`, and `state::revision_conflict_refusal` compares the request's `Revision` against `application.revision_text()`.

`UpdateBenefitApplication` is the one handler that re-implements the rendering inline, and it does so in BOTH of its output paths: the `ClientToken` replay path renders `replayed.revision.to_string()` and the applied path renders `revision.to_string()`. The replay path cannot call the accessor at all, because `state::ReplayedWrite` carries the revision as a bare `u64` rather than as the rendered text the struct's own doc calls "the `Revision` a replay reports".

So one wire value has two renderings in this crate: the one the OPTIMISTIC-CONCURRENCY GATE accepts (`revision_text`) and the one this operation REPORTS (`to_string`). They agree today, which is why no response or test changes when they are unified, but they are free to drift: a change to how a revision renders would leave the update reporting a token that `revision_conflict_refusal` no longer recognises when the client echoes it back on the next write — on the one operation whose contract is "Updates an existing benefit application with new information while maintaining revision control."

The fix is confined to the crate's own plumbing: have `ReplayedWrite` carry the revision already rendered by the one accessor (or expose that rendering for a bare revision number) and let both update paths report it, so the revision the update hands back and the revision the gate compares are produced by one piece of code.

## Evidence

The single rendering, `src/state.rs:1265-1268`:
```rust
    /// The current revision as the modelled `Revision` string.
    pub fn revision_text(&self) -> String {
        self.revision.to_string()
    }
```

What the gate compares against, `src/state.rs:3589-3596` (`revision_conflict_refusal`):
```rust
    let current = application.revision_text();
    (current != requested).then(|| crate::ops::types::ConflictException {
        message: revision_conflict_message(&application.id, &current, requested),
    })
```

The two inline copies in the update — `src/ops/update_benefit_application.rs:377-383`:
```rust
            Ok(Some(replayed)) => {
                return Ok(UpdateBenefitApplicationOutput {
                    id: Some(replayed.id),
                    arn: Some(replayed.arn),
                    revision: Some(replayed.revision.to_string()),
                })
            }
```
and `src/ops/update_benefit_application.rs:539-543`:
```rust
        Ok(UpdateBenefitApplicationOutput {
            id: Some(application.id.clone()),
            arn: Some(application.arn.clone()),
            revision: Some(revision.to_string()),
        })
```

Every sibling that reports the same member, through the accessor:
- `src/ops/get_benefit_application.rs:248` — `revision: Some(application.revision_text()),`
- `src/ops/associate_benefit_application_resource.rs:317` — `revision: Some(application.revision_text()),`
- `src/ops/disassociate_benefit_application_resource.rs:247` — `revision: Some(application.revision_text()),`
- `src/ops/create_benefit_application.rs:395` and `:566` — `created_revision_text()`

Why the replay path cannot reach it today, `src/state.rs:1473-1481`:
```rust
pub struct ReplayedWrite {
    /// The `benappl-...` id of the application the write landed on.
    pub id: String,
    /// That application's ARN.
    pub arn: String,
    /// The revision the write produced — the `Revision` a replay reports.
    pub revision: u64,
}
```

Test coverage that pins both update paths against the accessor-rendered read, so unifying them changes no response and no test:
- `tests/all/write_that_changes_nothing.rs:225-226` compares the update's reported `Revision` with the `GetBenefitApplication` value (`text(case, &after, "Revision")` vs `text(case, &out, "Revision")`).
- `tests/all/client_token_idempotency.rs:247` and `:257` compare the replay path's reported `Revision` with the get's and with the first call's.
- `tests/all/revision_conflict_message.rs:107-112` feeds the update's reported `Revision` straight back into the gate.
- `tests/all/status_transition_revision.rs:109-146` and `tests/all/benefit_application_lifecycle.rs:930-951` drive the same members over the wire.

## Steps to Reproduce

1. Read `src/state.rs:1265-1268`: `BenefitApplication::revision_text` is documented as "The current revision as the modelled `Revision` string" — the crate's one rendering of that wire value.
2. Read `src/state.rs:3593`: the optimistic-concurrency gate accepts exactly what that accessor renders (`let current = application.revision_text();`).
3. Grep the crate for `revision_text|revision\.to_string`: four handlers (`get_benefit_application.rs:248`, `associate_benefit_application_resource.rs:317`, `disassociate_benefit_application_resource.rs:247`, `create_benefit_application.rs:395`/`:566`) report through the accessor; `update_benefit_application.rs:381` and `:542` are the only two call sites that render the member themselves.
4. Read `src/state.rs:1473-1481`: `ReplayedWrite.revision` is a bare `u64` described as "the `Revision` a replay reports", so the replay path at `:381` has no accessor to call and must re-implement the rendering.
5. Observe the consequence: the revision this operation REPORTS and the revision `revision_conflict_refusal` ACCEPTS on the client's next write are produced by two independent pieces of code, so a change to one silently breaks the round-trip the tests in `tests/all/revision_conflict_message.rs` exercise.
