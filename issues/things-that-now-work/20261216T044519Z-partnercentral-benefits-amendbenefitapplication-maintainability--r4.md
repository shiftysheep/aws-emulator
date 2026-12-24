Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: a583229ebf45fba3d4854b2861fd957cf93f4783

# AmendBenefitApplication re-implements two modelled @length bounds in unreachable branches, unlike every sibling write

_Filed: 2026-12-16T04:45:19Z_
_Operation: AmendBenefitApplication | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a583229ebf45fba3d4854b2861fd957cf93f4783`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AmendBenefitApplication`'s handler opens by re-checking the `@length` of two input members the MODEL already constrains — `AmendmentReason` (`@length(max: 1000)`) and `ClientToken` (`@length(min: 1, max: 64)`) — with hand-written `crate::state::length_clause(..)` calls against the crate's own `MAX_AMENDMENT_REASON_LEN` / `MIN_CLIENT_TOKEN_LEN` / `MAX_CLIENT_TOKEN_LEN` constants. The handler's own comment above those two calls admits the walk already enforces them ("so the centralized walk refuses a longer one first").

So one rule — the length bound on these two members — is stated twice inside this crate: once in the generated input schema the `smithy_macros::smithy_model!` expansion emits from the model, and once as a literal constant plus a handler branch. The copies can drift: if the model moves `AmendmentReason` to a different maximum, the generated schema follows it and the hand-written constant does not, and the handler would then refuse a value the walk accepts (or vice-versa) with a differently-built `ValidationException` (the handler's `refused()` sets `FieldList`; the walk's `constraint_exception` leaves it `None`).

Both branches are unreachable today. `length_clause` counts CHARACTERS, "as the walk counts a `@length` on a string" (state.rs:3922-3923), so the handler's test and the walk's test coincide exactly and the walk — which runs before `handle` — always answers first; an empty `ClientToken` is likewise refused by the modelled `@length(min: 1)` and `@pattern(^[a-zA-Z0-9-]{1,64}$)`.

The inconsistency is internal to this crate: the sibling write paths rely on the walk for exactly the same modelled bounds. `CreateBenefitApplication` and `UpdateBenefitApplication` carry the identical `ClientToken` `@length(min: 1, max: 64)` and make no such call; `CancelBenefitApplication` PERSISTS its `Reason` as `StatusReason` and carries `@length(max: 1000)` on it, and makes no such call either. `RecallBenefitApplication` is the one handler whose two `length_clause` calls are load-bearing — there the model constrains neither member (`"ClientToken": "String"`, `"Reason": {"target": "String", "required": true}`) — and those must stay.

Deleting amend_benefit_application.rs:868-886 leaves every response byte-identical (the branches cannot be entered) and leaves every existing test passing. This is the same shape of defect already accepted and fixed for this operation's `Name`/`Description` amendment bounds (fixed issue `20261104T084620Z-...-amendbenefitapplication-maintainability--r2`, "The amendment's Name/Description bounds are hand-copied numbers, while every other amendable member is checked by the schema walk the same file documents") — these two members are the remaining hand-copied numbers in the same file.

## Evidence

The duplicated rule, with the handler's own admission that the walk owns it — services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/ops/amend_benefit_application.rs:868-886:
```rust
        // The two caller-chosen strings this operation PERSISTS, checked at the door of
        // the store whose size accounting cites these bounds. The model constrains both
        // (`AmendmentReason` `@length(max: 1000)`, `ClientToken` `@length(min: 1, max:
        // 64)`), so the centralized walk refuses a longer one first; this is the
        // enforcement the store itself relies on, not a restatement of the walk's job.
        if let Some(clause) = crate::state::length_clause(
            &input.amendment_reason,
            0,
            crate::state::MAX_AMENDMENT_REASON_LEN,
        ) {
            return Err(refused("amendmentReason", &clause));
        }
        if let Some(clause) = crate::state::length_clause(
            &input.client_token,
            crate::state::MIN_CLIENT_TOKEN_LEN,
            crate::state::MAX_CLIENT_TOKEN_LEN,
        ) {
            return Err(refused("clientToken", &clause));
        }
```

The model side of the same rule — `smithy_query(query="operation", operation="AmendBenefitApplication")`:
```
"ClientToken": {"target": "String", "length": {"min": 1, "max": 64}, "pattern": "^[a-zA-Z0-9-]{1,64}$", "required": true},
"AmendmentReason": {"target": "String", "length": {"max": 1000}, "required": true}
```
(the generated schema this crate validates against is emitted from that model by `smithy_macros::smithy_model!("smithy-model/com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice.json")`, amend_benefit_application.rs:772.)

Why both branches are unreachable — src/state.rs:3919-3927:
```
/// The one length check every handler of this service makes for itself goes through, so a
/// bound a handler enforces cannot be worded — or counted — two ways. The requirement is
/// worded by [`crate::service::constraint_requirement`], the same words the centralized
/// walk uses for a length, and the length is counted in CHARACTERS, as the walk counts a
/// `@length` on a string.
pub fn length_clause(value: &str, min: usize, max: usize) -> Option<String> {
    count_length_clause(value.chars().count(), min, max)
}
```
and the walk runs in front of `handle` — src/service.rs:365-368:
```rust
                Ok(input) => {
                    let violations = aws_smithy_schema_server::constraints::validate(&input, schema);
                    return (!violations.is_empty()).then_some(violations);
                }
```

The sibling that does NOT restate the same modelled bound — src/ops/create_benefit_application.rs:265-268:
```
        // Every string pattern and length the model states on this input, and the length
        // of every list it carries, is a modelled constraint the centralized walk has
        // already enforced. What the model constrains NOT AT ALL this handler bounds
        // itself, because the value is persisted
```
A repo grep for `length_clause` under `src/ops` matches only `amend_benefit_application.rs` (873, 880 — the redundant pair; plus 501/591/633/667/987, which bound members the model constrains not at all) and `recall_benefit_application.rs` (304, 312 — load-bearing, since `smithy_query` shows `RecallBenefitApplicationInput` as `"ClientToken": "String"` and `"Reason": {"target": "String", "required": true}`). `update_benefit_application.rs` and `cancel_benefit_application.rs` match nowhere.

Test coverage the fix must preserve, and does:
- tests/all/amend_benefit_application.rs:824-860 drives `"r".repeat(MAX_AMENDMENT_REASON_LEN + 1)` and `"t".repeat(MAX_CLIENT_TOKEN_LEN + 1)` and asserts only `status == 400`, `error_code(&out) == "ValidationException"` and that the record is unchanged — all three of which the centralized walk's own refusal already satisfies.
- tests/all/persisted_string_bounds.rs:394-479 (`a_persisted_client_token_is_bounded_like_every_other_client_token`) exercises the RECALL path only (`harness.call("RecallBenefitApplication", &body)` at :462), so recall's two `length_clause` calls stay.
- tests/all/refusal_member_path.rs:507-514 pins the member spellings `clientToken`/`amendmentReason`, which the walk reports through the same `aws_smithy_schema_server::constraints::path::member` spelling (src/service.rs:144-149).

## Steps to Reproduce

1. Read src/ops/amend_benefit_application.rs:868-886 — the handler re-checks `AmendmentReason` and `ClientToken` against `crate::state::MAX_AMENDMENT_REASON_LEN` and `MIN/MAX_CLIENT_TOKEN_LEN`, while its own comment on :869-872 states the model constrains both and 'the centralized walk refuses a longer one first'.
2. Run `smithy_query(query="operation", operation="AmendBenefitApplication")`: `ClientToken` carries `length {min: 1, max: 64}` + `pattern ^[a-zA-Z0-9-]{1,64}$`, `AmendmentReason` carries `length {max: 1000}` — both enforced by `aws_smithy_schema_server::constraints::validate` before `handle` runs (src/service.rs:365-368).
3. Read src/state.rs:3919-3927: `length_clause` counts CHARACTERS, the same unit the walk counts a string `@length` in, so the handler's predicate is exactly the walk's and can never fire after it.
4. Grep `src/ops` for `length_clause`: only amend (873, 880) restates a bound the model already states; `create`, `update` and `cancel` restate none, and `recall` (304, 312) is the only handler whose checks are the sole enforcement (its two members are bare `String` in the model).
5. Delete the block at src/ops/amend_benefit_application.rs:868-886 and run tests/all/amend_benefit_application.rs, tests/all/persisted_string_bounds.rs and tests/all/refusal_member_path.rs: every answer is unchanged, because the over-long reason and the over-long/empty token are already refused by the walk with the same clause wording and member path.
